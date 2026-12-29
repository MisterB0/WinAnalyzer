//! The first page: which drive or folder to look at.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{self, Align2, Color32, FontId, Sense, vec2};
use winanalyzer_core::{Drive, drives};

use crate::style::{HOVERED, LINE, outlined};
use crate::text;

const WIDTH: f32 = 560.0;

pub struct Start {
    drives: Option<Vec<Drive>>,
    /// Reading the drives can take seconds, so it happens elsewhere.
    incoming: Receiver<Vec<Drive>>,
    /// The folder dialog while it is open.
    dialog: Option<Receiver<Option<PathBuf>>>,
}

impl Start {
    pub fn new(ctx: &egui::Context) -> Start {
        Start {
            drives: None,
            incoming: in_background(ctx, drives),
            dialog: None,
        }
    }

    /// Returns what the user has chosen.
    pub fn show(&mut self, ui: &mut egui::Ui, window: Option<&eframe::Frame>) -> Option<PathBuf> {
        if let Ok(drives) = self.incoming.try_recv() {
            self.drives = Some(drives);
        }
        let mut chosen = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(24.0))
            .show(ui, |ui| {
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
        // Beside the headline, the button stays where it is when the drives appear.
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
        match &self.drives {
            None => {
                ui.label(text::looking_for_drives());
            }
            Some(drives) if drives.is_empty() => {
                ui.label(text::no_drives());
            }
            Some(drives) => {
                for drive in drives {
                    if drive_row(ui, drive).clicked() {
                        chosen = Some(drive.path.clone());
                    }
                }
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

fn drive_row(ui: &mut egui::Ui, drive: &Drive) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 74.0), Sense::click());
    let letter = drive.path.display().to_string();
    let letter = letter.trim_end_matches('\\');
    let name = if drive.label.is_empty() {
        letter.to_owned()
    } else {
        format!("{letter}  {}", drive.label)
    };
    let used = drive.total.saturating_sub(drive.free);
    let usage = text::drive_usage(used, drive.total, drive.free);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {usage}"))
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, HOVERED);
    }
    let inner = rect.shrink2(vec2(12.0, 12.0));
    let text = |at, align, text: &str, size| {
        ui.painter()
            .text(at, align, text, FontId::proportional(size), Color32::WHITE);
    };
    text(inner.left_top(), Align2::LEFT_TOP, &name, 19.0);
    text(
        inner.right_top() + vec2(0.0, 3.0),
        Align2::RIGHT_TOP,
        &usage,
        15.0,
    );
    let bar = egui::Rect::from_min_max(egui::pos2(inner.min.x, inner.max.y - 8.0), inner.max);
    ui.painter().rect_filled(bar, 0.0, LINE.gamma_multiply(0.5));
    let share = used as f32 / drive.total.max(1) as f32;
    let filled = egui::Rect::from_min_size(bar.min, vec2(bar.width() * share, bar.height()));
    ui.painter().rect_filled(filled, 0.0, Color32::WHITE);
    response
}
