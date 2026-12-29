#![forbid(unsafe_code)]
// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod camera;
mod render;
mod text;
mod ui;
mod worker;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    let root = std::env::args_os().nth(1).map_or_else(
        || std::env::var_os("SystemDrive").map_or_else(|| PathBuf::from("C:"), PathBuf::from),
        PathBuf::from,
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WinAnalyzer")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([720.0, 480.0]),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 32,
        multisampling: render::SAMPLES as u16,
        ..Default::default()
    };
    eframe::run_native(
        "WinAnalyzer",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc, root)?))),
    )
}
