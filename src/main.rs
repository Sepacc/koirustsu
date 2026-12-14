#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod card;
mod db;
mod logger;
mod pose;
mod procedural;
mod renderer;
mod rig;
#[cfg(test)]
mod perf_bench;

use app::KoiRustsuApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("koiRUSTsu — Koikatsu 3D Character Card Viewer")
            .with_inner_size([1360.0, 820.0])
            .with_min_inner_size([960.0, 620.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "koiRUSTsu",
        options,
        Box::new(|cc| Ok(Box::new(KoiRustsuApp::new(cc)))),
    )
}
