#![forbid(unsafe_code)]
// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod camera;
mod quality;
mod render;
mod text;
mod ui;
mod worker;

use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use winanalyzer_core::show_error;

fn main() -> ExitCode {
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
    let result = eframe::run_native(
        "WinAnalyzer",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc, root)?))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            show_error("WinAnalyzer", &text::no_graphics(&error.to_string()));
            ExitCode::FAILURE
        }
    }
}
