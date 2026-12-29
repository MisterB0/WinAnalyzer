//! The window. Shows either the start page or the analysis of a drive or folder.

use std::path::PathBuf;

use eframe::egui;
use eframe::egui_wgpu::wgpu::Device;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::analysis::{Analysis, Next};
use crate::render::SceneRenderer;
use crate::settings::{self, LanguageChoice, Settings};
use crate::start::Start;
use crate::{style, text};

pub struct App {
    /// `None` in tests, which do not draw.
    device: Option<Device>,
    page: Page,
    settings: Settings,
    settings_are_open: bool,
    /// A temporary language and the one from the settings.
    saved_language: Option<(LanguageChoice, LanguageChoice)>,
}

enum Page {
    Start(Start),
    Analysis(Box<Analysis>),
}

impl App {
    /// Skips the start page if `root` is given.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        root: Option<PathBuf>,
        language: Option<LanguageChoice>,
    ) -> Result<App, String> {
        let mut settings: Settings = cc
            .storage
            .and_then(|s| eframe::get_value(s, Settings::KEY))
            .unwrap_or_default();
        // Asked for on the command line, so only for now.
        let saved_language = language.map(|now| {
            let saved = settings.language;
            settings.language = now;
            (now, saved)
        });
        let state = cc.wgpu_render_state.as_ref().ok_or("no graphics device")?;
        SceneRenderer::install(state);
        let mut app = App::with_context(&cc.egui_ctx, Some(state.device.clone()), root, settings);
        app.saved_language = saved_language;
        Ok(app)
    }

    /// Everything except for the graphics card.
    fn with_context(
        ctx: &egui::Context,
        device: Option<Device>,
        root: Option<PathBuf>,
        settings: Settings,
    ) -> App {
        style::apply(ctx);
        text::set_language(settings.language());
        App {
            page: match root {
                Some(root) => Page::Analysis(Box::new(Analysis::new(
                    ctx,
                    device.clone(),
                    root,
                    &settings,
                ))),
                None => Page::Start(Start::new(ctx)),
            },
            device,
            settings,
            settings_are_open: false,
            saved_language: None,
        }
    }

    fn settings_to_save(&self) -> Settings {
        let mut settings = self.settings.clone();
        if let Some((now, saved)) = self.saved_language
            && settings.language == now
        {
            settings.language = saved;
        }
        settings
    }

    fn show(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) {
        if self.settings_are_open
            && let Page::Analysis(analysis) = &mut self.page
        {
            analysis.block_keys();
        }
        let next = match &mut self.page {
            Page::Start(start) => start
                .show(ui, window, &mut self.settings_are_open)
                .map(|root| {
                    Page::Analysis(Box::new(Analysis::new(
                        ui.ctx(),
                        self.device.clone(),
                        root,
                        &self.settings,
                    )))
                }),
            Page::Analysis(analysis) => match analysis.show(ui, window.map_or(0, handle)) {
                Next::Stay => None,
                Next::Leave => Some(Page::Start(Start::new(ui.ctx()))),
                Next::Settings => {
                    self.settings_are_open = true;
                    None
                }
            },
        };
        if self.settings_are_open {
            let before = self.settings.clone();
            self.settings_are_open = !settings::show(ui.ctx(), &mut self.settings);
            if self.settings != before {
                text::set_language(self.settings.language());
                if let Page::Analysis(analysis) = &mut self.page {
                    analysis.apply(&self.settings);
                }
                ui.ctx().request_repaint();
            }
        }
        if let Some(page) = next {
            self.page = page;
            ui.ctx().request_repaint();
        }
    }
}

/// The window as Windows knows it, 0 if there is none.
fn handle(window: &eframe::Frame) -> isize {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, Settings::KEY, &self.settings_to_save());
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.show(ui, Some(frame));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, PointerButton, Pos2, Rect, pos2, vec2};
    use std::time::{Duration, Instant};

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.show(ui, None));
        output.textures_delta.clear();
    }

    fn click(app: &mut App, ctx: &egui::Context, at: Pos2) {
        frame(app, ctx, vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let event = Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(app, ctx, vec![event]);
        }
    }

    #[test]
    fn choosing_a_drive_and_going_back() {
        let ctx = egui::Context::default();
        let mut app = App::with_context(&ctx, None, None, Settings::default());
        let deadline = Instant::now() + Duration::from_secs(10);
        // The first drive is in the middle of the page, below the headline.
        while matches!(app.page, Page::Start(_)) {
            assert!(Instant::now() < deadline, "no drive to click on");
            std::thread::sleep(Duration::from_millis(20));
            click(&mut app, &ctx, pos2(640.0, 250.0));
        }
        frame(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, pos2(40.0, 24.0));
        while matches!(app.page, Page::Analysis(_)) {
            assert!(Instant::now() < deadline, "cannot go back");
            std::thread::sleep(Duration::from_millis(20));
            click(&mut app, &ctx, pos2(40.0, 24.0));
        }
    }

    #[test]
    fn language_changes_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let root = Some(folder.path().to_owned());
        let german = Settings {
            language: LanguageChoice::German,
            ..Settings::default()
        };
        let mut app = App::with_context(&ctx, None, root, german);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(text::settings(), "Einstellungen");
        app.settings_are_open = true;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        // The buttons for the language are in the first line of the page.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut x = 500.0;
        while app.settings.language != LanguageChoice::English {
            assert!(Instant::now() < deadline && x < 1000.0, "button not found");
            for y in (90..330).step_by(16) {
                if app.settings.language != LanguageChoice::English && app.settings_are_open {
                    click(&mut app, &ctx, pos2(x, y as f32));
                }
            }
            app.settings_are_open = true;
            x += 40.0;
        }
        assert_eq!(text::settings(), "Settings");
        // A choice in the settings lasts, a language from the command line does not.
        app.saved_language = Some((LanguageChoice::German, LanguageChoice::Windows));
        assert_eq!(app.settings_to_save().language, LanguageChoice::English);
        app.settings.language = LanguageChoice::German;
        assert_eq!(app.settings_to_save().language, LanguageChoice::Windows);
    }
}
