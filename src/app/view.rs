//! Widget tree. Layout: top bar, sidebar | (tab bar, request editor, response), status bar,
//! with dialogs as a modal overlay. Colours, sizes and spacing come from `style` tokens only.

use iced::widget::{
    button, checkbox, column, container, opaque, pick_list, row, rule, scrollable, space, stack, text,
    text_editor, text_input, Column, Container, Row,
};
use iced::{alignment, Color, Element, Fill, Font, Length};
use uuid::Uuid;

use rapidpost::codegen::Language;
use rapidpost::model::{Auth, Body, Collection, Item, KeyValue, Method, RawLanguage, Response};
use rapidpost::{update, vars};

use super::state::*;
use super::style::{self, SP_1, SP_2, SP_3, SP_4, SP_6};

const CENTER_Y: alignment::Vertical = alignment::Vertical::Center;

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let body = column![
            self.top_bar(),
            rule::horizontal(1).style(style::divider),
            self.update_banner(),
            row![
                self.sidebar(),
                rule::vertical(1).style(style::divider),
                self.main_area()
            ]
            .height(Fill),
            rule::horizontal(1).style(style::divider),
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
                text("RapidPost")
                    .size(style::TEXT_BRAND)
                    .font(style::bold())
                    .color(style::ACCENT),
                space().width(Fill),
                text("ENV")
                    .size(style::TEXT_XS)
                    .font(style::semibold())
                    .color(style::TEXT_MUTED),
                pick_list(choices, selected, Message::EnvChosen)
                    .text_size(style::TEXT_BODY)
                    .padding([6.0, 10.0])
                    .width(Length::Fixed(220.0))
                    .style(style::pick_field)
                    .menu_style(style::menu_popup),
                secondary_button("Import", Message::OpenImport),
                secondary_button("Export", Message::OpenExport),
            ]
            .spacing(SP_2)
            .align_y(CENTER_Y),
        )
        .padding([SP_2, SP_4])
        .width(Fill)
        .style(style::chrome)
        .into()
    }

    /// Self-update notice; empty while there is nothing to show.
    fn update_banner(&self) -> Element<'_, Message> {
        let (color, message, actions): (_, String, Vec<Element<'_, Message>>) = match &self.update {
            UpdateState::Idle => return space().height(0).into(),
            UpdateState::Available(r) => (
                style::ACCENT,
                format!(
                    "RapidPost {} is available (you have {}).",
                    r.version,
                    update::current_version()
                ),
                vec![
                    banner_button("Release notes", Message::UpdateOpenPage, false),
                    banner_button("Later", Message::UpdateDismiss, false),
                    banner_button("Install update", Message::UpdateInstall, true),
                ],
            ),
            UpdateState::Installing(r) => (
                style::INFO,
                format!("Downloading and verifying RapidPost {}…", r.version),
                Vec::new(),
            ),
            UpdateState::Installed(i) => (
                style::SUCCESS,
                format!("RapidPost {} is installed. Restart to use it.", i.version),
                vec![
                    banner_button("Later", Message::UpdateDismiss, false),
                    banner_button("Restart now", Message::UpdateRelaunch, true),
                ],
            ),
            UpdateState::Failed(r, error) => (
                style::DANGER,
                format!("Update to {} failed: {error}", r.version),
                vec![
                    banner_button("Dismiss", Message::UpdateDismiss, false),
                    banner_button("Open release page", Message::UpdateOpenPage, false),
                    banner_button("Retry", Message::UpdateInstall, true),
                ],
            ),
        };
        let mut content = row![text(message).size(style::TEXT_BODY).width(Fill)]
            .spacing(SP_2)
            .align_y(CENTER_Y);
        for action in actions {
            content = content.push(action);
        }
        column![
            container(content)
                .padding([SP_2, SP_4])
                .width(Fill)
                .style(style::banner(color)),
            rule::horizontal(1).style(style::divider),
        ]
        .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let message = self.status.clone().unwrap_or_else(|| "Ready".to_string());
        container(text(message).size(style::TEXT_SM).color(style::TEXT_MUTED))
            .padding([0.0, SP_3])
            .height(Length::Fixed(style::STATUS_BAR_HEIGHT))
            .width(Fill)
            .align_y(CENTER_Y)
            .style(style::chrome)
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
        let switcher = segmented(
            vec![
                (
                    "Collections",
                    Message::Section(Section::Collections),
                    self.section == Section::Collections,
                ),
                (
                    "History",
                    Message::Section(Section::History),
                    self.section == Section::History,
                ),
                (
                    "Environments",
                    Message::Section(Section::Environments),
                    self.section == Section::Environments,
                ),
            ],
            Fill,
        );
        let content = match self.section {
            Section::Collections => self.collections_panel(),
            Section::History => self.history_panel(),
            Section::Environments => self.environments_panel(),
        };
        container(
            column![switcher, content]
                .spacing(SP_3)
                .padding(SP_3)
                .height(Fill),
        )
        .width(Length::Fixed(style::SIDEBAR_WIDTH))
        .height(Fill)
        .style(style::chrome)
        .into()
    }

    fn collections_panel(&self) -> Element<'_, Message> {
        let toolbar = column![
            row![
                tool_button("New", Some(Message::NewCollection)),
                tool_button("Folder", Some(Message::NewFolder)),
                tool_button("Add request", Some(Message::AddCurrentRequest)),
            ]
            .spacing(SP_1),
            row![
                tool_button("Rename", self.selected.map(Message::RenameStart)),
                tool_button("Delete", self.selected.map(Message::DeleteNode)),
            ]
            .spacing(SP_1),
        ]
        .spacing(SP_1);
        let mut rows: Vec<Element<'_, Message>> = Vec::new();
        for collection in &self.ws.collections {
            self.collection_rows(collection, &mut rows);
        }
        let list: Element<'_, Message> = if rows.is_empty() {
            empty_state(
                "No collections yet",
                "Create a collection to group your requests.",
                "New collection",
                Message::NewCollection,
            )
        } else {
            scrollable(column(rows)).height(Fill).into()
        };
        column![section_label("Collections"), toolbar, list]
            .spacing(SP_2)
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
            .push(
                button(text("vars").size(style::TEXT_XS))
                    .on_press(Message::OpenVars(VarTarget::Collection(collection.id)))
                    .style(style::btn_ghost)
                    .padding([2.0, 6.0]),
            );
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

    /// One line of the tree: selection bar, indent, optional chevron, optional method badge,
    /// then the label (or the rename field when this node is being renamed).
    fn tree_row<'a>(
        &'a self,
        depth: u16,
        chevron: Option<bool>,
        id: Uuid,
        name: &'a str,
        press: Message,
        method: Option<Method>,
    ) -> Row<'a, Message> {
        let selected = self.selected == Some(id);
        let mut line = row![
            selection_bar(selected),
            space().width(Length::Fixed(f32::from(depth) * 14.0)),
        ]
        .spacing(SP_1)
        .height(Length::Fixed(style::ROW_HEIGHT))
        .align_y(CENTER_Y);
        line = match chevron {
            Some(open) => line.push(
                button(
                    text(if open { "\u{25BE}" } else { "\u{25B8}" })
                        .size(style::TEXT_XS)
                        .color(style::TEXT_SECONDARY),
                )
                .on_press(Message::TreeToggle(id))
                .style(style::btn_ghost)
                .padding(0)
                .width(Length::Fixed(14.0)),
            ),
            None => line.push(space().width(Length::Fixed(14.0))),
        };
        if let Some(method) = method {
            line = line.push(method_badge(method));
        }
        let label: Element<'a, Message> = if self.is_renaming(id) {
            self.rename_input()
        } else {
            let font = if depth == 0 {
                style::semibold()
            } else {
                Font::DEFAULT
            };
            button(centered(text(name).size(style::TEXT_BODY).font(font)))
                .on_press(press)
                .width(Fill)
                .height(Fill)
                .style(style::tree_row(selected))
                .padding([0.0, 6.0])
                .into()
        };
        line.push(label)
    }

    fn rename_input(&self) -> Element<'_, Message> {
        let draft = self.rename.as_ref().map_or("", |(_, value)| value.as_str());
        text_input("Name", draft)
            .on_input(Message::RenameInput)
            .on_submit(Message::RenameCommit)
            .padding([4.0, 6.0])
            .size(style::TEXT_BODY)
            .style(style::input)
            .width(Fill)
            .into()
    }

    fn history_panel(&self) -> Element<'_, Message> {
        let header = row![
            section_label(&format!("{} entries", self.ws.history.len())),
            space().width(Fill),
            tool_button("Clear", Some(Message::HistoryClear)),
        ]
        .align_y(CENTER_Y);
        if self.ws.history.is_empty() {
            return column![
                header,
                empty_text("No requests sent yet. Responses are recorded here."),
            ]
            .spacing(SP_2)
            .height(Fill)
            .into();
        }
        let mut list = column![].spacing(1);
        for (i, entry) in self.ws.history.iter().enumerate() {
            let (status_text, status_color) = match entry.status {
                Some(code) => (code.to_string(), style::status_color(code)),
                None => ("ERR".to_string(), style::DANGER),
            };
            let line = row![
                method_badge(entry.request.method),
                column![
                    text(truncate(&entry.request.url, 40))
                        .size(style::TEXT_SM)
                        .font(style::mono())
                        .color(style::TEXT_PRIMARY),
                    text(relative_time(entry.timestamp))
                        .size(style::TEXT_XS)
                        .color(style::TEXT_MUTED),
                ]
                .spacing(2)
                .width(Fill),
                text(status_text)
                    .size(style::TEXT_XS)
                    .font(style::mono_bold())
                    .color(status_color),
            ]
            .spacing(SP_2)
            .align_y(CENTER_Y);
            list = list.push(
                button(line)
                    .on_press(Message::HistoryOpen(i))
                    .style(style::tree_row(false))
                    .width(Fill)
                    .padding([SP_1 + 2.0, SP_2]),
            );
        }
        column![header, scrollable(list).height(Fill)]
            .spacing(SP_2)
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
            .spacing(SP_1),
            row![tool_button(
                "Globals",
                Some(Message::OpenVars(VarTarget::Globals))
            )]
            .spacing(SP_1),
        ]
        .spacing(SP_1);
        let mut list = column![].spacing(1);
        for env in &self.ws.environments {
            let selected = self.env_selected == Some(env.id);
            let active = self.ws.active_environment == Some(env.id);
            let label: Element<'_, Message> = if self.is_renaming(env.id) {
                self.rename_input()
            } else {
                let dot = container(space())
                    .width(Length::Fixed(6.0))
                    .height(Length::Fixed(6.0))
                    .style(style::fill(if active {
                        style::ACCENT
                    } else {
                        Color::TRANSPARENT
                    }));
                button(centered(
                    row![dot, text(env.name.as_str()).size(style::TEXT_BODY)]
                        .spacing(SP_2)
                        .align_y(CENTER_Y),
                ))
                .on_press(Message::EnvSelect(env.id))
                .width(Fill)
                .height(Length::Fixed(style::ROW_HEIGHT))
                .style(style::tree_row(selected))
                .padding([0.0, 6.0])
                .into()
            };
            list = list.push(
                row![selection_bar(selected), label]
                    .spacing(SP_1)
                    .height(Length::Fixed(style::ROW_HEIGHT))
                    .align_y(CENTER_Y),
            );
        }
        let list_element: Element<'_, Message> = if self.ws.environments.is_empty() {
            empty_state(
                "No environments yet",
                "Environments hold variables such as base URLs and tokens.",
                "New environment",
                Message::EnvNew,
            )
        } else {
            scrollable(list).height(Fill).into()
        };
        column![section_label("Environments"), toolbar, list_element]
            .spacing(SP_2)
            .height(Fill)
            .into()
    }

    // -----------------------------------------------------------------------
    // Tabs and request editor
    // -----------------------------------------------------------------------

    fn tab_bar(&self) -> Element<'_, Message> {
        let active = self.active_index();
        let mut bar = row![].spacing(SP_1).align_y(alignment::Vertical::Bottom);
        for (i, tab) in self.tabs.iter().enumerate() {
            let is_active = i == active;
            let mut label = row![
                text(tab.req.method.as_str())
                    .size(style::TEXT_XS)
                    .font(style::mono_bold())
                    .color(style::method_color(tab.req.method)),
                text(tab.req.name.as_str())
                    .size(style::TEXT_SM)
                    .font(if is_active {
                        style::semibold()
                    } else {
                        Font::DEFAULT
                    })
                    .color(if is_active {
                        style::TEXT_PRIMARY
                    } else {
                        style::TEXT_SECONDARY
                    }),
            ]
            .spacing(SP_1)
            .align_y(CENTER_Y);
            if self.is_dirty(tab) {
                label = label.push(text("\u{2022}").size(style::TEXT_BODY).color(style::ACCENT));
            }
            let select = button(label)
                .on_press(Message::SelectTab(i))
                .style(style::request_tab(is_active))
                .padding([6.0, 8.0]);
            let close = button(text("\u{00D7}").size(style::TEXT_BODY))
                .on_press(Message::CloseTab(i))
                .style(style::tab_close)
                .padding([2.0, 6.0]);
            let indicator = container(space())
                .width(Fill)
                .height(Length::Fixed(2.0))
                .style(style::fill(if is_active {
                    style::ACCENT
                } else {
                    Color::TRANSPARENT
                }));
            let tab_el = column![
                container(row![select, close].align_y(CENTER_Y))
                    .padding([0.0, SP_1])
                    .style(style::tab_surface(is_active)),
                indicator,
            ]
            .width(Length::Shrink);
            bar = bar.push(tab_el);
        }
        let new_tab = button(text("+").size(style::TEXT_BODY))
            .on_press(Message::NewTab)
            .style(style::btn_ghost)
            .padding([4.0, 8.0]);
        container(
            row![
                scrollable(bar)
                    .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default()))
                    .width(Fill),
                new_tab,
            ]
            .spacing(SP_1)
            .align_y(CENTER_Y),
        )
        .padding([SP_1, SP_2])
        .width(Fill)
        .style(style::tab_strip)
        .into()
    }

    fn request_view(&self) -> Element<'_, Message> {
        let tab = self.tab();
        let method_color = style::method_color(tab.req.method);
        let method = pick_list(Method::ALL, Some(tab.req.method), Message::MethodChosen)
            .text_size(style::TEXT_INPUT)
            .padding([6.0, 10.0])
            .width(Length::Fixed(108.0))
            .style(style::method_pick(method_color))
            .menu_style(style::menu_popup);
        let url = text_input("https://host/path  ({{variables}} allowed)", &tab.url_text)
            .on_input(Message::UrlChanged)
            .on_submit(Message::Send)
            .font(style::mono())
            .size(style::TEXT_INPUT)
            .padding([6.0, 10.0])
            .style(style::cell)
            .width(Fill);
        let group = container(
            row![method, rule::vertical(1).style(style::divider), url,]
                .align_y(CENTER_Y)
                .height(Fill),
        )
        .height(Length::Fixed(style::CONTROL_HEIGHT))
        .width(Fill)
        .style(style::group);

        let bar = row![
            group,
            send_controls(tab),
            control_button("Save", Message::Save, false),
            control_button("Code", Message::OpenCode, false),
        ]
        .spacing(SP_2)
        .align_y(CENTER_Y);

        let missing = self.with_layers(tab.origin, |layers| vars::unresolved(&tab.url_text, layers));
        let mut top = column![bar].spacing(SP_3);
        if !missing.is_empty() {
            top = top.push(
                container(
                    text(format!("Unresolved variables: {}", missing.join(", ")))
                        .size(style::TEXT_SM)
                        .color(style::WARNING),
                )
                .padding([SP_1, SP_2])
                .style(style::fill(style::alpha(style::WARNING, 0.12))),
            );
        }

        let enabled = |rows: &[KeyValue]| rows.iter().filter(|kv| kv.enabled).count();
        let mut sub_tabs = row![].spacing(SP_4);
        for t in ReqTab::ALL {
            let count = match t {
                ReqTab::Params => Some(enabled(&tab.req.params)),
                ReqTab::Headers => Some(enabled(&tab.req.headers)),
                ReqTab::Auth | ReqTab::Body => None,
            };
            sub_tabs = sub_tabs.push(underline_tab(
                t.label(),
                count,
                tab.req_tab == t,
                Message::ReqTab(t),
            ));
        }
        top = top.push(column![sub_tabs, rule::horizontal(1).style(style::divider)]);

        let panel: Element<'_, Message> = match tab.req_tab {
            ReqTab::Params => kv_grid(GridKind::Params, &tab.req.params),
            ReqTab::Auth => auth_panel(tab),
            ReqTab::Headers => kv_grid(GridKind::Headers, &tab.req.headers),
            ReqTab::Body => body_panel(tab),
        };
        top = top.push(container(panel).width(Fill).height(Fill));

        column![
            container(top)
                .padding([SP_3, SP_4])
                .width(Fill)
                .height(Length::FillPortion(1)),
            rule::horizontal(1).style(style::divider),
            container(response_panel(tab))
                .width(Fill)
                .height(Length::FillPortion(1))
                .padding([SP_3, SP_4]),
        ]
        .height(Fill)
        .into()
    }

    fn vars_panel(&self, target: VarTarget) -> Element<'_, Message> {
        let rows: &[KeyValue] = self.vars_ref(target).map(|v| v.as_slice()).unwrap_or(&[]);
        column![
            text(self.vars_title(target))
                .size(style::TEXT_TITLE)
                .font(style::semibold()),
            text("Enabled variables replace {{name}} placeholders in URLs, params, headers, bodies and auth. Precedence: environment, then collection, then globals.")
                .size(style::TEXT_SM)
                .color(style::TEXT_MUTED),
            kv_grid(GridKind::Vars, rows),
        ]
        .spacing(SP_3)
        .padding(SP_4)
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
            dialog_title("Export"),
            text("Collections are exported as Postman Collection v2.1 JSON, environments as Postman environment JSON.")
                .size(style::TEXT_SM)
                .color(style::TEXT_MUTED),
            row![
                pick_list(self.collection_choices(), collection.cloned(), Message::ExportPickCollection)
                    .width(Fill)
                    .style(style::pick_field)
                    .menu_style(style::menu_popup),
                button(text("Export collection").size(style::TEXT_BODY))
                    .on_press_maybe(collection.map(|_| Message::ExportCollection))
                    .style(style::btn_secondary)
                    .padding([0.0, SP_3])
                    .height(Length::Fixed(style::CONTROL_HEIGHT)),
            ]
            .spacing(SP_2)
            .align_y(CENTER_Y),
            row![
                pick_list(self.environment_choices(), environment.cloned(), Message::ExportPickEnvironment)
                    .width(Fill)
                    .style(style::pick_field)
                    .menu_style(style::menu_popup),
                button(text("Export environment").size(style::TEXT_BODY))
                    .on_press_maybe(environment.map(|_| Message::ExportEnvironment))
                    .style(style::btn_secondary)
                    .padding([0.0, SP_3])
                    .height(Length::Fixed(style::CONTROL_HEIGHT)),
            ]
            .spacing(SP_2)
            .align_y(CENTER_Y),
            dialog_footer(vec![secondary_dialog_button("Close", Message::CloseDialog)], None),
        ]
        .spacing(SP_4);
        card_frame(body)
    }

    fn save_card(&self, choice: Option<&Choice>) -> Element<'_, Message> {
        let options = self.collection_choices();
        let hint = if options.is_empty() {
            "No collection exists yet: a collection named \"My Collection\" will be created."
        } else {
            "Choose the collection to save this request into."
        };
        let body = column![
            dialog_title("Save request"),
            text(hint).size(style::TEXT_SM).color(style::TEXT_MUTED),
            pick_list(options, choice.cloned(), Message::SavePick)
                .width(Fill)
                .style(style::pick_field)
                .menu_style(style::menu_popup),
            dialog_footer(
                vec![secondary_dialog_button("Cancel", Message::CloseDialog)],
                Some(primary_dialog_button("Save", Message::SaveConfirm)),
            ),
        ]
        .spacing(SP_4);
        card_frame(body)
    }
}

