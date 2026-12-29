#![forbid(unsafe_code)]
// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod analysis;
mod anim;
mod ask;
mod camera;
mod cull;
mod quality;
mod render;
mod settings;
mod shell;
mod start;
mod style;
mod text;
mod ui;
mod worker;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use winanalyzer_core::show_error;

use settings::LanguageChoice;

/// Splits `[--lang de|en] [PATH]`.
fn parse(mut args: impl Iterator<Item = OsString>) -> (Option<LanguageChoice>, Option<PathBuf>) {
    let (mut language, mut root) = (None, None);
    while let Some(arg) = args.next() {
        if arg == "--lang" {
            language = match args.next() {
                Some(l) if l == "de" => Some(LanguageChoice::German),
                Some(l) if l == "en" => Some(LanguageChoice::English),
                _ => None,
            };
        } else if !arg.is_empty() {
            root = Some(PathBuf::from(arg));
        }
    }
    (language, root)
}

fn main() -> ExitCode {
    let (language, root) = parse(std::env::args_os().skip(1));
    // Until the settings are loaded, and in case that this fails.
    text::set_language(settings::Settings::default().language());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WinAnalyzer")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png"))
                    .expect("the icon is part of the program"),
            )
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 32,
        multisampling: render::SAMPLES as u16,
        ..Default::default()
    };
    let result = eframe::run_native(
        "WinAnalyzer",
        options,
        Box::new(|cc| Ok(Box::new(ui::App::new(cc, root, language)?))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            show_error("WinAnalyzer", &text::no_graphics(&error.to_string()));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        let parse = |args: &[&str]| parse(args.iter().map(OsString::from));
        let path = |p: &str| Some(PathBuf::from(p));
        assert_eq!(parse(&[]), (None, None));
        assert_eq!(parse(&["C:"]), (None, path("C:")));
        assert_eq!(
            parse(&["--lang", "en", "X"]),
            (Some(LanguageChoice::English), path("X"))
        );
        assert_eq!(
            parse(&["X", "--lang", "de"]),
            (Some(LanguageChoice::German), path("X"))
        );
        assert_eq!(parse(&["--lang"]), (None, None));
    }
}
