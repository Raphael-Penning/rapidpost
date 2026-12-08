//! RapidPost graphical client (iced 0.14).
//!
//! - `state`: application state, message types and pure helpers (tree, grids, URL sync)
//! - `update`: message handling, HTTP sending, import/export, persistence
//! - `view`: widget tree (sidebar, tabs, request and response panes, dialogs)
//! - `style`: palette and widget styles

mod state;
mod style;
mod update;
mod view;

use iced::{window, Size};

use state::App;

pub fn run() -> iced::Result {
    iced::application(App::boot, App::update, App::view)
        .title("RapidPost")
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window::Settings {
            size: Size::new(1400.0, 900.0),
            min_size: Some(Size::new(1000.0, 640.0)),
            ..window::Settings::default()
        })
        .run()
}
