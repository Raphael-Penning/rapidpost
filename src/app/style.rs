//! Design tokens and widget styles of the RapidPost dark theme.
//!
//! Every colour, spacing step, radius, type size and shadow used by the UI is defined here;
//! `view.rs` refers to these tokens only. The rationale and the full token table live in
//! `docs/design.md`.

use iced::border::Radius;
use iced::font::Weight;
use iced::overlay::menu;
use iced::theme::Palette;
use iced::widget::{button, checkbox, container, pick_list, rule, text_editor, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector};

use rapidpost::model::Method;

// ---------------------------------------------------------------------------
// Spacing (px), radii (px), type sizes (px), fixed heights (px).
// ---------------------------------------------------------------------------

pub const SP_1: f32 = 4.0;
pub const SP_2: f32 = 8.0;
pub const SP_3: f32 = 12.0;
pub const SP_4: f32 = 16.0;
pub const SP_6: f32 = 24.0;

/// Inputs, pills, key caps, tree rows.
pub const RADIUS_SM: f32 = 4.0;
/// Buttons, segmented segments, popups.
pub const RADIUS_MD: f32 = 6.0;
/// Cards, dialogs, code and response frames.
pub const RADIUS_LG: f32 = 8.0;

/// Badges and uppercase section labels.
pub const TEXT_XS: f32 = 11.0;
/// Secondary text, tabs of the request editor, status bar.
pub const TEXT_SM: f32 = 12.0;
/// Body text.
pub const TEXT_BODY: f32 = 13.0;
/// Inputs, URL bar and monospace content.
pub const TEXT_INPUT: f32 = 14.0;
/// Dialog and section titles.
pub const TEXT_TITLE: f32 = 16.0;
/// Brand mark.
pub const TEXT_BRAND: f32 = 18.0;

/// Height of a tree or history row.
pub const ROW_HEIGHT: f32 = 28.0;
/// Height of the request bar (method, URL, Send, Save, Code).
pub const CONTROL_HEIGHT: f32 = 36.0;
/// Height of the status bar.
pub const STATUS_BAR_HEIGHT: f32 = 24.0;
/// Width of the sidebar.
pub const SIDEBAR_WIDTH: f32 = 280.0;
/// Width of the accent indicator on the left of a selected tree row.
pub const INDICATOR_WIDTH: f32 = 2.0;

// ---------------------------------------------------------------------------
// Colour tokens.
// ---------------------------------------------------------------------------

const fn hex(v: u32) -> Color {
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

// Surfaces, back to front.
pub const BG_APP: Color = hex(0x0F1115);
pub const BG_SIDEBAR: Color = hex(0x14171C);
pub const BG_PANEL: Color = hex(0x181B21);
pub const BG_RAISED: Color = hex(0x1E2229);
pub const BG_HOVER: Color = hex(0x252A33);
pub const BG_SELECTED: Color = hex(0x2A303A);

// Borders.
pub const BORDER_SUBTLE: Color = hex(0x2A2F38);
pub const BORDER_STRONG: Color = hex(0x3A404B);

// Text.
pub const TEXT_PRIMARY: Color = hex(0xE6E8EC);
pub const TEXT_SECONDARY: Color = hex(0xA3ABB8);
/// Only for labels of 12px and above; never for body copy.
pub const TEXT_MUTED: Color = hex(0x8790A0);
pub const TEXT_ON_ACCENT: Color = hex(0x1A0E05);

// Brand accent.
pub const ACCENT: Color = hex(0xFF7A1A);
pub const ACCENT_HOVER: Color = hex(0xFF8F3D);
pub const ACCENT_PRESSED: Color = hex(0xE86A0C);
pub const ACCENT_SUBTLE: Color = Color::from_rgba(1.0, 122.0 / 255.0, 26.0 / 255.0, 0.14);

// Semantic.
pub const SUCCESS: Color = hex(0x3FB950);
pub const INFO: Color = hex(0x58A6FF);
pub const WARNING: Color = hex(0xE3B341);
pub const DANGER: Color = hex(0xF85149);
pub const PURPLE: Color = hex(0xB07CFF);

// Method colours. POST is amber so that it never reads as the accent.
pub const METHOD_POST: Color = hex(0xF0A030);

/// Scrim behind dialogs.
pub const SCRIM: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.6);

