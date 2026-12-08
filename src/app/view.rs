//! Widget tree. Layout: top bar, sidebar | (tab bar, request editor, response), status bar,
//! with dialogs as a modal overlay.

use iced::widget::{
    button, checkbox, column, container, opaque, pick_list, row, scrollable, space, stack, text, text_editor,
    text_input, Column, Row,
};
use iced::{alignment, Color, Element, Fill, Font, Length};
use uuid::Uuid;

use rapidpost::codegen::Language;
use rapidpost::model::{Auth, Body, Collection, Item, KeyValue, Method, RawLanguage, Response};
use rapidpost::vars;

use super::state::*;
use super::style;

const CENTER_Y: alignment::Vertical = alignment::Vertical::Center;

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let body = column![
            self.top_bar(),
            row![self.sidebar(), self.main_area()].height(Fill),
            self.status_bar(),
        ]
        .height(Fill);
        let base: Element<'_, Message> = container(body)
            .width(Fill)
            .height(Fill)
            .style(style::app_bg)
            .into();
        match &self.dialog {
            Some(dialog) => stack![base, self.dialog_overlay(dialog)].into(),
            None => base,
        }
    }

    fn top_bar(&self) -> Element<'_, Message> {
        let choices = self.top_environment_choices();
        let selected = choices
            .iter()
            .find(|c| c.id == self.ws.active_environment)
            .cloned();
        container(
            row![
                text("RapidPost").size(20).color(style::accent()),
                space().width(Fill),
                text("Environment").size(13).color(style::muted()),
                pick_list(choices, selected, Message::EnvChosen).width(Length::Fixed(220.0)),
                button(text("Import").size(13))
                    .on_press(Message::OpenImport)
                    .style(button::secondary)
                    .padding([6, 12]),
                button(text("Export").size(13))
                    .on_press(Message::OpenExport)
                    .style(button::secondary)
                    .padding([6, 12]),
            ]
            .spacing(10)
            .align_y(CENTER_Y),
        )
        .padding(10)
        .width(Fill)
        .style(style::panel)
        .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let message = self.status.clone().unwrap_or_else(|| "Ready".to_string());
        container(text(message).size(12).color(style::muted()))
            .padding([4, 10])
            .width(Fill)
            .style(style::panel)
            .into()
    }

    fn main_area(&self) -> Element<'_, Message> {
        let content = match self.pane {
            Pane::Request => self.request_view(),
            Pane::Variables(target) => self.vars_panel(target),
        };
        column![self.tab_bar(), content].width(Fill).height(Fill).into()
    }

    // -----------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------

    fn sidebar(&self) -> Element<'_, Message> {
        let switcher = row![
            section_button("Collections", Section::Collections, self.section),
            section_button("History", Section::History, self.section),
            section_button("Environments", Section::Environments, self.section),
        ]
        .spacing(4);
        let content = match self.section {
            Section::Collections => self.collections_panel(),
            Section::History => self.history_panel(),
            Section::Environments => self.environments_panel(),
        };
        container(column![switcher, content].spacing(8).padding(8).height(Fill))
            .width(Length::Fixed(280.0))
            .height(Fill)
            .style(style::panel)
            .into()
    }

    fn collections_panel(&self) -> Element<'_, Message> {
        let toolbar = column![
            row![
                tool_button("New", Some(Message::NewCollection)),
                tool_button("Folder", Some(Message::NewFolder)),
                tool_button("Add request", Some(Message::AddCurrentRequest)),
            ]
            .spacing(4),
            row![
                tool_button("Rename", self.selected.map(Message::RenameStart)),
                tool_button("Delete", self.selected.map(Message::DeleteNode)),
            ]
            .spacing(4),
        ]
        .spacing(4);
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        for collection in &self.ws.collections {
            self.collection_rows(collection, &mut rows);
        }
        if rows.is_empty() {
            rows.push(
                text("No collections yet. Click New.")
                    .size(12)
                    .color(style::muted())
                    .into(),
            );
        }
        column![toolbar, scrollable(column(rows).spacing(2)).height(Fill)]
            .spacing(8)
            .height(Fill)
            .into()
    }

    fn collection_rows<'a>(&'a self, collection: &'a Collection, out: &mut Vec<Element<'a, Message>>) {
        let open = !self.collapsed.contains(&collection.id);
        let line = self
            .tree_row(
                0,
                Some(open),
                collection.id,
                &collection.name,
                Message::TreeToggle(collection.id),
                None,
            )
            .push(tool_button(
                "vars",
                Some(Message::OpenVars(VarTarget::Collection(collection.id))),
            ));
        out.push(line.into());
        if open {
            self.item_rows(&collection.items, 1, out);
        }
    }

    fn item_rows<'a>(&'a self, items: &'a [Item], depth: u16, out: &mut Vec<Element<'a, Message>>) {
        for item in items {
            match item {
                Item::Folder {
                    id,
                    name,
                    items: children,
                } => {
                    let open = !self.collapsed.contains(id);
                    out.push(
                        self.tree_row(depth, Some(open), *id, name, Message::TreeToggle(*id), None)
                            .into(),
                    );
                    if open {
                        self.item_rows(children, depth + 1, out);
                    }
                }
                Item::Request(req) => {
                    out.push(
                        self.tree_row(
                            depth,
                            None,
                            req.id,
                            &req.name,
                            Message::TreeOpen(req.id),
                            Some(req.method),
                        )
                        .into(),
                    );
                }
            }
        }
    }

    /// One line of the tree: indent, optional chevron, optional method, then the label
    /// (or the rename field when this node is being renamed).
    fn tree_row<'a>(
        &'a self,
        depth: u16,
        chevron: Option<bool>,
        id: Uuid,
        name: &'a str,
        press: Message,
        method: Option<Method>,
    ) -> Row<'a, Message> {
        let mut line = row![space().width(Length::Fixed(f32::from(depth) * 14.0))]
            .spacing(4)
            .align_y(CENTER_Y);
        line = match chevron {
            Some(open) => line.push(
                button(text(if open { "v" } else { ">" }).size(11))
                    .on_press(Message::TreeToggle(id))
                    .style(button::text)
                    .padding(2),
            ),
            None => line.push(space().width(Length::Fixed(14.0))),
        };
        if let Some(method) = method {
            line = line.push(
                text(method.as_str())
                    .size(10)
                    .color(style::method_color(method))
                    .width(Length::Fixed(46.0)),
            );
        }
        let label: Element<'a, Message> = if self.is_renaming(id) {
            self.rename_input()
        } else {
            button(text(name).size(13))
                .on_press(press)
                .width(Fill)
                .style(style::pick(self.selected == Some(id)))
                .padding([3, 6])
                .into()
        };
        line.push(label)
    }

    fn rename_input(&self) -> Element<'_, Message> {
        let draft = self.rename.as_ref().map_or("", |(_, value)| value.as_str());
        text_input("Name", draft)
            .on_input(Message::RenameInput)
            .on_submit(Message::RenameCommit)
            .padding(4)
            .width(Fill)
            .into()
    }

    fn history_panel(&self) -> Element<'_, Message> {
        let header = row![
            text(format!("{} entries", self.ws.history.len()))
                .size(12)
                .color(style::muted()),
            space().width(Fill),
            tool_button("Clear", Some(Message::HistoryClear)),
        ]
        .align_y(CENTER_Y);
        let mut list = column![].spacing(2);
        for (i, entry) in self.ws.history.iter().enumerate() {
            let (status_text, status_color) = match entry.status {
                Some(code) => (code.to_string(), style::status_color(code)),
                None => ("ERR".to_string(), style::danger()),
            };
            let line = row![
                text(entry.request.method.as_str())
                    .size(11)
                    .color(style::method_color(entry.request.method))
                    .width(Length::Fixed(52.0)),
                text(entry.request.url.as_str()).size(12).width(Fill),
                text(status_text).size(11).color(status_color),
            ]
            .spacing(6)
            .align_y(CENTER_Y);
            list = list.push(
                button(line)
                    .on_press(Message::HistoryOpen(i))
                    .style(button::text)
                    .width(Fill)
                    .padding([4, 6]),
            );
        }
        column![header, scrollable(list).height(Fill)]
            .spacing(8)
            .height(Fill)
            .into()
    }

    fn environments_panel(&self) -> Element<'_, Message> {
        let toolbar = column![
            row![
                tool_button("New", Some(Message::EnvNew)),
                tool_button("Rename", self.env_selected.map(Message::RenameStart)),
                tool_button("Delete", self.env_selected.map(Message::DeleteNode)),
            ]
            .spacing(4),
            row![tool_button(
                "Globals",
                Some(Message::OpenVars(VarTarget::Globals))
            )]
            .spacing(4),
        ]
        .spacing(4);
        let mut list = column![].spacing(2);
        for env in &self.ws.environments {
            let label: Element<'_, Message> = if self.is_renaming(env.id) {
                self.rename_input()
            } else {
                button(text(env.name.as_str()).size(13))
                    .on_press(Message::EnvSelect(env.id))
                    .width(Fill)
                    .style(style::pick(self.env_selected == Some(env.id)))
                    .padding([3, 6])
                    .into()
            };
            list = list.push(label);
        }
        if self.ws.environments.is_empty() {
            list = list.push(
                text("No environments yet. Click New.")
                    .size(12)
                    .color(style::muted()),
            );
        }
        column![toolbar, scrollable(list).height(Fill)]
            .spacing(8)
            .height(Fill)
            .into()
    }

    // -----------------------------------------------------------------------
    // Tabs and request editor
    // -----------------------------------------------------------------------

    fn tab_bar(&self) -> Element<'_, Message> {
        let active = self.active_index();
        let mut bar = row![].spacing(4).align_y(CENTER_Y);
        for (i, tab) in self.tabs.iter().enumerate() {
            let dirty = if self.is_dirty(tab) { " *" } else { "" };
            let label = row![
                text(tab.req.method.as_str())
                    .size(10)
                    .color(style::method_color(tab.req.method)),
                text(format!("{}{}", tab.req.name, dirty)).size(13),
                button(text("x").size(11))
                    .on_press(Message::CloseTab(i))
                    .style(button::text)
                    .padding([0, 4]),
            ]
            .spacing(6)
            .align_y(CENTER_Y);
            bar = bar.push(
                button(label)
                    .on_press(Message::SelectTab(i))
                    .style(style::pick(i == active))
                    .padding([4, 8]),
            );
        }
        bar = bar.push(
            button(text("+").size(13))
                .on_press(Message::NewTab)
                .style(button::text)
                .padding([2, 8]),
        );
        container(
            scrollable(bar).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default())),
        )
        .padding([4, 8])
        .width(Fill)
        .style(style::panel)
        .into()
    }

    fn request_view(&self) -> Element<'_, Message> {
        let tab = self.tab();
        let url_bar = row![
            pick_list(Method::ALL, Some(tab.req.method), Message::MethodChosen).width(Length::Fixed(110.0)),
            text_input("https://host/path  ({{variables}} allowed)", &tab.url_text)
                .on_input(Message::UrlChanged)
                .on_submit(Message::Send)
                .padding(8)
                .width(Fill),
            send_controls(tab),
            button(text("Save").size(13))
                .on_press(Message::Save)
                .style(button::secondary)
                .padding(8),
            button(text("Code").size(13))
                .on_press(Message::OpenCode)
                .style(button::secondary)
                .padding(8),
        ]
        .spacing(8)
        .align_y(CENTER_Y);

        let missing = self.with_layers(tab.origin, |layers| vars::unresolved(&tab.url_text, layers));
        let mut top = column![url_bar].spacing(8).padding([12, 12]);
        if !missing.is_empty() {
            top = top.push(
                text(format!("Unresolved variables: {}", missing.join(", ")))
                    .size(12)
                    .color(style::warning()),
            );
        }

        let mut sub_tabs = row![].spacing(4);
        for t in ReqTab::ALL {
            sub_tabs = sub_tabs.push(
                button(text(t.label()).size(12))
                    .on_press(Message::ReqTab(t))
                    .style(style::pick(tab.req_tab == t))
                    .padding([4, 8]),
            );
        }
        top = top.push(sub_tabs);

        let panel: Element<'_, Message> = match tab.req_tab {
            ReqTab::Params => kv_grid(GridKind::Params, &tab.req.params),
            ReqTab::Auth => auth_panel(tab),
            ReqTab::Headers => kv_grid(GridKind::Headers, &tab.req.headers),
            ReqTab::Body => body_panel(tab),
        };
        top = top.push(container(panel).width(Fill).height(Fill));

        column![
            container(top).width(Fill).height(Length::FillPortion(1)),
            container(response_panel(tab))
                .width(Fill)
                .height(Length::FillPortion(1))
                .padding([0, 12]),
        ]
        .height(Fill)
        .into()
    }

    fn vars_panel(&self, target: VarTarget) -> Element<'_, Message> {
        let rows: &[KeyValue] = self.vars_ref(target).map(|v| v.as_slice()).unwrap_or(&[]);
        column![
            text(self.vars_title(target)).size(16),
            text("Enabled variables replace {{name}} placeholders in URLs, params, headers, bodies and auth. Precedence: environment, then collection, then globals.")
                .size(12)
                .color(style::muted()),
            kv_grid(GridKind::Vars, rows),
        ]
        .spacing(10)
        .padding(12)
        .width(Fill)
        .height(Fill)
        .into()
    }

    // -----------------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------------

    fn dialog_overlay<'a>(&'a self, dialog: &'a Dialog) -> Element<'a, Message> {
        let card: Element<'a, Message> = match dialog {
            Dialog::Import { text: editor, error } => import_card(editor, error.as_deref()),
            Dialog::Export {
                collection,
                environment,
            } => self.export_card(collection.as_ref(), environment.as_ref()),
            Dialog::Save { choice } => self.save_card(choice.as_ref()),
            Dialog::Code { lang, content, .. } => code_card(*lang, content),
        };
        opaque(
            container(card)
                .center_x(Fill)
                .center_y(Fill)
                .width(Fill)
                .height(Fill)
                .style(style::scrim),
        )
    }

    fn export_card(&self, collection: Option<&Choice>, environment: Option<&Choice>) -> Element<'_, Message> {
        let body = column![
            text("Export").size(18),
            text("Collections are exported as Postman Collection v2.1 JSON, environments as Postman environment JSON.")
                .size(12)
                .color(style::muted()),
            row![
                pick_list(self.collection_choices(), collection.cloned(), Message::ExportPickCollection)
                    .width(Fill),
                button(text("Export collection").size(13))
                    .on_press_maybe(collection.map(|_| Message::ExportCollection))
                    .style(button::primary)
                    .padding(8),
            ]
            .spacing(8)
            .align_y(CENTER_Y),
            row![
                pick_list(self.environment_choices(), environment.cloned(), Message::ExportPickEnvironment)
                    .width(Fill),
                button(text("Export environment").size(13))
                    .on_press_maybe(environment.map(|_| Message::ExportEnvironment))
                    .style(button::primary)
                    .padding(8),
            ]
            .spacing(8)
            .align_y(CENTER_Y),
            row![
                space().width(Fill),
                button(text("Close").size(13)).on_press(Message::CloseDialog).style(button::secondary).padding(8),
            ],
        ]
        .spacing(12);
        card(body)
    }

    fn save_card(&self, choice: Option<&Choice>) -> Element<'_, Message> {
        let options = self.collection_choices();
        let hint = if options.is_empty() {
            "No collection exists yet: a collection named \"My Collection\" will be created."
        } else {
            "Choose the collection to save this request into."
        };
        let body = column![
            text("Save request").size(18),
            text(hint).size(12).color(style::muted()),
            pick_list(options, choice.cloned(), Message::SavePick).width(Fill),
            row![
                space().width(Fill),
                button(text("Cancel").size(13))
                    .on_press(Message::CloseDialog)
                    .style(button::secondary)
                    .padding(8),
                button(text("Save").size(13))
                    .on_press(Message::SaveConfirm)
                    .style(button::primary)
                    .padding(8),
            ]
            .spacing(8),
        ]
        .spacing(12);
        card(body)
    }
}