// ---------------------------------------------------------------------------
// Free view helpers.
// ---------------------------------------------------------------------------

/// Two-pixel accent bar on the left of a selected row (transparent otherwise).
fn selection_bar<'a>(selected: bool) -> Element<'a, Message> {
    container(space())
        .width(Length::Fixed(style::INDICATOR_WIDTH))
        .height(Fill)
        .style(style::fill(if selected {
            style::ACCENT
        } else {
            Color::TRANSPARENT
        }))
        .into()
}

/// Method badge: monospace, method colour, fixed width.
fn method_badge<'a>(method: Method) -> Element<'a, Message> {
    text(method.as_str())
        .size(style::TEXT_XS)
        .font(style::mono_bold())
        .color(style::method_color(method))
        .width(Length::Fixed(48.0))
        .into()
}

/// Uppercase 11px muted label for a list or group.
fn section_label<'a>(label: &str) -> Element<'a, Message> {
    text(label.to_uppercase())
        .size(style::TEXT_XS)
        .font(style::semibold())
        .color(style::TEXT_MUTED)
        .into()
}

/// Centred helper text with one primary action.
fn empty_state<'a>(title: &'a str, hint: &'a str, action: &'a str, press: Message) -> Element<'a, Message> {
    container(
        column![
            text(title).size(style::TEXT_BODY).color(style::TEXT_SECONDARY),
            text(hint)
                .size(style::TEXT_SM)
                .color(style::TEXT_MUTED)
                .align_x(alignment::Horizontal::Center),
            button(text(action).size(style::TEXT_BODY))
                .on_press(press)
                .style(style::btn_primary)
                .padding([SP_1, SP_3]),
        ]
        .spacing(SP_2)
        .align_x(alignment::Horizontal::Center)
        .width(Length::Fixed(200.0)),
    )
    .center_x(Fill)
    .padding([SP_6, 0.0])
    .into()
}