// ---------------------------------------------------------------------------
// Fonts.
// ---------------------------------------------------------------------------

pub fn mono() -> Font {
    Font::MONOSPACE
}

pub fn mono_bold() -> Font {
    Font {
        weight: Weight::Bold,
        ..Font::MONOSPACE
    }
}

pub fn semibold() -> Font {
    Font {
        weight: Weight::Semibold,
        ..Font::DEFAULT
    }
}

pub fn bold() -> Font {
    Font {
        weight: Weight::Bold,
        ..Font::DEFAULT
    }
}

// ---------------------------------------------------------------------------
// Semantic mappings.
// ---------------------------------------------------------------------------

/// The application theme: the palette feeds iced's defaults (menus, scrollbars, selection).
pub fn theme() -> Theme {
    Theme::custom(
        "RapidPost",
        Palette {
            background: BG_APP,
            text: TEXT_PRIMARY,
            primary: ACCENT,
            success: SUCCESS,
            warning: WARNING,
            danger: DANGER,
        },
    )
}

pub fn method_color(method: Method) -> Color {
    match method {
        Method::Get => SUCCESS,
        Method::Post => METHOD_POST,
        Method::Put => INFO,
        Method::Patch => PURPLE,
        Method::Delete => DANGER,
        Method::Head | Method::Options => TEXT_MUTED,
    }
}

/// Colour class of an HTTP status code.
pub fn status_color(code: u16) -> Color {
    match code {
        200..=299 => SUCCESS,
        300..=399 => INFO,
        400..=499 => WARNING,
        500..=599 => DANGER,
        _ => TEXT_MUTED,
    }
}

pub fn alpha(color: Color, factor: f32) -> Color {
    color.scale_alpha(factor)
}

fn shadow_card() -> Shadow {
    Shadow {
        color: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
        offset: Vector::new(0.0, 12.0),
        blur_radius: 32.0,
    }
}

fn edge(color: Color, width: f32, radius: f32) -> Border {
    Border {
        color,
        width,
        radius: radius.into(),
    }
}

fn top_radius(radius: f32) -> Radius {
    Radius {
        top_left: radius,
        top_right: radius,
        bottom_right: 0.0,
        bottom_left: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Containers.
// ---------------------------------------------------------------------------

pub fn app_bg(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_APP)),
        text_color: Some(TEXT_PRIMARY),
        ..container::Style::default()
    }
}

/// Sidebar, top bar and status bar share this surface.
pub fn chrome(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SIDEBAR)),
        text_color: Some(TEXT_PRIMARY),
        ..container::Style::default()
    }
}

/// Tab strip: sits below the top bar, darker than the active tab.
pub fn tab_strip(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_APP)),
        ..container::Style::default()
    }
}

/// Unified request-bar group: method pick and URL input share one raised, rounded frame.
pub fn group(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_RAISED)),
        border: edge(BORDER_SUBTLE, 1.0, RADIUS_MD),
        ..container::Style::default()
    }
}

/// Bordered, inset frame for the body editor and the response viewer.
pub fn code_frame(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_APP)),
        border: edge(BORDER_SUBTLE, 1.0, RADIUS_LG),
        ..container::Style::default()
    }
}

/// Dialog card.
pub fn card(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_PANEL)),
        border: edge(BORDER_SUBTLE, 1.0, RADIUS_LG),
        shadow: shadow_card(),
        text_color: Some(TEXT_PRIMARY),
        ..container::Style::default()
    }
}

/// Raised rounded track of a segmented control.
pub fn segmented(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_RAISED)),
        border: edge(BORDER_SUBTLE, 1.0, RADIUS_MD),
        ..container::Style::default()
    }
}

pub fn scrim(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SCRIM)),
        ..container::Style::default()
    }
}

/// Status pill: semantic colour at 18% alpha behind full-strength text.
pub fn pill(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(color),
        background: Some(Background::Color(alpha(color, 0.18))),
        border: edge(Color::TRANSPARENT, 0.0, RADIUS_SM),
        ..container::Style::default()
    }
}