// ---------------------------------------------------------------------------
// Free view helpers.
// ---------------------------------------------------------------------------

fn section_button(label: &'static str, section: Section, current: Section) -> Element<'static, Message> {
    button(text(label).size(12))
        .on_press(Message::Section(section))
        .style(style::pick(section == current))
        .padding([4, 6])
        .into()
}

fn tool_button(label: &'static str, press: Option<Message>) -> Element<'static, Message> {
    button(text(label).size(11))
        .on_press_maybe(press)
        .style(button::secondary)
        .padding([3, 6])
        .into()
}

fn send_controls(tab: &Tab) -> Element<'_, Message> {
    if tab.sending {
        row![
            text("Sending…").size(13).color(style::muted()),
            button(text("Cancel").size(13))
                .on_press(Message::Cancel)
                .style(button::danger)
                .padding(8),
        ]
        .spacing(8)
        .align_y(CENTER_Y)
        .into()
    } else {
        button(text("Send").size(13))
            .on_press(Message::Send)
            .style(button::primary)
            .padding(8)
            .into()
    }
}

/// Key/value grid with a trailing empty row for adding entries.
fn kv_grid(kind: GridKind, rows: &[KeyValue]) -> Element<'_, Message> {
    let mut list: Column<'_, Message> = column![row![
        space().width(Length::Fixed(18.0)),
        text("Key")
            .size(11)
            .color(style::muted())
            .width(Length::FillPortion(1)),
        text("Value")
            .size(11)
            .color(style::muted())
            .width(Length::FillPortion(2)),
        space().width(Length::Fixed(34.0)),
    ]
    .spacing(6)]
    .spacing(4);
    for (i, kv) in rows.iter().enumerate() {
        list = list.push(
            row![
                checkbox(kv.enabled).on_toggle(move |on| Message::Grid(kind, GridEdit::Enabled(i, on))),
                text_input("key", &kv.key)
                    .on_input(move |s| Message::Grid(kind, GridEdit::Key(i, s)))
                    .padding(6)
                    .width(Length::FillPortion(1)),
                text_input("value", &kv.value)
                    .on_input(move |s| Message::Grid(kind, GridEdit::Value(i, s)))
                    .padding(6)
                    .width(Length::FillPortion(2)),
                button(text("x").size(11))
                    .on_press(Message::Grid(kind, GridEdit::Delete(i)))
                    .style(button::danger)
                    .padding([4, 8]),
            ]
            .spacing(6)
            .align_y(CENTER_Y),
        );
    }
    let n = rows.len();
    list = list.push(
        row![
            space().width(Length::Fixed(18.0)),
            text_input("key", "")
                .on_input(move |s| Message::Grid(kind, GridEdit::Key(n, s)))
                .padding(6)
                .width(Length::FillPortion(1)),
            text_input("value", "")
                .on_input(move |s| Message::Grid(kind, GridEdit::Value(n, s)))
                .padding(6)
                .width(Length::FillPortion(2)),
            space().width(Length::Fixed(34.0)),
        ]
        .spacing(6)
        .align_y(CENTER_Y),
    );
    scrollable(list.padding([0, 2])).height(Fill).into()
}