fn empty_text<'a>(hint: &'a str) -> Element<'a, Message> {
    container(
        text(hint)
            .size(style::TEXT_SM)
            .color(style::TEXT_MUTED)
            .align_x(alignment::Horizontal::Center),
    )
    .center_x(Fill)
    .padding([SP_6, SP_4])
    .into()
}

/// Segmented control: a raised track with one selected segment.
fn segmented<'a>(options: Vec<(&'static str, Message, bool)>, width: Length) -> Element<'a, Message> {
    let mut track = row![].spacing(2);
    for (label, press, selected) in options {
        track = track.push(
            button(text(label).size(style::TEXT_SM))
                .on_press(press)
                .style(style::segment(selected))
                .width(Fill)
                .padding([4.0, SP_2]),
        );
    }
    container(track)
        .padding(2)
        .width(width)
        .style(style::segmented)
        .into()
}

/// Underline sub-tab with an optional muted count of enabled rows.
fn underline_tab<'a>(
    label: &'static str,
    count: Option<usize>,
    active: bool,
    press: Message,
) -> Element<'a, Message> {
    let mut content = row![text(label).size(style::TEXT_BODY)]
        .spacing(SP_1)
        .align_y(CENTER_Y);
    if let Some(n) = count.filter(|n| *n > 0) {
        content = content.push(text(n.to_string()).size(style::TEXT_SM).color(style::TEXT_MUTED));
    }
    let indicator = container(space())
        .width(Fill)
        .height(Length::Fixed(2.0))
        .style(style::fill(if active {
            style::ACCENT
        } else {
            Color::TRANSPARENT
        }));
    column![
        button(content)
            .on_press(press)
            .style(style::underline_tab(active))
            .padding([SP_2, SP_2]),
        indicator,
    ]
    .width(Length::Shrink)
    .into()
}

