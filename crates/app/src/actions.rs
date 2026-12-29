//! What can be done with the selected file or folder.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, vec2};
use winanalyzer_core::{Risk, Survey};

use crate::ask::Assistant;
use crate::shell;
use crate::style::{self, modal, outlined};
use crate::text;
use crate::worker::Detail;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Show,
    Recycle,
    Delete,
    Ask,
}

/// Why nothing can be deleted at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    Scanning,
    Busy,
    Root,
    Protected,
}

impl Obstacle {
    pub fn find(detail: &Detail, scanning: bool, busy: bool) -> Option<Obstacle> {
        if busy {
            Some(Obstacle::Busy)
        } else if detail.risk == Some(Risk::Protected) {
            Some(Obstacle::Protected)
        } else if detail.is_root {
            Some(Obstacle::Root)
        } else {
            scanning.then_some(Obstacle::Scanning)
        }
    }
}

/// Shows the selection with a button for each action. Returns the one that was clicked.
pub fn panel(
    ui: &mut egui::Ui,
    detail: Option<&Detail>,
    obstacle: Option<Obstacle>,
    assistant: Assistant,
) -> Option<Action> {
    let mut clicked = None;
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    let detail = detail?;
    let name = if detail.is_root {
        shell::plain(&detail.path).to_string_lossy().into_owned()
    } else {
        detail.name.clone()
    };
    ui.add(egui::Label::new(egui::RichText::new(name).size(17.0)).truncate())
        .on_hover_text(shell::plain(&detail.path).to_string_lossy());
    ui.label(summary(detail.bytes, detail.is_dir.then_some(detail.files)));
    ui.add_space(4.0);

    let half = (ui.available_width() - 8.0) / 2.0;
    let mut button = |ui: &mut egui::Ui, label: &str, width: f32, action, enabled: bool| {
        let button = outlined(label).min_size(vec2(width, 32.0));
        let response = ui.add_enabled(enabled, button);
        if response.clicked() {
            clicked = Some(action);
        }
        if let Some(obstacle) = obstacle.filter(|_| !enabled) {
            response.on_disabled_hover_text(text::obstacle(obstacle));
        }
    };
    ui.horizontal(|ui| {
        button(ui, text::open(), half, Action::Open, true);
        button(ui, text::in_explorer(), half, Action::Show, true);
    });
    ui.horizontal(|ui| {
        let free = obstacle.is_none();
        button(ui, text::recycle(), half, Action::Recycle, free);
        button(ui, text::delete(), half, Action::Delete, free);
    });
    let ask = text::ask(assistant.name());
    button(ui, &ask, half * 2.0 + 8.0, Action::Ask, true);
    clicked
}

fn summary(bytes: u64, files: Option<u64>) -> String {
    let size = text::size(bytes);
    files.map_or(size.clone(), |n| format!("{size}, {}", text::files(n)))
}

/// How long a new question does not accept a yes.
const DELAY: Duration = Duration::from_millis(500);

/// A question that has to be answered before something happens.
#[derive(Clone, Debug)]
pub struct Dialog {
    pub about: About,
    /// Exactly this is acted upon, whatever gets selected in the meantime.
    pub detail: Detail,
    /// What is there right now. Not needed to open something.
    pub survey: Option<Survey>,
    pub understood: bool,
    /// Set when it appears.
    shown_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// Starting a program.
    Run,
    Recycle,
    Delete,
}

impl Dialog {
    pub fn new(about: About, detail: Detail, survey: Option<Survey>) -> Dialog {
        Dialog {
            about,
            detail,
            survey,
            understood: false,
            shown_at: None,
        }
    }

    /// Whether everything can be read and seems to be as the scan has found it.
    pub fn is_as_expected(&self) -> bool {
        let old = &self.detail;
        old.risk.is_none()
            && self.survey.as_ref().is_some_and(|new| {
                new.is_dir == old.is_dir
                    && new.unreadable == 0
                    && if new.is_dir {
                        (new.files, new.bytes) == (old.files, old.bytes)
                    } else {
                        // Links have neither size nor time.
                        new.modified
                            .is_none_or(|time| (new.bytes, time) == (old.logical, old.modified))
                    }
            })
    }

    /// Returns the answer once there is one.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let response = modal("question", 520.0).show(ctx, |ui| {
            let (title, confirm) = match self.about {
                About::Run => (text::run_title(), text::run()),
                About::Recycle => (text::recycle_title(), text::recycle()),
                About::Delete => (text::delete_title(), text::delete()),
            };
            ui.label(egui::RichText::new(title).size(22.0));
            ui.add_space(10.0);
            // The full path, however long it is. This is what counts.
            let path = shell::plain(&self.detail.path)
                .to_string_lossy()
                .into_owned();
            let path = style::revealed(ui.ctx(), &path);
            egui::Frame::new()
                .stroke(egui::Stroke::new(1.0, style::LINE))
                .corner_radius(4.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(path).wrap_mode(egui::TextWrapMode::Wrap));
                    ui.label(match &self.survey {
                        Some(s) if s.is_dir => summary(s.bytes, Some(s.files)),
                        Some(s) => summary(s.bytes, None),
                        None => summary(self.detail.bytes, None),
                    });
                });
            ui.add_space(8.0);
            if self.about == About::Run {
                ui.label(text::run_warning());
            } else {
                if let Some(survey) = &self.survey {
                    if survey.unreadable > 0 {
                        ui.label(text::contains_unreadable(survey.unreadable));
                    }
                    if survey.is_dir && survey.files != self.detail.files {
                        ui.label(text::differs_from_scan(self.detail.files));
                    }
                }
                match self.detail.risk {
                    Some(Risk::Program) => drop(ui.label(text::is_program())),
                    Some(Risk::Cloud) => drop(ui.label(text::is_in_cloud())),
                    Some(Risk::Protected) | None => {}
                }
            }
            if self.about == About::Delete {
                ui.label(text::cannot_be_undone());
                ui.add_space(4.0);
                ui.checkbox(&mut self.understood, text::understood());
            }
            ui.add_space(14.0);
            let mut answer = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding = vec2(16.0, 8.0);
                if ui.add(outlined(text::cancel())).clicked() {
                    answer = Some(false);
                }
                // A click that was meant for what was there before must not confirm anything.
                let shown_at = *self.shown_at.get_or_insert_with(Instant::now);
                let settled = shown_at.elapsed() >= DELAY;
                if !settled {
                    ui.ctx().request_repaint_after(DELAY);
                }
                let allowed = settled && (self.about != About::Delete || self.understood);
                let button = outlined(confirm).fill(if allowed {
                    style::ACTIVE
                } else {
                    Color32::BLACK
                });
                if ui.add_enabled(allowed, button).clicked() {
                    answer = Some(true);
                }
            });
            answer
        });
        if response.should_close() {
            return Some(false);
        }
        response.inner
    }
}
