//! The first page: which drive or folder to look at.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, vec2};
use winanalyzer_core::{Drive, drives, read_drive};

use crate::style::{HOVERED, LINE, outlined};
use crate::text;

const WIDTH: f32 = 560.0;

pub struct Start {
    drives: Vec<Row>,
    /// The folder dialog while it is open.
    dialog: Option<Receiver<Option<PathBuf>>>,
}

struct Row {
    path: PathBuf,
    drive: State,
    /// Reading a drive can take long, so each has a thread of its own. This way, one that does
    /// not answer does not hold up the others.
    incoming: Receiver<Option<Drive>>,
}

enum State {
    Loading,
    Ready(Drive),
    Unreadable,
}

impl Start {
    pub fn new(ctx: &egui::Context) -> Start {
        let row = |path: PathBuf| Row {
            incoming: {
                let path = path.clone();
                in_background(ctx, move || read_drive(&path))
            },
            path,
            drive: State::Loading,
        };
        Start {
            drives: drives().into_iter().map(row).collect(),
            dialog: None,
        }
    }

    /// Returns what the user has chosen. Sets `settings` to open the settings.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        window: Option<&eframe::Frame>,
        settings: &mut bool,
    ) -> Option<PathBuf> {
        for row in &mut self.drives {
            if let Ok(drive) = row.incoming.try_recv() {
                row.drive = drive.map_or(State::Unreadable, State::Ready);
            }
        }
        let mut chosen = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(24.0))
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.spacing_mut().button_padding = vec2(13.0, 7.0);
                    *settings |= ui.add(outlined(text::settings())).clicked();
                });
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space((ui.available_height() * 0.16).min(120.0));
                    let margin = ((ui.available_width() - WIDTH) / 2.0).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(margin);
                        ui.vertical(|ui| {
                            ui.set_width(WIDTH);
                            chosen = self.choices(ui, window);
                        });
                    });
                });
            });
        chosen.or_else(|| self.dialog_result())
    }

    fn choices(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) -> Option<PathBuf> {
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text::choose()).size(26.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().button_padding = vec2(16.0, 9.0);
                let button = ui.add_enabled(self.dialog.is_none(), outlined(text::choose_folder()));
                if button.clicked() {
                    let mut dialog = rfd::FileDialog::new();
                    if let Some(window) = window {
                        // Keeps the dialog in front, and the window from being closed under it.
                        dialog = dialog.set_parent(window);
                    }
                    self.dialog = Some(in_background(ui.ctx(), || dialog.pick_folder()));
                }
            });
        });
        ui.add_space(24.0);
        for row in &self.drives {
            if drive_row(ui, row).clicked() {
                chosen = Some(row.path.clone());
            }
        }
        chosen
    }

    fn dialog_result(&mut self) -> Option<PathBuf> {
        match self.dialog.as_ref()?.try_recv() {
            Ok(folder) => {
                self.dialog = None;
                folder
            }
            Err(TryRecvError::Disconnected) => {
                self.dialog = None;
                None
            }
            Err(TryRecvError::Empty) => None,
        }
    }
}

fn in_background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        // Nobody listens any more if the page was left in the meantime.
        let _ = sender.send(work());
        ctx.request_repaint();
    });
    receiver
}

/// All lines are there from the start, so nothing moves under the pointer.
fn drive_row(ui: &mut egui::Ui, row: &Row) -> egui::Response {
    let readable = !matches!(row.drive, State::Unreadable);
    let sense = if readable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 74.0), sense);
    let letter = row.path.display().to_string();
    let letter = letter.trim_end_matches('\\');
    let (name, usage, share) = match &row.drive {
        State::Loading => (letter.to_owned(), text::reading().to_owned(), None),
        State::Unreadable => (letter.to_owned(), text::unreadable_drive().to_owned(), None),
        State::Ready(drive) => {
            let used = drive.total.saturating_sub(drive.free);
            (
                format!("{letter}  {}", drive.label).trim_end().to_owned(),
                text::drive_usage(used, drive.total, drive.free),
                Some(used as f32 / drive.total.max(1) as f32),
            )
        }
    };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, readable, format!("{name}, {usage}"))
    });
    if !readable {
        paint_drive(ui, rect, &name, &usage, None);
        return response;
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, HOVERED);
    }
    paint_drive(ui, rect, &name, &usage, share);
    response
}

fn paint_drive(ui: &egui::Ui, rect: Rect, name: &str, usage: &str, share: Option<f32>) {
    let inner = rect.shrink2(vec2(12.0, 12.0));
    let painter = ui.painter();
    let usage = painter.text(
        inner.right_top() + vec2(0.0, 3.0),
        Align2::RIGHT_TOP,
        usage,
        FontId::proportional(15.0),
        Color32::WHITE,
    );
    let mut name = egui::text::LayoutJob::simple_singleline(
        name.to_owned(),
        FontId::proportional(19.0),
        Color32::WHITE,
    );
    name.wrap = egui::text::TextWrapping::truncate_at_width(usage.min.x - inner.min.x - 12.0);
    painter.galley(inner.min, painter.layout_job(name), Color32::WHITE);
    if let Some(share) = share {
        let bar = Rect::from_min_max(egui::pos2(inner.min.x, inner.max.y - 8.0), inner.max);
        painter.rect_filled(bar, 0.0, LINE.gamma_multiply(0.5));
        let filled = Rect::from_min_size(bar.min, vec2(bar.width() * share, bar.height()));
        painter.rect_filled(filled, 0.0, Color32::WHITE);
    }
}
