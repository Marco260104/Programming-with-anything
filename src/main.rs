#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Programming with anything: a native manual coding workspace.
//! Copyright 2026 Programming with anything contributors. Apache-2.0.

mod actions;
mod app;
mod exchange;
mod flow;
mod history;
mod mobile;
mod rea;
mod skills;
mod splash;
mod terminal;
mod theme;
mod updater;
mod widgets;

use eframe::egui;

fn icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData { rgba: image.into_raw(), width, height })
}

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Programming with anything")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([760.0, 540.0])
        // The top bar is drawn by the app, like the Electron window's custom title bar.
        .with_decorations(false)
        .with_transparent(false);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        "Programming with anything",
        eframe::NativeOptions {
            viewport,
            centered: true,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