fn tool_button(label: &'static str, press: Option<Message>) -> Element<'static, Message> {
    button(text(label).size(style::TEXT_SM))
        .on_press_maybe(press)
        .style(style::btn_ghost)
        .padding([3.0, SP_2])
        .into()
}

fn secondary_button(label: &'static str, press: Message) -> Element<'static, Message> {
    button(text(label).size(style::TEXT_BODY))
        .on_press(press)
        .style(style::btn_secondary)
        .padding([6.0, SP_3])
        .into()
}

fn banner_button(label: &'static str, press: Message, primary: bool) -> Element<'static, Message> {
    button(text(label).size(style::TEXT_SM))
        .on_press(press)
        .style(if primary {
            style::btn_primary
        } else {
            style::btn_secondary
        })
        .padding([4.0, SP_3])
        .into()
}

/// Request-bar button, all at control height.
fn control_button(label: &'static str, press: Message, primary: bool) -> Element<'static, Message> {
    let style_fn: fn(&iced::Theme, button::Status) -> button::Style = if primary {
        style::btn_primary
    } else {
        style::btn_secondary
    };
    button(centered(text(label).size(style::TEXT_BODY)))
        .on_press(press)
        .style(style_fn)
        .height(Length::Fixed(style::CONTROL_HEIGHT))
        .padding([0.0, SP_3])
        .into()
}

fn send_controls(tab: &Tab) -> Element<'_, Message> {
    if tab.sending {
        row![
            text("Sending\u{2026}")
                .size(style::TEXT_BODY)
                .color(style::TEXT_MUTED),
            button(centered(text("Cancel").size(style::TEXT_BODY)))
                .on_press(Message::Cancel)
                .style(style::btn_danger)
                .height(Length::Fixed(style::CONTROL_HEIGHT))
                .padding([0.0, SP_3]),
        ]
        .spacing(SP_2)
        .align_y(CENTER_Y)
        .into()
    } else {
        button(centered(text("Send").size(style::TEXT_BODY).font(style::bold())))
            .on_press(Message::Send)
            .style(style::btn_primary)
            .height(Length::Fixed(style::CONTROL_HEIGHT))
            .padding([0.0, SP_4])
            .into()
    }
}

/// Key/value grid as a table: header row, 1px row dividers, borderless cells and a trailing
/// empty row for adding entries.
fn kv_grid(kind: GridKind, rows: &[KeyValue]) -> Element<'_, Message> {
    let header = row![
        space().width(Length::Fixed(18.0)),
        text("KEY")
            .size(style::TEXT_XS)
            .font(style::semibold())
            .color(style::TEXT_MUTED)
            .width(Length::FillPortion(1)),
        text("VALUE")
            .size(style::TEXT_XS)
            .font(style::semibold())
            .color(style::TEXT_MUTED)
            .width(Length::FillPortion(2)),
        space().width(Length::Fixed(30.0)),
    ]
    .spacing(SP_2)
    .align_y(CENTER_Y);
    let mut list: Column<'_, Message> = column![header, rule::horizontal(1).style(style::divider)];
    for (i, kv) in rows.iter().enumerate() {
        list = list.push(
            column![
                row![
                    checkbox(kv.enabled)
                        .on_toggle(move |on| Message::Grid(kind, GridEdit::Enabled(i, on)))
                        .size(14.0)
                        .style(style::checkbox_accent),
                    text_input("key", &kv.key)
                        .on_input(move |s| Message::Grid(kind, GridEdit::Key(i, s)))
                        .size(style::TEXT_BODY)
                        .padding([6.0, 8.0])
                        .style(style::cell)
                        .width(Length::FillPortion(1)),
                    text_input("value", &kv.value)
                        .on_input(move |s| Message::Grid(kind, GridEdit::Value(i, s)))
                        .font(style::mono())
                        .size(style::TEXT_BODY)
                        .padding([6.0, 8.0])
                        .style(style::cell)
                        .width(Length::FillPortion(2)),
                    button(text("\u{00D7}").size(style::TEXT_BODY))
                        .on_press(Message::Grid(kind, GridEdit::Delete(i)))
                        .style(style::btn_delete)
                        .padding([2.0, 8.0]),
                ]
                .spacing(SP_2)
                .align_y(CENTER_Y),
                rule::horizontal(1).style(style::divider),
            ]
            .spacing(0),
        );
    }
    let n = rows.len();
    list = list.push(
        row![
            space().width(Length::Fixed(18.0)),
            text_input("key", "")
                .on_input(move |s| Message::Grid(kind, GridEdit::Key(n, s)))
                .size(style::TEXT_BODY)
                .padding([6.0, 8.0])
                .style(style::cell)
                .width(Length::FillPortion(1)),
            text_input("value", "")
                .on_input(move |s| Message::Grid(kind, GridEdit::Value(n, s)))
                .font(style::mono())
                .size(style::TEXT_BODY)
                .padding([6.0, 8.0])
                .style(style::cell)
                .width(Length::FillPortion(2)),
            space().width(Length::Fixed(30.0)),
        ]
        .spacing(SP_2)
        .align_y(CENTER_Y),
    );
    scrollable(list.padding([SP_1, 0.0])).height(Fill).into()
}

fn auth_field<'a>(label: &'a str, value: &'a str, field: AuthField, secret: bool) -> Element<'a, Message> {
    row![
        text(label)
            .size(style::TEXT_BODY)
            .color(style::TEXT_SECONDARY)
            .width(Length::Fixed(120.0)),
        text_input("", value)
            .on_input(move |s| Message::AuthField(field, s))
            .secure(secret)
            .size(style::TEXT_BODY)
            .padding([6.0, 10.0])
            .style(style::input)
            .width(Fill),
    ]
    .spacing(SP_2)
    .align_y(CENTER_Y)
    .into()
}

fn auth_panel(tab: &Tab) -> Element<'_, Message> {
    let current = AuthKind::of(&tab.req.auth);
    let kinds = segmented(
        AuthKind::ALL
            .into_iter()
            .map(|kind| (kind.label(), Message::AuthKind(kind), kind == current))
            .collect(),
        Fill,
    );
    let fields: Element<'_, Message> = match &tab.req.auth {
        Auth::None => empty_text_left("This request does not use authorization."),
        Auth::Bearer { token } => auth_field("Token", token, AuthField::Token, true),
        Auth::Basic { username, password } => column![
            auth_field("Username", username, AuthField::Username, false),
            auth_field("Password", password, AuthField::Password, true),
        ]
        .spacing(SP_2)
        .into(),
        Auth::ApiKey {
            key,
            value,
            in_header,
        } => {
            let placement = row![
                text("Add to")
                    .size(style::TEXT_BODY)
                    .color(style::TEXT_SECONDARY)
                    .width(Length::Fixed(120.0)),
                segmented(
                    vec![
                        ("Header", Message::AuthInHeader(true), *in_header),
                        ("Query", Message::AuthInHeader(false), !*in_header),
                    ],
                    Length::Fixed(200.0),
                ),
            ]
            .spacing(SP_2)
            .align_y(CENTER_Y);
            column![
                auth_field("Key", key, AuthField::ApiKeyName, false),
                auth_field("Value", value, AuthField::ApiKeyValue, true),
                placement,
            ]
            .spacing(SP_2)
            .into()
        }
    };
    column![kinds, fields]
        .spacing(SP_3)
        .padding([SP_3, 0.0])
        .width(Fill)
        .into()
}

