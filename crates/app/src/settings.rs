//! What the user can configure. Kept in `%APPDATA%\WinAnalyzer`.

use eframe::egui::{self, vec2};
use serde::{Deserialize, Serialize};
use winanalyzer_core::{View, prefers_german};

use crate::ask::Assistant;
use crate::quality;
use crate::style::{choice, modal, outlined};
use crate::text::{self, Language};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageChoice {
    #[default]
    Windows,
    German,
    English,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartView {
    #[default]
    Boxes,
    Cloud,
    Tree,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animations {
    #[default]
    Windows,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Points {
    /// As many as the computer can handle.
    #[default]
    Automatic,
    Few,
    Medium,
    Many,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: LanguageChoice,
    pub view: StartView,
    pub flat: bool,
    pub animations: Animations,
    pub points: Points,
    /// Ask before something goes to the recycle bin.
    pub confirm_recycling: bool,
    pub assistant: Assistant,
    /// Empty for the default text, which follows the language.
    pub prompt: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: LanguageChoice::default(),
            view: StartView::default(),
            flat: false,
            animations: Animations::default(),
            points: Points::default(),
            confirm_recycling: true,
            assistant: Assistant::default(),
            prompt: String::new(),
        }
    }
}

impl Settings {
    pub const KEY: &str = "settings";

    pub fn language(&self) -> Language {
        match self.language {
            LanguageChoice::German => Language::German,
            LanguageChoice::English => Language::English,
            LanguageChoice::Windows if prefers_german() => Language::German,
            LanguageChoice::Windows => Language::English,
        }
    }

    pub fn view(&self) -> View {
        match self.view {
            StartView::Boxes => View::Boxes,
            StartView::Cloud => View::Cloud,
            StartView::Tree => View::Tree,
        }
    }

    pub fn animate(&self) -> bool {
        match self.animations {
            Animations::Windows => winanalyzer_core::animations_enabled(),
            Animations::On => true,
            Animations::Off => false,
        }
    }

    /// `None` to find out what the computer can handle.
    pub fn points(&self) -> Option<usize> {
        match self.points {
            Points::Automatic => None,
            Points::Few => Some(quality::LEAST),
            Points::Medium => Some(50_000),
            Points::Many => Some(quality::FULL),
        }
    }

    pub fn prompt(&self) -> &str {
        if self.prompt.trim().is_empty() {
            text::default_prompt()
        } else {
            &self.prompt
        }
    }
}

/// The settings page. Returns `true` when the user is done.
pub fn show(ctx: &egui::Context, settings: &mut Settings) -> bool {
    let response = modal("settings", 600.0).show(ctx, |ui| {
        ui.label(egui::RichText::new(text::settings()).size(24.0));
        ui.add_space(12.0);
        let mut done = false;
        egui::ScrollArea::vertical()
            .max_height(ctx.content_rect().height() - 190.0)
            .show(ui, |ui| {
                rows(ui, settings);
            });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = vec2(16.0, 8.0);
            done = ui.add(outlined(text::close())).clicked();
            if ui.add(outlined(text::reset())).clicked() {
                *settings = Settings::default();
            }
        });
        done
    });
    response.inner || response.should_close()
}

fn rows(ui: &mut egui::Ui, s: &mut Settings) {
    use LanguageChoice as L;
    row(
        ui,
        text::language(),
        &mut s.language,
        &[
            (text::like_windows(), L::Windows),
            // Languages are called by their own names, to be found by those who cannot read the rest.
            ("Deutsch", L::German),
            ("English", L::English),
        ],
    );
    row(
        ui,
        text::first_view(),
        &mut s.view,
        &[
            (text::boxes(), StartView::Boxes),
            (text::cloud(), StartView::Cloud),
            (text::tree(), StartView::Tree),
        ],
    );
    row(ui, "", &mut s.flat, &[("3D", false), ("2D", true)]);
    row(
        ui,
        text::animations(),
        &mut s.animations,
        &[
            (text::like_windows(), Animations::Windows),
            (text::on(), Animations::On),
            (text::off(), Animations::Off),
        ],
    );
    row(
        ui,
        text::number_of_points(),
        &mut s.points,
        &[
            (text::automatic(), Points::Automatic),
            (text::few(), Points::Few),
            (text::medium(), Points::Medium),
            (text::many(), Points::Many),
        ],
    );
    row(
        ui,
        text::before_recycling(),
        &mut s.confirm_recycling,
        &[(text::ask_first(), true), (text::do_not_ask(), false)],
    );
    row(
        ui,
        text::assistant(),
        &mut s.assistant,
        &[
            ("Claude", Assistant::Claude),
            ("Claude Code", Assistant::ClaudeCode),
            ("ChatGPT", Assistant::ChatGpt),
        ],
    );
    ui.label(egui::RichText::new(text::about_assistant(s.assistant)).size(13.0));
    ui.add_space(12.0);

    ui.label(text::prompt());
    ui.add_space(4.0);
    let mut prompt = s.prompt().to_owned();
    let field = egui::TextEdit::multiline(&mut prompt)
        .desired_width(f32::INFINITY)
        .desired_rows(7)
        .margin(vec2(8.0, 7.0));
    if ui.add(field).changed() {
        // The default text is not stored, so that it keeps following the language.
        s.prompt = if prompt == text::default_prompt() {
            String::new()
        } else {
            prompt
        };
    }
    ui.label(egui::RichText::new(text::prompt_placeholders()).size(13.0));
}

fn row<T: PartialEq + Copy>(ui: &mut egui::Ui, title: &str, value: &mut T, choices: &[(&str, T)]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding = vec2(12.0, 6.0);
        ui.allocate_ui_with_layout(
            vec2(170.0, 30.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(170.0);
                ui.label(title);
            },
        );
        for &(label, this) in choices {
            if choice(ui, label, *value == this).clicked() {
                *value = this;
            }
        }
    });
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survive_saving_and_missing_fields() {
        let settings = Settings {
            language: LanguageChoice::English,
            assistant: Assistant::ChatGpt,
            prompt: "a \"b\"\nc {path}".to_owned(),
            confirm_recycling: false,
            ..Settings::default()
        };
        let text = ron::to_string(&settings).unwrap();
        assert_eq!(ron::from_str::<Settings>(&text).unwrap(), settings);
        // Written by an older version that knew less.
        let old: Settings = ron::from_str("(language: German)").unwrap();
        assert_eq!(old.language, LanguageChoice::German);
        assert!(old.confirm_recycling);
    }

    #[test]
    fn empty_prompt_means_default() {
        let mut settings = Settings::default();
        assert!(settings.prompt().contains("{path}"));
        settings.prompt = "  \n".to_owned();
        assert_eq!(settings.prompt(), text::default_prompt());
        settings.prompt = "x".to_owned();
        assert_eq!(settings.prompt(), "x");
    }
}
