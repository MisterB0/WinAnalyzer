//! Black background, white text, gray lines. Only file types have colors.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, Stroke};

pub const LINE: Color32 = Color32::from_gray(0x5c);
pub const ACTIVE: Color32 = Color32::from_gray(0x3d);
pub const HOVERED: Color32 = Color32::from_gray(0x26);

pub fn outlined(label: &str) -> egui::Button<'_> {
    egui::Button::new(label)
        .fill(Color32::BLACK)
        .stroke(Stroke::new(1.0, LINE))
}

pub fn apply(ctx: &egui::Context) {
    // Part of Windows, so it is loaded from there instead of being shipped.
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let path = PathBuf::from(windows).join(r"Fonts\bahnschrift.ttf");
    if let Ok(font) = std::fs::read(path) {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "bahnschrift".into(),
            Arc::new(egui::FontData::from_owned(font)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "bahnschrift".into());
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = Color32::BLACK;
        visuals.window_fill = Color32::BLACK;
        visuals.extreme_bg_color = Color32::BLACK;
        visuals.override_text_color = Some(Color32::WHITE);
        visuals.window_stroke = Stroke::new(1.0, LINE);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for font in style.text_styles.values_mut() {
            font.size = 15.0;
        }
    });
}
