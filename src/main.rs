#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

mod app;
mod config;
mod driver;
mod engine;
mod logbuf;
mod model;

fn main() -> eframe::Result<()> {
    let instances = config::load().unwrap_or_default();
    let engine = engine::spawn_engine(instances.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "多数据库启动控制台",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::DbConsoleApp::new(cc, engine, instances)) as Box<dyn eframe::App>)
        }),
    )
}