fn auth_field<'a>(label: &'a str, value: &'a str, field: AuthField, secret: bool) -> Element<'a, Message> {
    row![
        text(label).size(13).width(Length::Fixed(120.0)),
        text_input("", value)
            .on_input(move |s| Message::AuthField(field, s))
            .secure(secret)
            .padding(6)
            .width(Fill),
    ]
    .spacing(8)
    .align_y(CENTER_Y)
    .into()
}

fn auth_panel(tab: &Tab) -> Element<'_, Message> {
    let current = AuthKind::of(&tab.req.auth);
    let mut kinds = row![].spacing(4);
    for kind in AuthKind::ALL {
        kinds = kinds.push(
            button(text(kind.label()).size(12))
                .on_press(Message::AuthKind(kind))
                .style(style::pick(kind == current))
                .padding([4, 8]),
        );
    }
    let fields: Element<'_, Message> = match &tab.req.auth {
        Auth::None => text("This request does not use authorization.")
            .size(13)
            .color(style::muted())
            .into(),
        Auth::Bearer { token } => auth_field("Token", token, AuthField::Token, true),
        Auth::Basic { username, password } => column![
            auth_field("Username", username, AuthField::Username, false),
            auth_field("Password", password, AuthField::Password, true),
        ]
        .spacing(8)
        .into(),
        Auth::ApiKey {
            key,
            value,
            in_header,
        } => {
            let placement = row![
                text("Add to").size(13).width(Length::Fixed(120.0)),
                button(text("Header").size(12))
                    .on_press(Message::AuthInHeader(true))
                    .style(style::pick(*in_header))
                    .padding([4, 8]),
                button(text("Query").size(12))
                    .on_press(Message::AuthInHeader(false))
                    .style(style::pick(!*in_header))
                    .padding([4, 8]),
            ]
            .spacing(6)
            .align_y(CENTER_Y);
            column![
                auth_field("Key", key, AuthField::ApiKeyName, false),
                auth_field("Value", value, AuthField::ApiKeyValue, true),
                placement,
            ]
            .spacing(8)
            .into()
        }
    };
    column![kinds, fields].spacing(12).padding(12).width(Fill).into()
}