fn empty_text_left(hint: &str) -> Element<'_, Message> {
    text(hint).size(style::TEXT_BODY).color(style::TEXT_MUTED).into()
}

fn body_panel(tab: &Tab) -> Element<'_, Message> {
    let current = BodyKind::of(&tab.req.body);
    let kinds = segmented(
        BodyKind::ALL
            .into_iter()
            .map(|kind| (kind.label(), Message::BodyKind(kind), kind == current))
            .collect(),
        Fill,
    );
    let content: Element<'_, Message> = match &tab.req.body {
        Body::None => empty_text_left("This request has no body."),
        Body::Raw { language, .. } => column![
            pick_list(RawLanguage::ALL, Some(*language), Message::RawLanguage)
                .width(Length::Fixed(160.0))
                .text_size(style::TEXT_BODY)
                .style(style::pick_field)
                .menu_style(style::menu_popup),
            code_frame(
                text_editor(&tab.body)
                    .placeholder("Request body")
                    .on_action(Message::BodyEdit)
                    .font(style::mono())
                    .size(style::TEXT_INPUT)
                    .style(style::editor)
                    .height(Fill)
                    .padding(0),
            )
            .height(Fill),
        ]
        .spacing(SP_2)
        .height(Fill)
        .into(),
        Body::UrlEncoded(rows) => kv_grid(GridKind::UrlEncoded, rows),
        Body::FormData(rows) => kv_grid(GridKind::FormData, rows),
    };
    column![kinds, content]
        .spacing(SP_3)
        .padding([SP_3, 0.0])
        .width(Fill)
        .height(Fill)
        .into()
}

