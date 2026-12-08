#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;

fn main() -> iced::Result {
    app::run()
}
