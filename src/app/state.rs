//! Application state, message types and pure helpers (tree editing, URL/param sync,
//! key/value grids, auth and body helpers). No widgets live in this module.

use std::collections::HashSet;

use iced::task;
use iced::widget::text_editor;
use iced::{Task, Theme};
use uuid::Uuid;

use rapidpost::codegen::Language;
use rapidpost::model::{
    Auth, Body, Collection, Environment, Item, KeyValue, Method, RawLanguage, Request, Response, Workspace,
};
use rapidpost::{storage, update, vars};

use super::style;

pub const HISTORY_LIMIT: usize = 200;

/// Entry of a pick_list. `id == None` stands for "No Environment".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: Option<Uuid>,
    pub label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Collections,
    History,
    Environments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReqTab {
    Params,
    Auth,
    Headers,
    Body,
}

impl ReqTab {
    pub const ALL: [ReqTab; 4] = [ReqTab::Params, ReqTab::Auth, ReqTab::Headers, ReqTab::Body];

    pub fn label(self) -> &'static str {
        match self {
            ReqTab::Params => "Params",
            ReqTab::Auth => "Authorization",
            ReqTab::Headers => "Headers",
            ReqTab::Body => "Body",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespTab {
    Body,
    Headers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    None,
    Bearer,
    Basic,
    ApiKey,
}

impl AuthKind {
    pub const ALL: [AuthKind; 4] = [
        AuthKind::None,
        AuthKind::Bearer,
        AuthKind::Basic,
        AuthKind::ApiKey,
    ];

    pub fn of(auth: &Auth) -> Self {
        match auth {
            Auth::None => AuthKind::None,
            Auth::Bearer { .. } => AuthKind::Bearer,
            Auth::Basic { .. } => AuthKind::Basic,
            Auth::ApiKey { .. } => AuthKind::ApiKey,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AuthKind::None => "None",
            AuthKind::Bearer => "Bearer",
            AuthKind::Basic => "Basic",
            AuthKind::ApiKey => "API Key",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    None,
    Raw,
    UrlEncoded,
    FormData,
}

impl BodyKind {
    pub const ALL: [BodyKind; 4] = [
        BodyKind::None,
        BodyKind::Raw,
        BodyKind::UrlEncoded,
        BodyKind::FormData,
    ];

    pub fn of(body: &Body) -> Self {
        match body {
            Body::None => BodyKind::None,
            Body::Raw { .. } => BodyKind::Raw,
            Body::UrlEncoded(_) => BodyKind::UrlEncoded,
            Body::FormData(_) => BodyKind::FormData,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BodyKind::None => "None",
            BodyKind::Raw => "Raw",
            BodyKind::UrlEncoded => "x-www-form-urlencoded",
            BodyKind::FormData => "form-data",
        }
    }
}

/// Which key/value grid an edit belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKind {
    Params,
    Headers,
    UrlEncoded,
    FormData,
    Vars,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridEdit {
    Enabled(usize, bool),
    Key(usize, String),
    Value(usize, String),
    Delete(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthField {
    Token,
    Username,
    Password,
    ApiKeyName,
    ApiKeyValue,
}

/// Where a variables grid writes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarTarget {
    Globals,
    Environment(Uuid),
    Collection(Uuid),
}

/// What the main area shows below the tab bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Request,
    Variables(VarTarget),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Send,
    Save,
    NewTab,
    CloseTab,
}

pub enum Dialog {
    Import {
        text: text_editor::Content,
        error: Option<String>,
    },
    Export {
        collection: Option<Choice>,
        environment: Option<Choice>,
    },
    Save {
        choice: Option<Choice>,
    },
    Code {
        lang: Language,
        snippet: String,
        content: text_editor::Content,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    // tabs
    SelectTab(usize),
    CloseTab(usize),
    NewTab,
    Shortcut(Shortcut),
    // sidebar
    Section(Section),
    TreeToggle(Uuid),
    TreeOpen(Uuid),
    NewCollection,
    NewFolder,
    AddCurrentRequest,
    RenameStart(Uuid),
    RenameInput(String),
    RenameCommit,
    DeleteNode(Uuid),
    HistoryOpen(usize),
    HistoryClear,
    EnvSelect(Uuid),
    EnvNew,
    OpenVars(VarTarget),
    // top bar and dialogs
    EnvChosen(Choice),
    OpenImport,
    OpenExport,
    CloseDialog,
    ImportEdit(text_editor::Action),
    ImportSubmit,
    ImportPickFile,
    ImportFileLoaded(Option<String>),
    ExportPickCollection(Choice),
    ExportPickEnvironment(Choice),
    ExportCollection,
    ExportEnvironment,
    Exported(Result<Option<String>, String>),
    SavePick(Choice),
    SaveConfirm,
    CodeLang(Language),
    CodeEdit(text_editor::Action),
    CopyCode,
    // request
    MethodChosen(Method),
    UrlChanged(String),
    Send,
    Cancel,
    Save,
    OpenCode,
    ReqTab(ReqTab),
    AuthKind(AuthKind),
    AuthField(AuthField, String),
    AuthInHeader(bool),
    BodyKind(BodyKind),
    RawLanguage(RawLanguage),
    BodyEdit(text_editor::Action),
    Grid(GridKind, GridEdit),
    // response
    Response(u64, Result<Response, String>),
    RespTab(RespTab),
    RespPretty(bool),
    RespEdit(text_editor::Action),
    CopyBody,
    // persistence
    Saved(Result<(), String>),
    // self-update
    UpdateChecked(Result<Option<update::Release>, String>),
    UpdateInstall,
    UpdateInstalled(Result<update::Installed, String>),
    UpdateRelaunch,
    UpdateSavedForRestart(Result<(), String>),
    UpdateOpenPage,
    UpdateDismiss,
}

/// Self-update banner state. `Idle` shows nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Available(update::Release),
    Installing(update::Release),
    Installed(update::Installed),
    Failed(update::Release, String),
}

/// One open request tab. `req` is the working copy; `origin` is the collection it belongs to.
pub struct Tab {
    pub uid: u64,
    pub req: Request,
    pub origin: Option<Uuid>,
    pub body: text_editor::Content,
    pub req_tab: ReqTab,
    pub resp_tab: RespTab,
    pub pretty: bool,
    pub response: Option<Response>,
    pub resp_content: text_editor::Content,
    pub error: Option<String>,
    pub sending: bool,
    pub abort: Option<task::Handle>,
    /// Text shown in the URL bar. `req.url` holds only the base; the query lives in `req.params`.
    pub url_text: String,
    /// The request as it was sent, recorded in history when the response arrives.
    pub sent_request: Option<Request>,
}

impl Tab {
    pub fn new(uid: u64, mut req: Request, origin: Option<Uuid>) -> Self {
        // A query typed into `req.url` (older files, pasted URLs) moves into the params, so
        // that building the request does not append it a second time.
        if req.url.contains('?') {
            req.params = params_from_url(&req.url, &req.params);
            req.url = url_base(&req.url).to_string();
        }
        let url_text = url_from_params(&req.url, &req.params);
        let body = match &req.body {
            Body::Raw { text, .. } => text_editor::Content::with_text(text),
            _ => text_editor::Content::new(),
        };
        Self {
            uid,
            req,
            origin,
            url_text,
            sent_request: None,
            body,
            req_tab: ReqTab::Params,
            resp_tab: RespTab::Body,
            pretty: true,
            response: None,
            resp_content: text_editor::Content::new(),
            error: None,
            sending: false,
            abort: None,
        }
    }

    pub fn clear_response(&mut self) {
        self.response = None;
        self.error = None;
        self.resp_content = text_editor::Content::new();
    }

    pub fn set_response(&mut self, resp: Response) {
        self.response = Some(resp);
        self.rebuild_response_view();
    }

    /// Re-create the read-only response editor from the stored response.
    pub fn rebuild_response_view(&mut self) {
        let text = match &self.response {
            Some(resp) => response_text(resp, self.pretty),
            None => String::new(),
        };
        self.resp_content = text_editor::Content::with_text(&text);
    }
}

pub struct App {
    pub ws: Workspace,
    pub theme: Theme,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub next_uid: u64,
    pub pane: Pane,
    pub section: Section,
    /// Selected tree node (collection, folder or request).
    pub selected: Option<Uuid>,
    pub collapsed: HashSet<Uuid>,
    /// Node being renamed and its draft name.
    pub rename: Option<(Uuid, String)>,
    pub env_selected: Option<Uuid>,
    pub dialog: Option<Dialog>,
    pub status: Option<String>,
    /// Set by every change to the workspace; `update` persists it afterwards.
    pub ws_dirty: bool,
    pub update: UpdateState,
}

impl App {
    /// Loads the workspace and, unless disabled, checks for a newer release in the background.
    pub fn boot() -> (App, Task<Message>) {
        update::cleanup_leftovers();
        let task = if update::check_enabled() {
            Task::perform(update::check(), Message::UpdateChecked)
        } else {
            Task::none()
        };
        (App::new(storage::load()), task)
    }

    pub fn new(ws: Workspace) -> App {
        let mut app = App {
            ws,
            theme: style::theme(),
            tabs: Vec::new(),
            active: 0,
            next_uid: 1,
            pane: Pane::Request,
            section: Section::Collections,
            selected: None,
            collapsed: HashSet::new(),
            rename: None,
            env_selected: None,
            dialog: None,
            status: None,
            ws_dirty: false,
            update: UpdateState::Idle,
        };
        let tab = app.new_tab(Request::default(), None);
        app.tabs.push(tab);
        app
    }

    /// Index of the active tab, clamped so it is always valid (`tabs` is never empty).
    pub fn active_index(&self) -> usize {
        self.active.min(self.tabs.len().saturating_sub(1))
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active_index()]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        let index = self.active_index();
        &mut self.tabs[index]
    }

    pub fn new_tab(&mut self, req: Request, origin: Option<Uuid>) -> Tab {
        let uid = self.next_uid;
        self.next_uid += 1;
        Tab::new(uid, req, origin)
    }

    pub fn open_tab(&mut self, req: Request, origin: Option<Uuid>) {
        let tab = self.new_tab(req, origin);
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.pane = Pane::Request;
    }

    pub fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if let Some(handle) = self.tabs[index].abort.take() {
            handle.abort();
        }
        if self.tabs.len() == 1 {
            let tab = self.new_tab(Request::default(), None);
            self.tabs[0] = tab;
            self.active = 0;
            return;
        }
        self.tabs.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
    }

    /// Open a request from the tree: focus its tab if already open, else open a copy.
    pub fn open_from_tree(&mut self, id: Uuid) {
        if let Some(pos) = self.tabs.iter().position(|t| t.req.id == id) {
            self.active = pos;
            self.pane = Pane::Request;
            return;
        }
        let found = self
            .ws
            .collections
            .iter()
            .find_map(|c| find_request(&c.items, id).map(|r| (c.id, r.clone())));
        if let Some((cid, req)) = found {
            self.open_tab(req, Some(cid));
        }
    }

    /// Gives an imported collection fresh ids wherever they collide with ids already in the
    /// workspace. Otherwise two copies of one file would share ids, and lookups by id would
    /// pick the wrong copy.
    pub fn make_collection_ids_unique(&self, collection: &mut Collection) {
        let mut taken = self.taken_ids();
        fresh_id(&mut collection.id, &mut taken);
        remap_items_ids(&mut collection.items, &mut taken);
    }

    /// Same as `make_collection_ids_unique`, for an imported environment.
    pub fn make_environment_id_unique(&self, env: &mut Environment) {
        let mut taken = self.taken_ids();
        fresh_id(&mut env.id, &mut taken);
    }

    fn taken_ids(&self) -> HashSet<Uuid> {
        let mut taken = HashSet::new();
        for c in &self.ws.collections {
            taken.insert(c.id);
            collect_item_ids(&c.items, &mut taken);
        }
        taken.extend(self.ws.environments.iter().map(|e| e.id));
        taken
    }

    pub fn mark_saved(&mut self, request_id: Uuid, collection: Uuid) {
        for tab in self.tabs.iter_mut() {
            if tab.req.id == request_id {
                tab.origin = Some(collection);
            }
        }
    }

    pub fn push_history(&mut self, req: Request, status: Option<u16>, elapsed_ms: Option<u128>) {
        self.ws.history.insert(
            0,
            rapidpost::model::HistoryEntry {
                id: Uuid::new_v4(),
                timestamp: chrono::Utc::now(),
                request: req,
                status,
                elapsed_ms,
            },
        );
        self.ws.history.truncate(HISTORY_LIMIT);
    }

    pub fn env_vars(&self) -> Vec<KeyValue> {
        self.ws
            .active_environment
            .and_then(|id| self.ws.environments.iter().find(|e| e.id == id))
            .map(|e| e.variables.clone())
            .unwrap_or_default()
    }

    pub fn collection(&self, id: Uuid) -> Option<&Collection> {
        self.ws.collections.iter().find(|c| c.id == id)
    }

    pub fn collection_vars(&self, id: Option<Uuid>) -> Vec<KeyValue> {
        id.and_then(|id| self.collection(id))
            .map(|c| c.variables.clone())
            .unwrap_or_default()
    }

    /// Run `f` with the variable layers (environment, collection, globals; highest first).
    pub fn with_layers<R>(&self, origin: Option<Uuid>, f: impl FnOnce(&[&[KeyValue]]) -> R) -> R {
        let env = self.env_vars();
        let coll = self.collection_vars(origin);
        let layers: [&[KeyValue]; 3] = [&env, &coll, &self.ws.globals];
        f(&layers)
    }

    pub fn resolve_for(&self, req: &Request, origin: Option<Uuid>) -> Request {
        self.with_layers(origin, |layers| vars::resolve_request(req, layers))
    }

    pub fn find_request_anywhere(&self, id: Uuid) -> Option<&Request> {
        self.ws
            .collections
            .iter()
            .find_map(|c| find_request(&c.items, id))
    }

    /// A tab is dirty when its working copy differs from the saved copy in a collection
    /// (an unsaved tab counts as dirty once it has a URL).
    pub fn is_dirty(&self, tab: &Tab) -> bool {
        match self.find_request_anywhere(tab.req.id) {
            Some(saved) => *saved != tab.req,
            None => !tab.req.url.is_empty(),
        }
    }

    pub fn collection_choices(&self) -> Vec<Choice> {
        self.ws
            .collections
            .iter()
            .map(|c| Choice {
                id: Some(c.id),
                label: c.name.clone(),
            })
            .collect()
    }

    pub fn environment_choices(&self) -> Vec<Choice> {
        self.ws
            .environments
            .iter()
            .map(|e| Choice {
                id: Some(e.id),
                label: e.name.clone(),
            })
            .collect()
    }

    pub fn top_environment_choices(&self) -> Vec<Choice> {
        let mut choices = vec![Choice {
            id: None,
            label: "No Environment".into(),
        }];
        choices.extend(self.environment_choices());
        choices
    }

    pub fn vars_ref(&self, target: VarTarget) -> Option<&Vec<KeyValue>> {
        match target {
            VarTarget::Globals => Some(&self.ws.globals),
            VarTarget::Environment(id) => self
                .ws
                .environments
                .iter()
                .find(|e| e.id == id)
                .map(|e| &e.variables),
            VarTarget::Collection(id) => self.collection(id).map(|c| &c.variables),
        }
    }

    pub fn vars_mut(&mut self, target: VarTarget) -> Option<&mut Vec<KeyValue>> {
        match target {
            VarTarget::Globals => Some(&mut self.ws.globals),
            VarTarget::Environment(id) => self
                .ws
                .environments
                .iter_mut()
                .find(|e| e.id == id)
                .map(|e| &mut e.variables),
            VarTarget::Collection(id) => self
                .ws
                .collections
                .iter_mut()
                .find(|c| c.id == id)
                .map(|c| &mut c.variables),
        }
    }

    pub fn vars_title(&self, target: VarTarget) -> String {
        match target {
            VarTarget::Globals => "Globals".into(),
            VarTarget::Environment(id) => {
                let name = self
                    .ws
                    .environments
                    .iter()
                    .find(|e| e.id == id)
                    .map_or("?", |e| e.name.as_str());
                format!("Environment: {name}")
            }
            VarTarget::Collection(id) => {
                let name = self.collection(id).map_or("?", |c| c.name.as_str());
                format!("Collection variables: {name}")
            }
        }
    }

    /// Drop a pending rename unless it belongs to `keep` (called on tree clicks).
    pub fn leave_rename(&mut self, keep: Uuid) {
        if matches!(&self.rename, Some((rid, _)) if *rid != keep) {
            self.rename = None;
        }
    }

    pub fn is_renaming(&self, id: Uuid) -> bool {
        matches!(&self.rename, Some((rid, _)) if *rid == id)
    }

    pub fn node_name(&self, id: Uuid) -> Option<String> {
        if let Some(e) = self.ws.environments.iter().find(|e| e.id == id) {
            return Some(e.name.clone());
        }
        if let Some(c) = self.collection(id) {
            return Some(c.name.clone());
        }
        self.ws.collections.iter().find_map(|c| item_name(&c.items, id))
    }

    /// Rename an environment, collection, folder or request. Returns true when something changed.
    pub fn rename_node(&mut self, id: Uuid, name: &str) -> bool {
        let changed = if let Some(e) = self.ws.environments.iter_mut().find(|e| e.id == id) {
            e.name = name.to_string();
            true
        } else if let Some(c) = self.ws.collections.iter_mut().find(|c| c.id == id) {
            c.name = name.to_string();
            true
        } else {
            self.ws
                .collections
                .iter_mut()
                .any(|c| rename_item(&mut c.items, id, name))
        };
        if changed {
            for tab in self.tabs.iter_mut() {
                if tab.req.id == id {
                    tab.req.name = name.to_string();
                }
            }
        }
        changed
    }

    pub fn delete_node(&mut self, id: Uuid) {
        if let Some(pos) = self.ws.collections.iter().position(|c| c.id == id) {
            self.ws.collections.remove(pos);
            for tab in self.tabs.iter_mut() {
                if tab.origin == Some(id) {
                    tab.origin = None;
                }
            }
        } else if let Some(pos) = self.ws.environments.iter().position(|e| e.id == id) {
            self.ws.environments.remove(pos);
            if self.ws.active_environment == Some(id) {
                self.ws.active_environment = None;
            }
            if self.env_selected == Some(id) {
                self.env_selected = None;
            }
        } else {
            for c in self.ws.collections.iter_mut() {
                if remove_item(&mut c.items, id) {
                    break;
                }
            }
        }
        if self.selected == Some(id) {
            self.selected = None;
        }
        if self.pane == Pane::Variables(VarTarget::Environment(id))
            || self.pane == Pane::Variables(VarTarget::Collection(id))
        {
            self.pane = Pane::Request;
        }
        if matches!(&self.rename, Some((rid, _)) if *rid == id) {
            self.rename = None;
        }
    }

    /// Apply a grid edit to the rows the grid kind points at.
    pub fn apply_grid(&mut self, kind: GridKind, edit: GridEdit) {
        match kind {
            GridKind::Params => {
                let t = self.tab_mut();
                apply_rows(&mut t.req.params, edit);
                t.url_text = url_from_params(&t.req.url, &t.req.params);
            }
            GridKind::Headers => apply_rows(&mut self.tab_mut().req.headers, edit),
            GridKind::UrlEncoded | GridKind::FormData => {
                if let Some(rows) = body_rows_mut(&mut self.tab_mut().req.body) {
                    apply_rows(rows, edit);
                }
            }
            GridKind::Vars => {
                if let Pane::Variables(target) = self.pane {
                    if let Some(rows) = self.vars_mut(target) {
                        apply_rows(rows, edit);
                        // Variables are workspace data, so the change must be persisted.
                        self.ws_dirty = true;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Pure helpers on the request tree and on key/value rows.
// ---------------------------------------------------------------------------

fn fresh_id(id: &mut Uuid, taken: &mut HashSet<Uuid>) {
    if !taken.insert(*id) {
        *id = Uuid::new_v4();
        taken.insert(*id);
    }
}

fn remap_items_ids(items: &mut [Item], taken: &mut HashSet<Uuid>) {
    for item in items.iter_mut() {
        match item {
            Item::Folder {
                id, items: children, ..
            } => {
                fresh_id(id, taken);
                remap_items_ids(children, taken);
            }
            Item::Request(r) => fresh_id(&mut r.id, taken),
        }
    }
}

fn collect_item_ids(items: &[Item], taken: &mut HashSet<Uuid>) {
    for item in items {
        match item {
            Item::Folder {
                id, items: children, ..
            } => {
                taken.insert(*id);
                collect_item_ids(children, taken);
            }
            Item::Request(r) => {
                taken.insert(r.id);
            }
        }
    }
}

pub fn item_id(item: &Item) -> Uuid {
    match item {
        Item::Folder { id, .. } => *id,
        Item::Request(r) => r.id,
    }
}

pub fn find_request(items: &[Item], id: Uuid) -> Option<&Request> {
    items.iter().find_map(|item| match item {
        Item::Request(r) if r.id == id => Some(r),
        Item::Request(_) => None,
        Item::Folder { items: children, .. } => find_request(children, id),
    })
}

pub fn contains_node(items: &[Item], id: Uuid) -> bool {
    items.iter().any(|item| match item {
        Item::Request(r) => r.id == id,
        Item::Folder {
            id: fid,
            items: children,
            ..
        } => *fid == id || contains_node(children, id),
    })
}

pub fn item_name(items: &[Item], id: Uuid) -> Option<String> {
    items.iter().find_map(|item| match item {
        Item::Folder {
            id: fid,
            name,
            items: children,
        } => {
            if *fid == id {
                Some(name.clone())
            } else {
                item_name(children, id)
            }
        }
        Item::Request(r) => (r.id == id).then(|| r.name.clone()),
    })
}

/// Replace the stored copy of `req` (matched by id) in place. Returns true when found.
pub fn replace_request(items: &mut [Item], req: &Request) -> bool {
    items.iter_mut().any(|item| match item {
        Item::Request(r) if r.id == req.id => {
            *r = req.clone();
            true
        }
        Item::Request(_) => false,
        Item::Folder { items: children, .. } => replace_request(children, req),
    })
}

pub fn folder_children_mut(items: &mut [Item], id: Uuid) -> Option<&mut Vec<Item>> {
    for item in items.iter_mut() {
        if let Item::Folder {
            id: fid,
            items: children,
            ..
        } = item
        {
            if *fid == id {
                return Some(children);
            }
            if let Some(found) = folder_children_mut(children, id) {
                return Some(found);
            }
        }
    }
    None
}

pub fn remove_item(items: &mut Vec<Item>, id: Uuid) -> bool {
    if let Some(pos) = items.iter().position(|item| item_id(item) == id) {
        items.remove(pos);
        return true;
    }
    items.iter_mut().any(|item| match item {
        Item::Folder { items: children, .. } => remove_item(children, id),
        Item::Request(_) => false,
    })
}

pub fn rename_item(items: &mut [Item], id: Uuid, name: &str) -> bool {
    items.iter_mut().any(|item| match item {
        Item::Folder {
            id: fid,
            name: fname,
            items: children,
        } => {
            if *fid == id {
                *fname = name.to_string();
                true
            } else {
                rename_item(children, id, name)
            }
        }
        Item::Request(r) => {
            if r.id == id {
                r.name = name.to_string();
                true
            } else {
                false
            }
        }
    })
}

/// Insert `item` into the collection or folder `target` (a request target means its
/// collection). Falls back to the first collection; creates one when none exists.
/// Returns the id of the collection that received the item.
pub fn insert_item(ws: &mut Workspace, target: Option<Uuid>, item: Item) -> Uuid {
    if ws.collections.is_empty() {
        ws.collections.push(Collection::new("My Collection"));
    }
    let index = target
        .and_then(|t| {
            ws.collections
                .iter()
                .position(|c| c.id == t || contains_node(&c.items, t))
        })
        .unwrap_or(0);
    let col = &mut ws.collections[index];
    let id = col.id;
    let folder = target.filter(|t| *t != id);
    match folder.and_then(|f| folder_children_mut(&mut col.items, f)) {
        Some(children) => children.push(item),
        None => col.items.push(item),
    }
    id
}

/// Save `req` into the collection tree: replace the existing copy, or insert it at `target`.
pub fn put_request(ws: &mut Workspace, target: Option<Uuid>, req: &Request) -> Uuid {
    for col in ws.collections.iter_mut() {
        if replace_request(&mut col.items, req) {
            return col.id;
        }
    }
    insert_item(ws, target, Item::Request(req.clone()))
}

/// Apply an edit to a key/value list. Index `len` is the always-present empty row, which
/// becomes a real row as soon as it is typed into.
pub fn apply_rows(rows: &mut Vec<KeyValue>, edit: GridEdit) {
    match edit {
        GridEdit::Enabled(i, on) => {
            if let Some(row) = rows.get_mut(i) {
                row.enabled = on;
            }
        }
        GridEdit::Key(i, key) => row_for_edit(rows, i).key = key,
        GridEdit::Value(i, value) => row_for_edit(rows, i).value = value,
        GridEdit::Delete(i) => {
            if i < rows.len() {
                rows.remove(i);
            }
        }
    }
}

fn row_for_edit(rows: &mut Vec<KeyValue>, index: usize) -> &mut KeyValue {
    if index >= rows.len() {
        rows.resize(index + 1, KeyValue::default());
    }
    &mut rows[index]
}

/// The URL without its query string (the part `req.url` keeps).
pub fn url_base(url: &str) -> &str {
    url.split_once('?').map_or(url, |(base, _)| base)
}

/// Query parameters parsed from the URL. Disabled rows and rows with an empty key of `old`
/// are kept at the end: the URL cannot represent them, so typing elsewhere must not drop them.
pub fn params_from_url(url: &str, old: &[KeyValue]) -> Vec<KeyValue> {
    let query = url
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(""))
        .unwrap_or("");
    let mut out: Vec<KeyValue> = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(k, v)| !(k.is_empty() && v.is_empty()))
        .map(|(k, v)| KeyValue::new(k.into_owned(), v.into_owned()))
        .collect();
    out.extend(old.iter().filter(|kv| !kv.enabled || kv.key.is_empty()).cloned());
    out
}

/// URL rebuilt from its base and the enabled params. `{{vars}}` are kept readable.
pub fn url_from_params(url: &str, params: &[KeyValue]) -> String {
    let base = url_base(url);
    let query: Vec<String> = params
        .iter()
        .filter(|p| p.enabled && !p.key.is_empty())
        .map(|p| format!("{}={}", encode_component(&p.key), encode_component(&p.value)))
        .collect();
    if query.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", query.join("&"))
    }
}

fn encode_component(s: &str) -> String {
    vars::encode_keep_placeholders(s)
}

pub fn set_auth_kind(auth: &mut Auth, kind: AuthKind) {
    if AuthKind::of(auth) == kind {
        return;
    }
    *auth = match kind {
        AuthKind::None => Auth::None,
        AuthKind::Bearer => Auth::Bearer { token: String::new() },
        AuthKind::Basic => Auth::Basic {
            username: String::new(),
            password: String::new(),
        },
        AuthKind::ApiKey => Auth::ApiKey {
            key: String::new(),
            value: String::new(),
            in_header: true,
        },
    };
}

pub fn set_auth_field(auth: &mut Auth, field: AuthField, value: String) {
    match (auth, field) {
        (Auth::Bearer { token }, AuthField::Token) => *token = value,
        (Auth::Basic { username, .. }, AuthField::Username) => *username = value,
        (Auth::Basic { password, .. }, AuthField::Password) => *password = value,
        (Auth::ApiKey { key, .. }, AuthField::ApiKeyName) => *key = value,
        (Auth::ApiKey { value: slot, .. }, AuthField::ApiKeyValue) => *slot = value,
        _ => {}
    }
}

pub fn set_body_kind(body: &mut Body, kind: BodyKind) {
    if BodyKind::of(body) == kind {
        return;
    }
    *body = match kind {
        BodyKind::None => Body::None,
        BodyKind::Raw => Body::Raw {
            language: RawLanguage::default(),
            text: String::new(),
        },
        BodyKind::UrlEncoded => Body::UrlEncoded(Vec::new()),
        BodyKind::FormData => Body::FormData(Vec::new()),
    };
}

pub fn body_rows_mut(body: &mut Body) -> Option<&mut Vec<KeyValue>> {
    match body {
        Body::UrlEncoded(rows) | Body::FormData(rows) => Some(rows),
        _ => None,
    }
}

/// Response text for the body editor: pretty-printed JSON when requested and parseable.
pub fn response_text(resp: &Response, pretty: bool) -> String {
    if pretty {
        if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&resp.body) {
            if let Ok(text) = serde_json::to_string_pretty(&value) {
                return text;
            }
        }
    }
    resp.body_text()
}

pub fn human_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.2} MB", b / (KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_and_params_sync() {
        let params = params_from_url("http://h/p?a=1&b=x+y", &[]);
        assert_eq!(params.len(), 2);
        assert_eq!(params[1].value, "x y");
        let mut edited = params.clone();
        edited[0].value = "{{id}}".into();
        assert_eq!(
            url_from_params("http://h/p?a=1", &edited),
            "http://h/p?a={{id}}&b=x+y"
        );
        let mut disabled = edited.clone();
        disabled[0].enabled = false;
        let kept = params_from_url("http://h/p", &disabled);
        assert_eq!(kept.len(), 1);
        assert!(!kept[0].enabled);
    }

    #[test]
    fn imported_ids_are_made_unique_against_the_workspace() {
        let mut ws_app = App::new(Workspace::default());
        let mut existing = Collection::new("A");
        let shared = Request::default();
        existing.items.push(Item::Request(shared.clone()));
        ws_app.ws.collections.push(existing.clone());

        let mut imported = existing.clone();
        imported.name = "B".into();
        ws_app.make_collection_ids_unique(&mut imported);
        assert_ne!(imported.id, existing.id);
        let Item::Request(r) = &imported.items[0] else {
            panic!("request expected")
        };
        assert_ne!(r.id, shared.id);
    }

    #[test]
    fn query_lives_only_in_params() {
        let req = Request {
            url: "https://h/p?page=2".into(),
            ..Request::default()
        };
        let tab = Tab::new(1, req, None);
        assert_eq!(tab.req.url, "https://h/p");
        assert_eq!(tab.req.params, vec![KeyValue::new("page", "2")]);
        assert_eq!(tab.url_text, "https://h/p?page=2");
        assert_eq!(
            rapidpost::http::build_url(&tab.req).unwrap().as_str(),
            "https://h/p?page=2"
        );
    }

    #[test]
    fn enabled_row_with_empty_key_survives_url_edit() {
        let old = vec![KeyValue {
            enabled: true,
            key: String::new(),
            value: "abc".into(),
        }];
        let kept = params_from_url("https://h/p?x=1", &old);
        assert!(kept.iter().any(|kv| kv.value == "abc"), "{kept:?}");
    }

    #[test]
    fn placeholders_stay_readable_in_url_bar() {
        let params = vec![KeyValue::new("base", "{{ base }}")];
        assert_eq!(
            url_from_params("https://h/p", &params),
            "https://h/p?base={{ base }}"
        );
    }

    #[test]
    fn grid_trailing_row_becomes_real() {
        let mut rows: Vec<KeyValue> = Vec::new();
        apply_rows(&mut rows, GridEdit::Key(0, "k".into()));
        apply_rows(&mut rows, GridEdit::Value(0, "v".into()));
        assert_eq!(rows, vec![KeyValue::new("k", "v")]);
        apply_rows(&mut rows, GridEdit::Delete(0));
        assert!(rows.is_empty());
    }

    #[test]
    fn put_and_replace_request() {
        let mut ws = Workspace::default();
        let req = Request {
            name: "a".into(),
            ..Request::default()
        };
        let cid = put_request(&mut ws, None, &req);
        assert_eq!(ws.collections.len(), 1);
        assert_eq!(ws.collections[0].id, cid);
        let renamed = Request {
            name: "b".into(),
            ..req.clone()
        };
        put_request(&mut ws, None, &renamed);
        assert_eq!(ws.collections[0].items.len(), 1);
        assert_eq!(
            find_request(&ws.collections[0].items, req.id).map(|r| r.name.as_str()),
            Some("b")
        );
    }
}