/// Bordered, inset frame with 12px padding for editors and the response body.
fn code_frame<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(content)
        .padding(SP_3)
        .width(Fill)
        .style(style::code_frame)
}

fn response_panel(tab: &Tab) -> Element<'_, Message> {
    let body: Element<'_, Message> = if tab.sending {
        container(
            text("Sending request\u{2026}")
                .size(style::TEXT_BODY)
                .color(style::TEXT_MUTED),
        )
        .center_x(Fill)
        .center_y(Fill)
        .into()
    } else if let Some(error) = &tab.error {
        container(
            column![
                text("Request failed")
                    .size(style::TEXT_TITLE)
                    .font(style::semibold())
                    .color(style::DANGER),
                text(error.as_str()).size(style::TEXT_BODY).font(style::mono()),
                text("Check the URL, the network connection and any unresolved variables.")
                    .size(style::TEXT_SM)
                    .color(style::TEXT_MUTED),
            ]
            .spacing(SP_2),
        )
        .padding(SP_3)
        .width(Fill)
        .style(style::error_card)
        .into()
    } else if let Some(resp) = &tab.response {
        response_view(tab, resp)
    } else {
        container(
            column![
                text("Send a request to see the response")
                    .size(style::TEXT_BODY)
                    .color(style::TEXT_MUTED),
                row![
                    container(
                        text("\u{2318}\u{21A9}")
                            .size(style::TEXT_SM)
                            .color(style::TEXT_SECONDARY),
                    )
                    .padding([2.0, SP_2])
                    .style(style::kbd),
                    text("to send").size(style::TEXT_SM).color(style::TEXT_MUTED),
                ]
                .spacing(SP_2)
                .align_y(CENTER_Y),
            ]
            .spacing(SP_2)
            .align_x(alignment::Horizontal::Center),
        )
        .center_x(Fill)
        .center_y(Fill)
        .into()
    };
    container(body).width(Fill).height(Fill).into()
}

