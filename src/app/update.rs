//! Message handling. Every workspace change sets `ws_dirty`, which makes `update` persist
//! the workspace; tab edits alone do not touch the workspace.

use iced::widget::text_editor;
use iced::{clipboard, keyboard, Subscription, Task, Theme};
use uuid::Uuid;

use rapidpost::codegen::{self, Language};
use rapidpost::model::{Auth, Body, Collection, Environment, Item, Request, Response};
use rapidpost::{curl, http, postman, storage, update};

use super::state::*;

impl App {
    pub fn theme(&self) -> Theme {
        self.theme.clone()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed { key, modifiers, .. } if modifiers.command() => match key.as_ref() {
                keyboard::Key::Named(keyboard::key::Named::Enter) => Some(Message::Shortcut(Shortcut::Send)),
                keyboard::Key::Character(c) => match c.to_ascii_lowercase().as_str() {
                    "s" => Some(Message::Shortcut(Shortcut::Save)),
                    "t" => Some(Message::Shortcut(Shortcut::NewTab)),
                    "w" => Some(Message::Shortcut(Shortcut::CloseTab)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        if std::mem::take(&mut self.ws_dirty) {
            Task::batch([task, self.persist()])
        } else {
            task
        }
    }

    fn persist(&self) -> Task<Message> {
        Task::perform(storage::save_async(self.ws.clone()), Message::Saved)
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SelectTab(i) => {
                if i < self.tabs.len() {
                    self.active = i;
                    self.pane = Pane::Request;
                }
            }
            Message::CloseTab(i) => self.close_tab(i),
            Message::NewTab => self.open_tab(Request::default(), None),
            Message::Shortcut(shortcut) => return self.shortcut(shortcut),
            Message::Section(section) => self.section = section,
            Message::TreeToggle(id) => {
                self.leave_rename(id);
                self.selected = Some(id);
                if !self.collapsed.remove(&id) {
                    self.collapsed.insert(id);
                }
            }
            Message::TreeOpen(id) => {
                self.leave_rename(id);
                self.selected = Some(id);
                self.open_from_tree(id);
            }
            Message::NewCollection => {
                let collection = Collection::new("New Collection");
                let id = collection.id;
                self.ws.collections.push(collection);
                self.selected = Some(id);
                self.rename = Some((id, "New Collection".into()));
                self.ws_dirty = true;
            }
            Message::NewFolder => {
                let id = Uuid::new_v4();
                let folder = Item::Folder {
                    id,
                    name: "New Folder".into(),
                    items: Vec::new(),
                };
                insert_item(&mut self.ws, self.selected, folder);
                self.selected = Some(id);
                self.rename = Some((id, "New Folder".into()));
                self.ws_dirty = true;
            }
            Message::AddCurrentRequest => {
                let req = self.tab().req.clone();
                let collection = put_request(&mut self.ws, self.selected, &req);
                self.mark_saved(req.id, collection);
                self.selected = Some(req.id);
                self.ws_dirty = true;
                self.status = Some(format!("Added \"{}\" to the collection", req.name));
            }
            Message::RenameStart(id) => {
                let name = self.node_name(id).unwrap_or_default();
                self.rename = Some((id, name));
            }
            Message::RenameInput(value) => {
                if let Some((_, draft)) = self.rename.as_mut() {
                    *draft = value;
                }
            }
            Message::RenameCommit => {
                if let Some((id, draft)) = self.rename.take() {
                    let name = draft.trim().to_string();
                    if !name.is_empty() && self.rename_node(id, &name) {
                        self.ws_dirty = true;
                    }
                }
            }
            Message::DeleteNode(id) => {
                self.delete_node(id);
                self.ws_dirty = true;
            }
            Message::HistoryOpen(i) => {
                if let Some(entry) = self.ws.history.get(i) {
                    let mut req = entry.request.clone();
                    req.id = Uuid::new_v4();
                    self.open_tab(req, None);
                }
            }
            Message::HistoryClear => {
                self.ws.history.clear();
                self.ws_dirty = true;
            }
            Message::EnvSelect(id) => {
                self.env_selected = Some(id);
                self.pane = Pane::Variables(VarTarget::Environment(id));
            }
            Message::EnvNew => {
                let env = Environment::new("New Environment");
                let id = env.id;
                self.ws.environments.push(env);
                self.env_selected = Some(id);
                self.pane = Pane::Variables(VarTarget::Environment(id));
                self.rename = Some((id, "New Environment".into()));
                self.ws_dirty = true;
            }
            Message::OpenVars(target) => {
                if let VarTarget::Environment(id) = target {
                    self.env_selected = Some(id);
                }
                self.pane = Pane::Variables(target);
            }
            Message::EnvChosen(choice) => {
                self.ws.active_environment = choice.id;
                self.ws_dirty = true;
            }
            Message::OpenImport => {
                self.dialog = Some(Dialog::Import {
                    text: text_editor::Content::new(),
                    error: None,
                });
            }
            Message::OpenExport => {
                self.dialog = Some(Dialog::Export {
                    collection: self.collection_choices().into_iter().next(),
                    environment: self.environment_choices().into_iter().next(),
                });
            }
            Message::CloseDialog => self.dialog = None,
            Message::ImportEdit(action) => {
                if let Some(Dialog::Import { text, .. }) = self.dialog.as_mut() {
                    text.perform(action);
                }
            }
            Message::ImportSubmit => {
                let text = match &self.dialog {
                    Some(Dialog::Import { text, .. }) => text.text(),
                    _ => return Task::none(),
                };
                let result = self.import_text(&text);
                self.finish_import(result);
            }
            Message::ImportPickFile => return Task::perform(pick_import_file(), Message::ImportFileLoaded),
            Message::ImportFileLoaded(loaded) => {
                if let Some(text) = loaded {
                    let result = self.import_text(&text);
                    self.finish_import(result);
                }
            }
            Message::ExportPickCollection(choice) => {
                if let Some(Dialog::Export { collection, .. }) = self.dialog.as_mut() {
                    *collection = Some(choice);
                }
            }
            Message::ExportPickEnvironment(choice) => {
                if let Some(Dialog::Export { environment, .. }) = self.dialog.as_mut() {
                    *environment = Some(choice);
                }
            }
            Message::ExportCollection => return self.export_collection(),
            Message::ExportEnvironment => return self.export_environment(),
            Message::Exported(result) => match result {
                Ok(Some(name)) => self.status = Some(format!("Exported {name}")),
                Ok(None) => {}
                Err(e) => self.status = Some(format!("Export failed: {e}")),
            },
            Message::SavePick(choice) => {
                if let Some(Dialog::Save { choice: slot }) = self.dialog.as_mut() {
                    *slot = Some(choice);
                }
            }
            Message::SaveConfirm => self.confirm_save(),
            Message::CodeLang(lang) => self.set_code_lang(lang),
            Message::CodeEdit(action) => {
                if let Some(Dialog::Code { content, .. }) = self.dialog.as_mut() {
                    if !action.is_edit() {
                        content.perform(action);
                    }
                }
            }
            Message::CopyCode => {
                if let Some(Dialog::Code { snippet, .. }) = &self.dialog {
                    return clipboard::write(snippet.clone());
                }
            }
            Message::MethodChosen(method) => self.tab_mut().req.method = method,
            Message::UrlChanged(url) => {
                let tab = self.tab_mut();
                tab.req.params = params_from_url(&url, &tab.req.params);
                tab.req.url = url_base(&url).to_string();
                tab.url_text = url;
            }
            Message::Send => return self.send(),
            Message::Cancel => self.cancel(),
            Message::Save => return self.save_active(),
            Message::OpenCode => self.open_code(),
            Message::ReqTab(tab) => self.tab_mut().req_tab = tab,
            Message::AuthKind(kind) => set_auth_kind(&mut self.tab_mut().req.auth, kind),
            Message::AuthField(field, value) => set_auth_field(&mut self.tab_mut().req.auth, field, value),
            Message::AuthInHeader(on) => {
                if let Auth::ApiKey { in_header, .. } = &mut self.tab_mut().req.auth {
                    *in_header = on;
                }
            }
            Message::BodyKind(kind) => {
                let tab = self.tab_mut();
                set_body_kind(&mut tab.req.body, kind);
                tab.body = match &tab.req.body {
                    Body::Raw { text, .. } => text_editor::Content::with_text(text),
                    _ => text_editor::Content::new(),
                };
            }
            Message::RawLanguage(language) => {
                if let Body::Raw { language: slot, .. } = &mut self.tab_mut().req.body {
                    *slot = language;
                }
            }
            Message::BodyEdit(action) => {
                let edits = action.is_edit();
                let tab = self.tab_mut();
                tab.body.perform(action);
                if edits {
                    if let Body::Raw { text, .. } = &mut tab.req.body {
                        *text = tab.body.text();
                    }
                }
            }
            Message::Grid(kind, edit) => self.apply_grid(kind, edit),
            Message::Response(uid, result) => self.on_response(uid, result),
            Message::RespTab(tab) => self.tab_mut().resp_tab = tab,
            Message::RespPretty(pretty) => {
                let tab = self.tab_mut();
                tab.pretty = pretty;
                tab.rebuild_response_view();
            }
            Message::RespEdit(action) => {
                if !action.is_edit() {
                    self.tab_mut().resp_content.perform(action);
                }
            }
            Message::CopyBody => return clipboard::write(self.tab().resp_content.text()),
            Message::Saved(result) => {
                if let Err(e) = result {
                    self.status = Some(format!("Saving failed: {e}"));
                }
            }
            Message::UpdateChecked(result) => return self.update_checked(result),
            Message::UpdateInstall => return self.update_install(),
            Message::UpdateInstalled(result) => {
                if let UpdateState::Installing(release) =
                    std::mem::replace(&mut self.update, UpdateState::Idle)
                {
                    self.update = match result {
                        Ok(installed) => UpdateState::Installed(installed),
                        Err(e) => UpdateState::Failed(release, e),
                    };
                    #[cfg(feature = "update-e2e")]
                    if matches!(self.update, UpdateState::Installed(_))
                        && std::env::var_os("RAPIDPOST_UPDATE_AUTOINSTALL").is_some()
                    {
                        return Task::done(Message::UpdateRelaunch);
                    }
                }
            }
            Message::UpdateRelaunch => {
                if matches!(self.update, UpdateState::Installed(_)) {
                    // Save first so the new instance loads the current workspace.
                    return Task::perform(
                        storage::save_async(self.ws.clone()),
                        Message::UpdateSavedForRestart,
                    );
                }
            }
            Message::UpdateSavedForRestart(result) => {
                let UpdateState::Installed(installed) = &self.update else {
                    return Task::none();
                };
                match result.and_then(|()| update::relaunch(&installed.relaunch)) {
                    Ok(()) => return iced::exit(),
                    // Stay open: quitting now could lose the workspace or leave no app running.
                    Err(e) => self.status = Some(format!("Restart failed: {e}")),
                }
            }
            Message::UpdateOpenPage => {
                let page = match &self.update {
                    UpdateState::Available(r) | UpdateState::Installing(r) | UpdateState::Failed(r, _) => {
                        Some(r.page_url.clone())
                    }
                    _ => None,
                };
                if let Some(Err(e)) = page.map(|url| update::open_in_browser(&url)) {
                    self.status = Some(e);
                }
            }
            Message::UpdateDismiss => {
                if !matches!(self.update, UpdateState::Installing(_)) {
                    self.update = UpdateState::Idle;
                }
            }
        }
        Task::none()
    }

    fn update_checked(&mut self, result: Result<Option<update::Release>, String>) -> Task<Message> {
        // A failed or empty check stays silent: the app works the same without it.
        if let Ok(Some(release)) = result {
            self.update = UpdateState::Available(release);
            #[cfg(feature = "update-e2e")]
            if std::env::var_os("RAPIDPOST_UPDATE_AUTOINSTALL").is_some() {
                return self.update_install();
            }
        }
        Task::none()
    }

    fn update_install(&mut self) -> Task<Message> {
        let release = match &self.update {
            UpdateState::Available(r) | UpdateState::Failed(r, _) => r.clone(),
            _ => return Task::none(),
        };
        self.update = UpdateState::Installing(release.clone());
        Task::perform(update::download_and_install(release), Message::UpdateInstalled)
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        // While a dialog is open the shortcuts would act on a tab the dialog does not refer to.
        if self.dialog.is_some() {
            return Task::none();
        }
        match shortcut {
            Shortcut::Send => self.send(),
            Shortcut::Save => self.save_active(),
            Shortcut::NewTab => {
                self.open_tab(Request::default(), None);
                Task::none()
            }
            Shortcut::CloseTab => {
                let index = self.active_index();
                self.close_tab(index);
                Task::none()
            }
        }
    }

    fn send(&mut self) -> Task<Message> {
        let index = self.active_index();
        let (uid, origin, req) = {
            let tab = &self.tabs[index];
            if tab.sending {
                return Task::none();
            }
            (tab.uid, tab.origin, tab.req.clone())
        };
        let resolved = self.resolve_for(&req, origin);
        let (task, handle) =
            Task::perform(http::send(resolved), move |result| Message::Response(uid, result)).abortable();
        let tab = &mut self.tabs[index];
        tab.clear_response();
        tab.sent_request = Some(req);
        tab.sending = true;
        tab.abort = Some(handle);
        task
    }

    fn cancel(&mut self) {
        let tab = self.tab_mut();
        if let Some(handle) = tab.abort.take() {
            handle.abort();
        }
        tab.sending = false;
        tab.error = Some("Request cancelled".into());
    }

    fn on_response(&mut self, uid: u64, result: Result<Response, String>) {
        let Some(index) = self.tabs.iter().position(|t| t.uid == uid) else {
            return;
        };
        let tab = &mut self.tabs[index];
        tab.sending = false;
        tab.abort = None;
        // The history records the request that was sent, not what the tab shows now.
        let sent = tab.sent_request.take().unwrap_or_else(|| tab.req.clone());
        let entry: (Request, Option<u16>, Option<u128>) = match result {
            Ok(resp) => {
                let status = Some(resp.status);
                let elapsed = Some(resp.elapsed_ms);
                tab.set_response(resp);
                (sent, status, elapsed)
            }
            Err(e) => {
                tab.error = Some(e);
                (sent, None, None)
            }
        };
        self.push_history(entry.0, entry.1, entry.2);
        self.ws_dirty = true;
    }

    fn save_active(&mut self) -> Task<Message> {
        let (origin, req) = {
            let tab = self.tab();
            (tab.origin, tab.req.clone())
        };
        let existing = origin.filter(|id| self.ws.collections.iter().any(|c| c.id == *id));
        match existing {
            Some(collection) => {
                let collection = put_request(&mut self.ws, Some(collection), &req);
                self.mark_saved(req.id, collection);
                self.ws_dirty = true;
                self.status = Some(format!("Saved \"{}\"", req.name));
            }
            None => {
                let choice = self.collection_choices().into_iter().next();
                self.dialog = Some(Dialog::Save { choice });
            }
        }
        Task::none()
    }

    fn confirm_save(&mut self) {
        let target = match &self.dialog {
            Some(Dialog::Save { choice }) => choice.as_ref().and_then(|c| c.id),
            _ => return,
        };
        self.dialog = None;
        let req = self.tab().req.clone();
        let collection = put_request(&mut self.ws, target, &req);
        self.mark_saved(req.id, collection);
        self.ws_dirty = true;
        self.status = Some(format!("Saved \"{}\"", req.name));
    }

    fn snippet(&self, lang: Language) -> String {
        let tab = self.tab();
        let resolved = self.resolve_for(&tab.req, tab.origin);
        codegen::generate(&resolved, lang)
    }

    fn open_code(&mut self) {
        self.set_code_lang(Language::Curl);
    }

    fn set_code_lang(&mut self, lang: Language) {
        let snippet = self.snippet(lang);
        let content = text_editor::Content::with_text(&snippet);
        self.dialog = Some(Dialog::Code {
            lang,
            snippet,
            content,
        });
    }

    fn import_text(&mut self, text: &str) -> Result<String, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Paste a cURL command or a Postman JSON document first.".into());
        }
        if trimmed
            .get(..4)
            .is_some_and(|head| head.eq_ignore_ascii_case("curl"))
        {
            let req = curl::parse_curl(trimmed)?;
            self.open_tab(req, None);
            return Ok("Opened the cURL request in a new tab".into());
        }
        let value: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| format!("Neither cURL nor JSON: {e}"))?;
        if value.get("info").is_some() {
            let mut collection = postman::import_collection(trimmed)?;
            self.make_collection_ids_unique(&mut collection);
            let name = collection.name.clone();
            self.ws.collections.push(collection);
            self.ws_dirty = true;
            Ok(format!("Imported collection \"{name}\""))
        } else if value.get("values").is_some() {
            let mut env = postman::import_environment(trimmed)?;
            self.make_environment_id_unique(&mut env);
            let name = env.name.clone();
            self.ws.environments.push(env);
            self.ws_dirty = true;
            Ok(format!("Imported environment \"{name}\""))
        } else {
            Err("The JSON is neither a Postman collection nor a Postman environment".into())
        }
    }

    fn finish_import(&mut self, result: Result<String, String>) {
        match result {
            Ok(message) => {
                self.dialog = None;
                self.status = Some(message);
            }
            Err(e) => {
                if let Some(Dialog::Import { error, .. }) = self.dialog.as_mut() {
                    *error = Some(e);
                } else {
                    self.status = Some(e);
                }
            }
        }
    }

    fn export_collection(&self) -> Task<Message> {
        let Some(Dialog::Export {
            collection: Some(choice),
            ..
        }) = &self.dialog
        else {
            return Task::none();
        };
        let Some(id) = choice.id else {
            return Task::none();
        };
        let Some(collection) = self.collection(id) else {
            return Task::none();
        };
        let json = postman::export_collection(collection);
        let name = format!("{}.postman_collection.json", safe_file_stem(&collection.name));
        Task::perform(save_export(name, json), Message::Exported)
    }

    fn export_environment(&self) -> Task<Message> {
        let Some(Dialog::Export {
            environment: Some(choice),
            ..
        }) = &self.dialog
        else {
            return Task::none();
        };
        let Some(id) = choice.id else {
            return Task::none();
        };
        let Some(env) = self.ws.environments.iter().find(|e| e.id == id) else {
            return Task::none();
        };
        let json = postman::export_environment(env);
        let name = format!("{}.postman_environment.json", safe_file_stem(&env.name));
        Task::perform(save_export(name, json), Message::Exported)
    }
}

