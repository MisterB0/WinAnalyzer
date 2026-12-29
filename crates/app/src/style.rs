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
        // Outlines of checkboxes and text fields.
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
        visuals.widgets.inactive.bg_fill = Color32::BLACK;
        for font in style.text_styles.values_mut() {
            font.size = 15.0;
        }
    });
}

/// One of several buttons of which one is active.
pub fn choice(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    ui.add(outlined(label).fill(if active { ACTIVE } else { Color32::BLACK }))
}

/// A page in front of everything else. Esc and clicks beside it close it.
pub fn modal(name: &str, width: f32) -> Modal {
    Modal {
        inner: egui::Modal::new(egui::Id::unique(name))
            .backdrop_color(Color32::from_black_alpha(170))
            .frame(
                egui::Frame::new()
                    .fill(Color32::BLACK)
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(8.0)
                    .inner_margin(22.0),
            ),
        width,
    }
}

pub struct Modal {
    inner: egui::Modal,
    width: f32,
}

impl Modal {
    pub fn show<T>(
        self,
        ctx: &egui::Context,
        content: impl FnOnce(&mut egui::Ui) -> T,
    ) -> egui::ModalResponse<T> {
        let width = self.width;
        self.inner.show(ctx, |ui| {
            ui.set_width(width);
            content(ui)
        })
    }
}