/// Full-width notice strip under the top bar (self-update), tinted with `color`.
pub fn banner(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(TEXT_PRIMARY),
        background: Some(Background::Color(alpha(color, 0.12))),
        border: edge(alpha(color, 0.35), 0.0, 0.0),
        ..container::Style::default()
    }
}

/// Danger-tinted card for request failures.
pub fn error_card(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(alpha(DANGER, 0.10))),
        border: edge(alpha(DANGER, 0.45), 1.0, RADIUS_LG),
        text_color: Some(TEXT_PRIMARY),
        ..container::Style::default()
    }
}

/// Key cap for keyboard shortcut hints.
pub fn kbd(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_RAISED)),
        border: edge(BORDER_STRONG, 1.0, RADIUS_SM),
        text_color: Some(TEXT_SECONDARY),
        ..container::Style::default()
    }
}

/// Solid colour block: accent indicators, the active-environment dot.
pub fn fill(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        border: edge(Color::TRANSPARENT, 0.0, RADIUS_SM),
        ..container::Style::default()
    }
}

// ---------------------------------------------------------------------------
// Dividers.
// ---------------------------------------------------------------------------

pub fn divider(_: &Theme) -> rule::Style {
    rule::Style {
        color: BORDER_SUBTLE,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

// ---------------------------------------------------------------------------
// Buttons.
// ---------------------------------------------------------------------------

fn by_status<T>(status: button::Status, active: T, hovered: T, pressed: T, disabled: T) -> T {
    match status {
        button::Status::Active => active,
        button::Status::Hovered => hovered,
        button::Status::Pressed => pressed,
        button::Status::Disabled => disabled,
    }
}

fn button_style(
    background: Option<Color>,
    text: Color,
    edge_color: Option<Color>,
    radius: Radius,
) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color: text,
        border: Border {
            color: edge_color.unwrap_or(Color::TRANSPARENT),
            width: if edge_color.is_some() { 1.0 } else { 0.0 },
            radius,
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Primary action (Send, Save in dialogs, Import): accent fill, dark text.
pub fn btn_primary(_: &Theme, status: button::Status) -> button::Style {
    let bg = by_status(status, ACCENT, ACCENT_HOVER, ACCENT_PRESSED, alpha(ACCENT, 0.4));
    let text = by_status(
        status,
        TEXT_ON_ACCENT,
        TEXT_ON_ACCENT,
        TEXT_ON_ACCENT,
        alpha(TEXT_ON_ACCENT, 0.6),
    );
    button_style(Some(bg), text, None, Radius::from(RADIUS_MD))
}

/// Secondary action: ghost with a subtle border.
pub fn btn_secondary(_: &Theme, status: button::Status) -> button::Style {
    let bg = by_status(status, None, Some(BG_HOVER), Some(BG_SELECTED), None);
    let edge_color = by_status(
        status,
        BORDER_SUBTLE,
        BORDER_STRONG,
        BORDER_STRONG,
        alpha(BORDER_SUBTLE, 0.4),
    );
    let text = by_status(
        status,
        TEXT_PRIMARY,
        TEXT_PRIMARY,
        TEXT_PRIMARY,
        alpha(TEXT_PRIMARY, 0.4),
    );
    button_style(bg, text, Some(edge_color), Radius::from(RADIUS_MD))
}

/// Ghost: no chrome until hovered. Used for toolbars and inline icon actions.
pub fn btn_ghost(_: &Theme, status: button::Status) -> button::Style {
    let bg = by_status(status, None, Some(BG_HOVER), Some(BG_SELECTED), None);
    let text = by_status(
        status,
        TEXT_SECONDARY,
        TEXT_PRIMARY,
        TEXT_PRIMARY,
        alpha(TEXT_MUTED, 0.4),
    );
    button_style(bg, text, None, Radius::from(RADIUS_MD))
}

/// Destructive action shown as an outline (Cancel while sending, dialog delete).
pub fn btn_danger(_: &Theme, status: button::Status) -> button::Style {
    let bg = by_status(
        status,
        None,
        Some(alpha(DANGER, 0.12)),
        Some(alpha(DANGER, 0.22)),
        None,
    );
    let edge_color = by_status(status, alpha(DANGER, 0.6), DANGER, DANGER, alpha(DANGER, 0.3));
    let text = by_status(status, DANGER, DANGER, DANGER, alpha(DANGER, 0.4));
    button_style(bg, text, Some(edge_color), Radius::from(RADIUS_MD))
}

/// Row delete (x) in key/value grids: muted until hovered, then danger.
pub fn btn_delete(_: &Theme, status: button::Status) -> button::Style {
    let bg = by_status(
        status,
        None,
        Some(alpha(DANGER, 0.12)),
        Some(alpha(DANGER, 0.22)),
        None,
    );
    let text = by_status(status, TEXT_MUTED, DANGER, DANGER, alpha(TEXT_MUTED, 0.4));
    button_style(bg, text, None, Radius::from(RADIUS_SM))
}

/// Tree or environment row. `selected` gets the selected surface and primary text.
pub fn tree_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if selected {
            Some(BG_SELECTED)
        } else {
            by_status(status, None, Some(BG_HOVER), Some(BG_HOVER), None)
        };
        let text = if selected {
            TEXT_PRIMARY
        } else {
            by_status(
                status,
                TEXT_SECONDARY,
                TEXT_PRIMARY,
                TEXT_PRIMARY,
                alpha(TEXT_MUTED, 0.4),
            )
        };
        button_style(bg, text, None, Radius::from(RADIUS_SM))
    }
}

/// Surface of a browser-style request tab: the active tab takes the panel colour.
pub fn tab_surface(active: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: if active {
            Some(Background::Color(BG_PANEL))
        } else {
            None
        },
        border: Border {
            radius: top_radius(RADIUS_MD),
            ..Border::default()
        },
        text_color: Some(TEXT_PRIMARY),
        ..container::Style::default()
    }
}

