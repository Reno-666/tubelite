mod adblock;
mod config;
mod icons;
mod library;
mod ui;
mod youtube;

use std::cell::RefCell;

use gtk::gio::ApplicationFlags;
use gtk::prelude::*;
use gtk::Application;

use crate::config::APP_ID;

fn main() {
    let initial_url = std::env::args().nth(1);
    let app = Application::builder()
        .application_id(APP_ID)
        .flags(ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let pending_url = RefCell::new(initial_url);

    app.connect_command_line(move |app, cmd| {
        let args = cmd.arguments();
        if let Some(arg) = args.get(1).and_then(|s| s.to_str()) {
            *pending_url.borrow_mut() = Some(arg.to_string());
        }
        if let Some(win) = app.active_window() {
            win.present();
        } else {
            ui::build_ui(app, pending_url.borrow_mut().take());
        }
        0
    });

    app.run();
}