/// Label/value pair in the response strip: muted label, primary value.
fn meta<'a>(label: &'static str, value: String) -> Element<'a, Message> {
    row![
        text(label).size(style::TEXT_SM).color(style::TEXT_MUTED),
        text(value).size(style::TEXT_BODY).color(style::TEXT_PRIMARY),
    ]
    .spacing(SP_1)
    .align_y(CENTER_Y)
    .into()
}

fn response_view<'a>(tab: &'a Tab, resp: &'a Response) -> Element<'a, Message> {
    let status_color = style::status_color(resp.status);
    let pill = container(
        text(format!("{} {}", resp.status, resp.status_text))
            .size(style::TEXT_BODY)
            .font(style::semibold())
            .color(status_color),
    )
    .padding([3.0, SP_2])
    .style(style::pill(status_color));
    let strip = row![
        pill,
        meta("Time", format!("{} ms", resp.elapsed_ms)),
        meta("Size", human_size(resp.size_bytes())),
        space().width(Fill),
        button(text("Copy body").size(style::TEXT_SM))
            .on_press(Message::CopyBody)
            .style(style::btn_secondary)
            .padding([3.0, SP_2]),
    ]
    .spacing(SP_4)
    .align_y(CENTER_Y);

    let tabs = row![
        underline_tab(
            "Body",
            None,
            tab.resp_tab == RespTab::Body,
            Message::RespTab(RespTab::Body)
        ),
        underline_tab(
            "Headers",
            Some(resp.headers.len()),
            tab.resp_tab == RespTab::Headers,
            Message::RespTab(RespTab::Headers),
        ),
    ]
    .spacing(SP_4);

    let content: Element<'a, Message> = match tab.resp_tab {
        RespTab::Body => column![
            segmented(
                vec![
                    ("Pretty", Message::RespPretty(true), tab.pretty),
                    ("Raw", Message::RespPretty(false), !tab.pretty),
                ],
                Length::Fixed(160.0),
            ),
            code_frame(
                text_editor(&tab.resp_content)
                    .on_action(Message::RespEdit)
                    .font(style::mono())
                    .size(style::TEXT_INPUT)
                    .style(style::editor)
                    .height(Fill)
                    .padding(0),
            )
            .height(Fill),
        ]
        .spacing(SP_2)
        .height(Fill)
        .into(),
        RespTab::Headers => {
            let mut table = column![].spacing(0);
            for (name, value) in &resp.headers {
                table = table.push(
                    column![
                        row![
                            text(name.as_str())
                                .size(style::TEXT_SM)
                                .font(style::mono())
                                .color(style::TEXT_SECONDARY)
                                .width(Length::FillPortion(1)),
                            text(value.as_str())
                                .size(style::TEXT_SM)
                                .font(style::mono())
                                .color(style::TEXT_PRIMARY)
                                .width(Length::FillPortion(2)),
                        ]
                        .spacing(SP_3)
                        .padding([SP_1 + 2.0, 0.0]),
                        rule::horizontal(1).style(style::divider),
                    ]
                    .spacing(0),
                );
            }
            scrollable(table).height(Fill).into()
        }
    };

    column![
        strip,
        column![tabs, rule::horizontal(1).style(style::divider)].spacing(0),
        content,
    ]
    .spacing(SP_3)
    .height(Fill)
    .into()
}