/// Label part of a request tab. Inactive tabs show a hover surface; the active one
/// inherits the panel colour of `tab_surface`.
pub fn request_tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if active {
            None
        } else {
            by_status(status, None, Some(BG_HOVER), Some(BG_HOVER), None)
        };
        let text = if active { TEXT_PRIMARY } else { TEXT_SECONDARY };
        button_style(bg, text, None, top_radius(RADIUS_MD))
    }
}

/// Close (x) on a request tab: muted, brighter on hover.
pub fn tab_close(_: &Theme, status: button::Status) -> button::Style {
    let bg = by_status(status, None, Some(BG_SELECTED), Some(BG_SELECTED), None);
    let text = by_status(
        status,
        TEXT_MUTED,
        TEXT_PRIMARY,
        TEXT_PRIMARY,
        alpha(TEXT_MUTED, 0.4),
    );
    button_style(bg, text, None, Radius::from(RADIUS_SM))
}

/// Underline sub-tab. The 2px accent underline is drawn by the view.
pub fn underline_tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let text = if active {
            TEXT_PRIMARY
        } else {
            by_status(
                status,
                TEXT_SECONDARY,
                TEXT_PRIMARY,
                TEXT_PRIMARY,
                alpha(TEXT_MUTED, 0.4),
            )
        };
        button_style(None, text, None, Radius::from(0.0))
    }
}

/// Segment of a segmented control.
pub fn segment(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        if selected {
            button_style(Some(BG_SELECTED), TEXT_PRIMARY, None, Radius::from(RADIUS_MD))
        } else {
            let bg = by_status(status, None, Some(BG_HOVER), Some(BG_HOVER), None);
            let text = by_status(
                status,
                TEXT_SECONDARY,
                TEXT_PRIMARY,
                TEXT_PRIMARY,
                alpha(TEXT_MUTED, 0.4),
            );
            button_style(bg, text, None, Radius::from(RADIUS_MD))
        }
    }
}

// ---------------------------------------------------------------------------
// Pick lists.
// ---------------------------------------------------------------------------

/// Standard dropdown: raised, subtle border.
pub fn pick_field(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border_color = match status {
        pick_list::Status::Active => BORDER_SUBTLE,
        pick_list::Status::Hovered => BORDER_STRONG,
        pick_list::Status::Opened { .. } => ACCENT,
    };
    pick_list::Style {
        text_color: TEXT_PRIMARY,
        placeholder_color: TEXT_MUTED,
        handle_color: TEXT_MUTED,
        background: Background::Color(BG_RAISED),
        border: edge(border_color, 1.0, RADIUS_SM),
    }
}