fn body_panel(tab: &Tab) -> Element<'_, Message> {
    let current = BodyKind::of(&tab.req.body);
    let mut kinds = row![].spacing(4);
    for kind in BodyKind::ALL {
        kinds = kinds.push(
            button(text(kind.label()).size(12))
                .on_press(Message::BodyKind(kind))
                .style(style::pick(kind == current))
                .padding([4, 8]),
        );
    }
    let content: Element<'_, Message> = match &tab.req.body {
        Body::None => text("This request has no body.")
            .size(13)
            .color(style::muted())
            .into(),
        Body::Raw { language, .. } => column![
            pick_list(RawLanguage::ALL, Some(*language), Message::RawLanguage).width(Length::Fixed(160.0)),
            text_editor(&tab.body)
                .placeholder("Request body")
                .on_action(Message::BodyEdit)
                .font(Font::MONOSPACE)
                .height(Fill)
                .padding(8),
        ]
        .spacing(8)
        .height(Fill)
        .into(),
        Body::UrlEncoded(rows) => kv_grid(GridKind::UrlEncoded, rows),
        Body::FormData(rows) => kv_grid(GridKind::FormData, rows),
    };
    column![kinds, content]
        .spacing(12)
        .padding(12)
        .width(Fill)
        .height(Fill)
        .into()
}