// ---------------------------------------------------------------------------
// Dialog pieces.
// ---------------------------------------------------------------------------

fn card_frame<'a>(content: Column<'a, Message>) -> Element<'a, Message> {
    container(content)
        .padding(SP_6)
        .width(Length::Fixed(680.0))
        .style(style::card)
        .into()
}

fn dialog_title<'a>(label: &'static str) -> Element<'a, Message> {
    text(label)
        .size(style::TEXT_TITLE)
        .font(style::semibold())
        .color(style::TEXT_PRIMARY)
        .into()
}

fn secondary_dialog_button<'a>(label: &'static str, press: Message) -> Element<'a, Message> {
    button(text(label).size(style::TEXT_BODY))
        .on_press(press)
        .style(style::btn_secondary)
        .padding([6.0, SP_3])
        .into()
}

fn primary_dialog_button<'a>(label: &'static str, press: Message) -> Element<'a, Message> {
    button(text(label).size(style::TEXT_BODY).font(style::semibold()))
        .on_press(press)
        .style(style::btn_primary)
        .padding([6.0, SP_4])
        .into()
}

/// Footer: left-aligned items, then the secondary and primary actions on the right.
fn dialog_footer<'a>(
    secondary: Vec<Element<'a, Message>>,
    primary: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut footer = row![space().width(Fill)].spacing(SP_2).align_y(CENTER_Y);
    for item in secondary {
        footer = footer.push(item);
    }
    if let Some(primary) = primary {
        footer = footer.push(primary);
    }
    footer.into()
}

fn import_card<'a>(editor: &'a text_editor::Content, error: Option<&'a str>) -> Element<'a, Message> {
    let mut body = column![
        dialog_title("Import"),
        text("Paste a cURL command, a Postman Collection v2.1 JSON document or a Postman environment JSON. Or choose a file.")
            .size(style::TEXT_SM)
            .color(style::TEXT_MUTED),
        code_frame(
            text_editor(editor)
                .placeholder("curl https://\u{2026} or a JSON document")
                .on_action(Message::ImportEdit)
                .font(style::mono())
                .size(style::TEXT_INPUT)
                .style(style::editor)
                .height(Length::Fixed(280.0))
                .padding(0),
        ),
    ]
    .spacing(SP_3);
    if let Some(error) = error {
        body = body.push(
            container(text(error).size(style::TEXT_SM).color(style::DANGER))
                .padding([SP_2, SP_3])
                .width(Fill)
                .style(style::error_card),
        );
    }
    body = body.push(dialog_footer(
        vec![
            secondary_dialog_button("Choose file\u{2026}", Message::ImportPickFile),
            secondary_dialog_button("Close", Message::CloseDialog),
        ],
        Some(primary_dialog_button("Import", Message::ImportSubmit)),
    ));
    card_frame(body)
}

fn code_card<'a>(lang: Language, content: &'a text_editor::Content) -> Element<'a, Message> {
    let body = column![
        row![
            dialog_title("Code snippet"),
            space().width(Fill),
            pick_list(Language::ALL, Some(lang), Message::CodeLang)
                .width(Length::Fixed(240.0))
                .style(style::pick_field)
                .menu_style(style::menu_popup),
        ]
        .align_y(CENTER_Y),
        text("Generated from the request with variables resolved.")
            .size(style::TEXT_SM)
            .color(style::TEXT_MUTED),
        code_frame(
            text_editor(content)
                .on_action(Message::CodeEdit)
                .font(style::mono())
                .size(style::TEXT_BODY)
                .style(style::editor)
                .height(Length::Fixed(340.0))
                .padding(0),
        ),
        dialog_footer(
            vec![secondary_dialog_button("Close", Message::CloseDialog)],
            Some(primary_dialog_button("Copy", Message::CopyCode)),
        ),
    ]
    .spacing(SP_3);
    card_frame(body)
}

/// Centres a button label vertically inside a fixed-height button.
fn centered<'a>(label: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(label).height(Fill).align_y(CENTER_Y).into()
}

/// Shortens `s` to at most `max` characters, ending with an ellipsis when cut.
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('\u{2026}');
        out
    }
}

/// "just now", "5m ago", "3h ago", "2d ago".
fn relative_time(timestamp: chrono::DateTime<chrono::Utc>) -> String {
    let secs = (chrono::Utc::now() - timestamp).num_seconds().max(0);
    match secs {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86_399 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86_400),
    }
}