/// Method dropdown inside the request group: its text takes the method colour.
pub fn method_pick(color: Color) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_, status| {
        let bg = match status {
            pick_list::Status::Active => Color::TRANSPARENT,
            pick_list::Status::Hovered | pick_list::Status::Opened { .. } => BG_HOVER,
        };
        pick_list::Style {
            text_color: color,
            placeholder_color: TEXT_MUTED,
            handle_color: TEXT_MUTED,
            background: Background::Color(bg),
            border: edge(Color::TRANSPARENT, 0.0, RADIUS_SM),
        }
    }
}

/// Popup list of every dropdown.
pub fn menu_popup(_: &Theme) -> menu::Style {
    menu::Style {
        background: Background::Color(BG_PANEL),
        border: edge(BORDER_STRONG, 1.0, RADIUS_MD),
        text_color: TEXT_PRIMARY,
        selected_text_color: TEXT_PRIMARY,
        selected_background: Background::Color(BG_SELECTED),
        shadow: shadow_card(),
    }
}

// ---------------------------------------------------------------------------
// Text inputs and editors.
// ---------------------------------------------------------------------------

/// Standard text field (dialogs, auth fields, tree rename): raised, visible focus ring.
pub fn input(_: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Active => BORDER_SUBTLE,
        text_input::Status::Hovered => BORDER_STRONG,
        text_input::Status::Focused { .. } => ACCENT,
        text_input::Status::Disabled => alpha(BORDER_SUBTLE, 0.5),
    };
    let bg = match status {
        text_input::Status::Disabled => alpha(BG_RAISED, 0.6),
        _ => BG_RAISED,
    };
    text_input::Style {
        background: Background::Color(bg),
        border: edge(border_color, 1.0, RADIUS_SM),
        icon: TEXT_MUTED,
        placeholder: TEXT_MUTED,
        value: TEXT_PRIMARY,
        selection: ACCENT_SUBTLE,
    }
}

/// Borderless cell of a key/value grid or the URL bar. Raised only on hover, accent on focus.
pub fn cell(_: &Theme, status: text_input::Status) -> text_input::Style {
    let (bg, border_color) = match status {
        text_input::Status::Active => (Color::TRANSPARENT, Color::TRANSPARENT),
        text_input::Status::Hovered => (BG_RAISED, Color::TRANSPARENT),
        text_input::Status::Focused { .. } => (BG_RAISED, ACCENT),
        text_input::Status::Disabled => (Color::TRANSPARENT, Color::TRANSPARENT),
    };
    text_input::Style {
        background: Background::Color(bg),
        border: edge(border_color, 1.0, RADIUS_SM),
        icon: TEXT_MUTED,
        placeholder: TEXT_MUTED,
        value: TEXT_PRIMARY,
        selection: ACCENT_SUBTLE,
    }
}

/// Text editor inside a `code_frame` container: the container draws the border.
pub fn editor(_: &Theme, status: text_editor::Status) -> text_editor::Style {
    let border_color = match status {
        text_editor::Status::Focused { .. } => ACCENT,
        _ => Color::TRANSPARENT,
    };
    text_editor::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: edge(border_color, 0.0, RADIUS_LG),
        placeholder: TEXT_MUTED,
        value: TEXT_PRIMARY,
        selection: ACCENT_SUBTLE,
    }
}

// ---------------------------------------------------------------------------
// Checkbox.
// ---------------------------------------------------------------------------

pub fn checkbox_accent(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let (checked, hovered, disabled) = match status {
        checkbox::Status::Active { is_checked } => (is_checked, false, false),
        checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
        checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
    };
    let (background, edge_color, icon) = if checked {
        (ACCENT, ACCENT, TEXT_ON_ACCENT)
    } else if hovered {
        (BG_RAISED, ACCENT, TEXT_PRIMARY)
    } else {
        (BG_RAISED, BORDER_STRONG, TEXT_PRIMARY)
    };
    let fade = if disabled { 0.4 } else { 1.0 };
    checkbox::Style {
        background: Background::Color(alpha(background, fade)),
        icon_color: alpha(icon, fade),
        border: edge(alpha(edge_color, fade), 1.0, RADIUS_SM),
        text_color: Some(TEXT_PRIMARY),
    }
}
