#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

mod app;
mod config;
mod driver;
mod engine;
mod i18n;
mod icons;
mod logbuf;
mod model;
mod state;
mod theme;
mod ui;

fn main() -> eframe::Result<()> {
    let (instances, startup_error) = match config::load() {
        Ok(instances) => (instances, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    let engine = engine::spawn_engine(instances.clone());

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([1024.0, 680.0]);
    if let Some(icon) = icons::window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Multi-DB Startup Console",
        options,
        Box::new(move |cc| {
            Ok(
                Box::new(app::DbConsoleApp::new(cc, engine, instances, startup_error))
                    as Box<dyn eframe::App>,
            )
        }),
    )
}