fn safe_file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if stem.trim().is_empty() {
        "export".into()
    } else {
        stem
    }
}

/// Native file picker for import; returns the file's text, or None when cancelled.
async fn pick_import_file() -> Option<String> {
    let handle = rfd::AsyncFileDialog::new()
        .set_title("Choose a file to import")
        .add_filter("Postman JSON, cURL or text", &["json", "txt", "sh", "curl"])
        .pick_file()
        .await?;
    let bytes = handle.read().await;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Native save dialog. `Ok(None)` when the user cancelled.
async fn save_export(name: String, contents: String) -> Result<Option<String>, String> {
    let Some(handle) = rfd::AsyncFileDialog::new()
        .set_file_name(name)
        .add_filter("JSON", &["json"])
        .save_file()
        .await
    else {
        return Ok(None);
    };
    handle
        .write(contents.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    Ok(Some(handle.file_name()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapidpost::model::{Environment, Workspace};

    fn app_with_env() -> (App, Uuid) {
        let mut env = Environment::new("dev");
        let id = env.id;
        env.variables.clear();
        let ws = Workspace {
            environments: vec![env],
            ..Workspace::default()
        };
        (App::new(ws), id)
    }

    /// End-to-end: URL typed into the UI -> variable resolution -> real HTTP call.
    /// Run with `cargo test --bin rapidpost -- --ignored`.
    #[test]
    #[ignore]
    fn typed_url_with_env_var_is_sent_once() {
        let (mut app, env) = app_with_env();
        app.ws.environments[0]
            .variables
            .push(rapidpost::model::KeyValue::new("bv", "x y"));
        app.ws.active_environment = Some(env);
        let _ = app.handle(Message::UrlChanged("https://httpbin.org/get?a=1&b={{bv}}".into()));
        let tab = &app.tabs[app.active_index()];
        let resolved = app.resolve_for(&tab.req, tab.origin);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let resp = rt
            .block_on(rapidpost::http::send(resolved))
            .expect("request failed");
        assert_eq!(resp.status, 200);
        let v: serde_json::Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(v["args"], serde_json::json!({"a": "1", "b": "x y"}), "{v}");
    }

    #[test]
    fn variable_grid_edit_marks_workspace_dirty() {
        let (mut app, env) = app_with_env();
        app.pane = Pane::Variables(VarTarget::Environment(env));
        app.ws_dirty = false;
        let _ = app.handle(Message::Grid(GridKind::Vars, GridEdit::Key(0, "host".into())));
        assert!(app.ws_dirty);
        assert_eq!(app.ws.environments[0].variables[0].key, "host");
    }

    #[test]
    fn tab_grid_edit_does_not_touch_workspace() {
        let (mut app, _) = app_with_env();
        app.ws_dirty = false;
        let _ = app.handle(Message::Grid(GridKind::Headers, GridEdit::Key(0, "x".into())));
        assert!(!app.ws_dirty);
    }

    #[test]
    fn shortcuts_are_ignored_while_a_dialog_is_open() {
        let (mut app, _) = app_with_env();
        app.dialog = Some(Dialog::Save { choice: None });
        let before = app.tabs.len();
        let _ = app.handle(Message::Shortcut(Shortcut::NewTab));
        assert_eq!(app.tabs.len(), before);
    }

    #[test]
    fn history_records_the_request_that_was_sent() {
        let (mut app, _) = app_with_env();
        app.tab_mut().req.url = "https://a.example/x".into();
        let uid = app.tab().uid;
        let _ = app.handle(Message::Send);
        app.tab_mut().req.url = "https://b.example".into();
        let _ = app.handle(Message::Response(uid, Err("boom".into())));
        let entry = app.ws.history.last().expect("history entry");
        assert_eq!(entry.request.url, "https://a.example/x");
    }
}