fn response_panel(tab: &Tab) -> Element<'_, Message> {
    let body: Element<'_, Message> = if tab.sending {
        container(text("Sending request…").size(14).color(style::muted()))
            .padding(16)
            .into()
    } else if let Some(error) = &tab.error {
        column![
            text("Request failed").size(16).color(style::danger()),
            text(error.as_str()).size(13),
            text("Check the URL, the network connection and any unresolved variables.")
                .size(12)
                .color(style::muted()),
        ]
        .spacing(6)
        .padding(12)
        .into()
    } else if let Some(resp) = &tab.response {
        response_view(tab, resp)
    } else {
        text("Send a request to see the response here.")
            .size(13)
            .color(style::muted())
            .into()
    };
    container(body)
        .width(Fill)
        .height(Fill)
        .padding(10)
        .style(style::panel)
        .into()
}

fn response_view<'a>(tab: &'a Tab, resp: &'a Response) -> Element<'a, Message> {
    let status_color = style::status_color(resp.status);
    let pill = container(
        text(format!("{} {}", resp.status, resp.status_text))
            .size(13)
            .color(Color::WHITE),
    )
    .padding([3, 10])
    .style(style::pill(status_color));
    let meta = row![
        pill,
        text(format!("{} ms", resp.elapsed_ms))
            .size(12)
            .color(style::muted()),
        text(human_size(resp.size_bytes())).size(12).color(style::muted()),
        space().width(Fill),
        button(text("Copy body").size(11))
            .on_press(Message::CopyBody)
            .style(button::secondary)
            .padding([3, 8]),
    ]
    .spacing(12)
    .align_y(CENTER_Y);

    let mut tabs = row![].spacing(4);
    for (tab_kind, label) in [(RespTab::Body, "Body"), (RespTab::Headers, "Headers")] {
        tabs = tabs.push(
            button(text(label).size(12))
                .on_press(Message::RespTab(tab_kind))
                .style(style::pick(tab.resp_tab == tab_kind))
                .padding([4, 8]),
        );
    }

    let content: Element<'a, Message> = match tab.resp_tab {
        RespTab::Body => {
            let mode = row![
                button(text("Pretty").size(11))
                    .on_press(Message::RespPretty(true))
                    .style(style::pick(tab.pretty))
                    .padding([3, 8]),
                button(text("Raw").size(11))
                    .on_press(Message::RespPretty(false))
                    .style(style::pick(!tab.pretty))
                    .padding([3, 8]),
            ]
            .spacing(4);
            column![
                mode,
                text_editor(&tab.resp_content)
                    .on_action(Message::RespEdit)
                    .font(Font::MONOSPACE)
                    .height(Fill)
                    .padding(8),
            ]
            .spacing(6)
            .height(Fill)
            .into()
        }
        RespTab::Headers => {
            let mut table = column![].spacing(3);
            for (name, value) in &resp.headers {
                table = table.push(
                    row![
                        text(name.as_str())
                            .size(12)
                            .color(style::accent())
                            .width(Length::FillPortion(1)),
                        text(value.as_str()).size(12).width(Length::FillPortion(2)),
                    ]
                    .spacing(8),
                );
            }
            scrollable(table).height(Fill).into()
        }
    };

    column![meta, tabs, content]
        .spacing(8)
        .padding(4)
        .height(Fill)
        .into()
}

