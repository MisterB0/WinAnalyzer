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
    let path = fonts_folder().join("bahnschrift.ttf");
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

/// The first one that exists is used.
type FileNames = &'static [&'static str];
/// First and last characters.
type Ranges = &'static [(char, char)];

/// Fonts of Windows for scripts that the usual ones lack, with the characters they cover.
const MORE_FONTS: [(FileNames, Ranges); 5] = [
    // Hebrew and Arabic
    (
        &["segoeui.ttf"],
        &[
            ('\u{590}', '\u{8ff}'),
            ('\u{fb1d}', '\u{fdff}'),
            ('\u{fe70}', '\u{fefc}'),
        ],
    ),
    // India
    (&["Nirmala.ttc", "Nirmala.ttf"], &[('\u{900}', '\u{dff}')]),
    // Thai and Lao
    (&["leelawui.ttf"], &[('\u{e00}', '\u{eff}')]),
    // Korean
    (
        &["malgun.ttf"],
        &[('\u{1100}', '\u{11ff}'), ('\u{ac00}', '\u{d7af}')],
    ),
    // Chinese and Japanese
    (
        &["msyh.ttc", "msgothic.ttc"],
        &[
            ('\u{2e80}', '\u{312f}'),
            ('\u{3400}', '\u{9fff}'),
            ('\u{f900}', '\u{faff}'),
            ('\u{ff00}', '\u{ffef}'),
        ],
    ),
];

/// Loads more fonts once there are names that need them. They are large, so not before.
pub fn add_fonts<'a>(ctx: &egui::Context, texts: impl Iterator<Item = &'a str>) {
    let mut needed = [false; MORE_FONTS.len()];
    for c in texts.filter(|t| !t.is_ascii()).flat_map(str::chars) {
        for (needed, (_, ranges)) in needed.iter_mut().zip(MORE_FONTS) {
            *needed |= ranges
                .iter()
                .any(|&(first, last)| (first..=last).contains(&c));
        }
    }
    // Each font is looked for only once, also if it does not exist.
    let known = egui::Id::unique("more fonts");
    let tried = ctx.data(|d| {
        d.get_temp::<[bool; MORE_FONTS.len()]>(known)
            .unwrap_or_default()
    });
    for (needed, tried) in needed.iter_mut().zip(tried) {
        *needed &= !tried;
    }
    if needed == [false; MORE_FONTS.len()] {
        return;
    }
    let tried: [bool; MORE_FONTS.len()] = std::array::from_fn(|i| tried[i] || needed[i]);
    ctx.data_mut(|d| d.insert_temp(known, tried));
    let mut fonts = ctx.fonts(|f| f.definitions().clone());
    let mut changed = false;
    for ((names, _), _) in MORE_FONTS.iter().zip(needed).filter(|(_, needed)| *needed) {
        let key = names[0];
        let read = |name: &&str| std::fs::read(fonts_folder().join(name)).ok();
        let Some(data) = names.iter().find_map(read) else {
            continue;
        };
        fonts
            .font_data
            .insert(key.into(), Arc::new(egui::FontData::from_owned(data)));
        for family in fonts.families.values_mut() {
            family.push(key.into());
        }
        changed = true;
    }
    if changed {
        ctx.set_fonts(fonts);
    }
}

/// Text for a place where the user has to recognize it exactly: characters that cannot be seen,
/// or that turn the direction of the text around, appear as numbers.
pub fn revealed(ctx: &egui::Context, text: &str) -> String {
    let font = egui::FontId::proportional(15.0);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        // A space at the end of a name is easily overlooked.
        let ends_name = c == ' ' && matches!(chars.peek(), None | Some('\\' | ' '));
        let is_hidden = ends_name
            || c.is_control()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            || (c.is_whitespace() && c != ' ');
        if is_hidden || !(c.is_ascii() || ctx.fonts_mut(|f| f.has_glyph(&font, c))) {
            out.push_str(&format!("[U+{:04X}]", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

fn fonts_folder() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join("Fonts")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_characters_are_revealed_and_scripts_readable() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let text = "a\u{202e}b 日本 한국 ไทย";
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
                add_fonts(&ctx, [text].into_iter());
            });
            output.textures_delta.clear();
        }
        let shown = revealed(&ctx, text);
        assert!(shown.starts_with("a[U+202E]b "), "{shown}");
        assert_eq!(revealed(&ctx, r"C:\Größe é"), r"C:\Größe é");
        assert_eq!(revealed(&ctx, r"C:\a \b c "), r"C:\a[U+0020]\b c[U+0020]");
        for (font, name) in [
            ("msyh.ttc", "日本"),
            ("malgun.ttf", "한국"),
            ("leelawui.ttf", "ไทย"),
        ] {
            // Not every Windows has all fonts. Then the numbers have to do.
            let expected = fonts_folder().join(font).exists();
            assert_eq!(shown.contains(name), expected, "{shown}");
        }
    }
}
