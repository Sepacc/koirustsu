#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod capture;
mod card;
mod db;
mod item_picker;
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
    if let Some(code) = capture::maybe_run_cli_capture() {
        std::process::exit(code);
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("koiRUSTsu — Koikatsu 3D Character Card Viewer")
            .with_inner_size([1280.0, 720.0])
            .with_min_inner_size([900.0, 560.0])
            .with_maximized(true),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(
                eframe::egui_wgpu::WgpuSetupCreateNew {
                    device_descriptor: std::sync::Arc::new(|adapter| {
                        let base_limits = if adapter.get_info().backend == eframe::wgpu::Backend::Gl {
                            eframe::wgpu::Limits::downlevel_webgl2_defaults()
                        } else {
                            eframe::wgpu::Limits::default()
                        };
                        eframe::wgpu::DeviceDescriptor {
                            label: Some("koirustsu wgpu device"),
                            required_features: adapter.features()
                                & eframe::wgpu::Features::TEXTURE_COMPRESSION_BC,
                            required_limits: eframe::wgpu::Limits {
                                max_texture_dimension_2d: 8192,
                                ..base_limits
                            },
                            memory_hints: eframe::wgpu::MemoryHints::default(),
                        }
                    }),
                    ..Default::default()
                },
            ),
            ..Default::default()
        },
        ..Default::default()
    };

    eframe::run_native(
        "koiRUSTsu",
        options,
        Box::new(|cc| Ok(Box::new(KoiRustsuApp::new(cc)))),
    )
}