fn card<'a>(content: Column<'a, Message>) -> Element<'a, Message> {
    container(content)
        .padding(18)
        .width(Length::Fixed(680.0))
        .style(style::card)
        .into()
}

fn import_card<'a>(editor: &'a text_editor::Content, error: Option<&'a str>) -> Element<'a, Message> {
    let mut body = column![
        text("Import").size(18),
        text("Paste a cURL command, a Postman Collection v2.1 JSON document or a Postman environment JSON. Or choose a file.")
            .size(12)
            .color(style::muted()),
        text_editor(editor)
            .placeholder("curl https://… or a JSON document")
            .on_action(Message::ImportEdit)
            .font(Font::MONOSPACE)
            .height(Length::Fixed(280.0))
            .padding(8),
    ]
    .spacing(10);
    if let Some(error) = error {
        body = body.push(text(error).size(12).color(style::danger()));
    }
    body = body.push(
        row![
            button(text("Choose file…").size(13))
                .on_press(Message::ImportPickFile)
                .style(button::secondary)
                .padding(8),
            space().width(Fill),
            button(text("Close").size(13))
                .on_press(Message::CloseDialog)
                .style(button::secondary)
                .padding(8),
            button(text("Import").size(13))
                .on_press(Message::ImportSubmit)
                .style(button::primary)
                .padding(8),
        ]
        .spacing(8)
        .align_y(CENTER_Y),
    );
    card(body)
}

fn code_card<'a>(lang: Language, content: &'a text_editor::Content) -> Element<'a, Message> {
    let body = column![
        row![
            text("Code snippet").size(18),
            space().width(Fill),
            pick_list(Language::ALL, Some(lang), Message::CodeLang).width(Length::Fixed(240.0)),
        ]
        .align_y(CENTER_Y),
        text("Generated from the request with variables resolved.")
            .size(12)
            .color(style::muted()),
        text_editor(content)
            .on_action(Message::CodeEdit)
            .font(Font::MONOSPACE)
            .height(Length::Fixed(360.0))
            .padding(8),
        row![
            button(text("Copy").size(13))
                .on_press(Message::CopyCode)
                .style(button::primary)
                .padding(8),
            space().width(Fill),
            button(text("Close").size(13))
                .on_press(Message::CloseDialog)
                .style(button::secondary)
                .padding(8),
        ]
        .spacing(8),
    ]
    .spacing(12);
    card(body)
}
