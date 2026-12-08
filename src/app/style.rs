//! Palette and widget styles of the RapidPost dark theme.

use iced::theme::Palette;
use iced::widget::{button, container};
use iced::{Background, Border, Color, Theme};

use rapidpost::model::Method;

pub fn bg() -> Color {
    Color::from_rgb8(0x14, 0x16, 0x1b)
}

pub fn panel_bg() -> Color {
    Color::from_rgb8(0x1b, 0x1e, 0x25)
}

pub fn border_color() -> Color {
    Color::from_rgb8(0x2c, 0x31, 0x3c)
}

pub fn accent() -> Color {
    Color::from_rgb8(0xff, 0x7a, 0x1a)
}

pub fn muted() -> Color {
    Color::from_rgb8(0x8b, 0x93, 0xa1)
}

pub fn text_color() -> Color {
    Color::from_rgb8(0xe6, 0xe8, 0xec)
}

pub fn success() -> Color {
    Color::from_rgb8(0x3f, 0xb9, 0x50)
}

pub fn warning() -> Color {
    Color::from_rgb8(0xe3, 0xb3, 0x41)
}

pub fn danger() -> Color {
    Color::from_rgb8(0xf8, 0x51, 0x49)
}

pub fn info() -> Color {
    Color::from_rgb8(0x58, 0xa6, 0xff)
}

pub fn purple() -> Color {
    Color::from_rgb8(0xb0, 0x7c, 0xff)
}

/// The application theme (a custom dark palette with an orange accent).
pub fn theme() -> Theme {
    Theme::custom(
        "RapidPost",
        Palette {
            background: bg(),
            text: text_color(),
            primary: accent(),
            success: success(),
            warning: warning(),
            danger: danger(),
        },
    )
}

pub fn method_color(method: Method) -> Color {
    match method {
        Method::Get => success(),
        Method::Post => accent(),
        Method::Put => info(),
        Method::Patch => purple(),
        Method::Delete => danger(),
        Method::Head | Method::Options => muted(),
    }
}

/// Colour class of an HTTP status code.
pub fn status_color(code: u16) -> Color {
    match code {
        200..=299 => success(),
        300..=399 => info(),
        400..=499 => warning(),
        500..=599 => danger(),
        _ => muted(),
    }
}

fn framed(background: Color, border: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(Background::Color(background)),
        border: Border {
            color: border,
            width: 1.0,
            radius: radius.into(),
        },
        ..container::Style::default()
    }
}

pub fn app_bg(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(bg())),
        text_color: Some(text_color()),
        ..container::Style::default()
    }
}

pub fn panel(_: &Theme) -> container::Style {
    framed(panel_bg(), border_color(), 6.0)
}

pub fn card(_: &Theme) -> container::Style {
    framed(panel_bg(), accent(), 8.0)
}

pub fn scrim(_: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.55))),
        ..container::Style::default()
    }
}

/// Solid coloured badge (status pill).
pub fn pill(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            radius: 4.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// Button style for selectable items: highlighted when `active`, otherwise flat.
pub fn pick(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if active {
            button::primary(theme, status)
        } else {
            button::text(theme, status)
        }
    }
}
