//! The window. Shows either the start page or the analysis of a drive or folder.

use std::path::PathBuf;

use eframe::egui;
use eframe::egui_wgpu::wgpu::Device;

use crate::analysis::Analysis;
use crate::render::SceneRenderer;
use crate::start::Start;
use crate::style;

pub struct App {
    /// `None` in tests, which do not draw.
    device: Option<Device>,
    page: Page,
}

enum Page {
    Start(Start),
    Analysis(Box<Analysis>),
}

impl App {
    /// Skips the start page if `root` is given.
    pub fn new(cc: &eframe::CreationContext<'_>, root: Option<PathBuf>) -> Result<App, String> {
        let state = cc.wgpu_render_state.as_ref().ok_or("no graphics device")?;
        SceneRenderer::install(state);
        Ok(App::with_context(
            &cc.egui_ctx,
            Some(state.device.clone()),
            root,
        ))
    }

    /// Everything except for the graphics card.
    fn with_context(ctx: &egui::Context, device: Option<Device>, root: Option<PathBuf>) -> App {
        style::apply(ctx);
        App {
            page: match root {
                Some(root) => Page::Analysis(Box::new(Analysis::new(ctx, device.clone(), root))),
                None => Page::Start(Start::new(ctx)),
            },
            device,
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) {
        let next = match &mut self.page {
            Page::Start(start) => start.show(ui, window).map(|root| {
                Page::Analysis(Box::new(Analysis::new(ui.ctx(), self.device.clone(), root)))
            }),
            Page::Analysis(analysis) => {
                analysis.show(ui).then(|| Page::Start(Start::new(ui.ctx())))
            }
        };
        if let Some(page) = next {
            self.page = page;
            ui.ctx().request_repaint();
        }
    }
}

impl eframe::App for App {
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
        let mut app = App::with_context(&ctx, None, None);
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
}
