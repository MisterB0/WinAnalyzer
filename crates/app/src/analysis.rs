//! One drive or folder: scene, labels, side panel and everything the mouse does.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use eframe::egui_wgpu::{self, wgpu::Device};
use winanalyzer_core::{
    Deletion, FileType, LabelText, NodeId, PointKey, Scene, SceneBox, Survey, Tree, View, survey,
};

use crate::actions::{self, About, Action, Dialog, Obstacle};
use crate::anim::{Animation, Disc, Motion, is_other_world};
use crate::ask;
use crate::camera::{Camera, Plane, Pose};
use crate::cull::Window;
use crate::quality::Quality;
use crate::render::{Frame, Geometry, ScenePaint, color};
use crate::settings::Settings;
use crate::shell;
use crate::style::{self, ACTIVE, HOVERED, LINE, choice, outlined};
use crate::text;
use crate::worker::{Arrangement, Detail, Found, Hover, Info, Purpose, Row, State, Worker};

const LABEL: Color32 = Color32::from_black_alpha(200);

/// Space at the edges of the canvas that text and buttons need.
const TOP: f64 = 130.0;
const BOTTOM: f64 = 70.0;
const MARGIN: f32 = 22.0;

/// Where new points wait while scanning.
fn disc(view: View, flat: bool) -> Disc {
    let above = Disc {
        upright: false,
        height: 0.5,
        inner: 0.18,
        outer: 0.42,
    };
    match (view, flat) {
        // Around the scene instead of above it, where it would hide it from the top.
        (View::Boxes, true) => Disc {
            height: 0.0,
            inner: 0.8,
            outer: 0.92,
            ..above
        },
        (View::Cloud, true) => Disc {
            upright: true,
            inner: 0.75,
            outer: 0.85,
            ..above
        },
        (_, false) if view != View::Tree => above,
        // The tree grows out of the ground.
        _ => Disc {
            height: -0.52,
            inner: 0.12,
            outer: 0.45,
            ..above
        },
    }
}

/// From where a view is looked at.
fn pose(view: View, flat: bool) -> Pose {
    let front = |yaw, pitch| Pose {
        yaw,
        pitch,
        ..if flat { Pose::FLAT } else { Pose::SOLID }
    };
    match (view, flat) {
        (View::Boxes, false) => Pose::SOLID,
        (View::Boxes, true) => Pose::FLAT,
        (_, true) => front(0.0, 0.0),
        (View::Cloud, false) => front(0.55, 0.28),
        (View::Tree, false) => front(0.5, 0.16),
    }
}

pub struct Analysis {
    root: PathBuf,
    worker: Worker,
    info: Option<Info>,
    device: Option<Device>,
    animation: Arc<Animation>,
    geometry: Option<Arc<Geometry>>,
    /// The next scene while it is being prepared, and what comes after it.
    staging: Option<(Plan, Receiver<Staged>)>,
    waiting: Option<(Arc<Scene>, bool)>,
    last_pick: f64,
    camera: Camera,
    view: View,
    flat: bool,
    quality: Quality,
    /// The last frame was part of a movement and asked for the next one.
    was_moving: bool,
    /// The user is dragging or zooming.
    interacting: bool,
    highlight: Option<FileType>,
    hover: Option<PointKey>,
    hover_text: Option<Hover>,
    search: String,
    found: Option<Found>,
    /// The file last clicked in a list. Marked in the scene.
    selected: Option<NodeId>,
    /// State at the end of the last frame. Both use up the Esc key themselves.
    search_had_focus: bool,
    search_has_focus: bool,
    menu_was_open: bool,
    /// What the context menu of the scene is about.
    menu_node: NodeId,
    settings: Settings,
    /// About the selection, or about the opened folder without one.
    detail: Option<Detail>,
    asked_detail: Option<NodeId>,
    dialog: Option<Dialog>,
    /// A fresh look at what the user wants to delete.
    checking: Option<(Detail, About, Receiver<Option<Survey>>)>,
    /// What is being deleted in the background, and by which scan it was found.
    deleting: Option<(Detail, u64, Receiver<Outcome>)>,
    /// Counts the scans. Ids of files are only valid for one of them.
    scan_number: u64,
    deleting_permanently: bool,
    /// Nothing can be deleted until then. After a deletion the buttons are about something
    /// else, which a second click must not hit.
    rest_until: f64,
    /// Reports of what happened, and until when they are shown.
    message: Option<(&'static str, f64)>,
    messages: (Sender<&'static str>, Receiver<&'static str>),
    next: Next,
    window: isize,
    /// Requested folder whose scene has not arrived yet.
    pending: Option<NodeId>,
    /// Whether the camera should go to the opened folder once its scene arrives.
    follow: bool,
    /// The user moved the camera, so it no longer follows the scan.
    moved: bool,
    /// Point the camera at the opened folder as soon as the canvas size is known.
    reframe: bool,
    /// Skip the camera movement of the next reframing.
    snap: bool,
    animate: bool,
    started: Instant,
    last_frame: f64,
}

impl Analysis {
    /// Without a device, nothing is drawn.
    pub fn new(
        ctx: &egui::Context,
        device: Option<Device>,
        root: PathBuf,
        settings: &Settings,
    ) -> Analysis {
        let first = Arrangement {
            view: settings.view(),
            flat: settings.flat,
            budget: Quality::new(settings.points()).budget(),
        };
        Analysis {
            worker: start_worker(ctx, &root, first),
            root,
            info: None,
            device,
            animation: Arc::new(Animation::new()),
            geometry: None,
            staging: None,
            waiting: None,
            last_pick: 0.0,
            camera: Camera::new(Pose::SOLID),
            view: first.view,
            flat: first.flat,
            quality: Quality::new(settings.points()),
            was_moving: false,
            interacting: false,
            highlight: None,
            hover: None,
            hover_text: None,
            search: String::new(),
            found: None,
            selected: None,
            search_had_focus: false,
            search_has_focus: false,
            menu_was_open: false,
            menu_node: Tree::ROOT,
            settings: settings.clone(),
            detail: None,
            asked_detail: None,
            dialog: None,
            checking: None,
            deleting: None,
            scan_number: 0,
            deleting_permanently: false,
            rest_until: 0.0,
            message: None,
            messages: mpsc::channel(),
            next: Next::Stay,
            window: 0,
            pending: None,
            follow: true,
            moved: false,
            reframe: false,
            snap: false,
            animate: settings.animate(),
            started: Instant::now(),
            last_frame: 0.0,
        }
    }

    /// Takes over changed settings. The view only counts for the next start.
    pub fn apply(&mut self, settings: &Settings) {
        if settings.points != self.settings.points {
            self.quality = Quality::new(settings.points());
            self.worker.arrange(self.arrangement());
        }
        self.animate = settings.animate();
        self.settings = settings.clone();
        // The language might have changed.
        self.worker.refresh();
        self.asked_detail = None;
    }

    fn scanning(&self) -> bool {
        self.info
            .as_ref()
            .is_none_or(|i| i.state == State::Scanning)
    }

    fn receive(&mut self, ctx: &egui::Context, now: f64) {
        let update = self.worker.take();
        let was_scanning = self.scanning();
        if let Some(info) = update.info {
            self.info = Some(info);
        }
        if update.hover.is_some() {
            self.hover_text = update.hover;
        }
        // Ignore answers to what was typed before.
        if let Some(found) = update.found.filter(|f| f.text == self.search.trim()) {
            self.found = Some(found);
        }
        let rows = self.info.iter().flat_map(|i| &i.rows);
        let rows = rows.chain(self.found.iter().flat_map(|f| &f.rows));
        let path = update.detail.iter().filter_map(|d| d.path.to_str());
        style::add_fonts(ctx, rows.map(|r| r.name.as_str()).chain(path));
        if let Some(detail) = update.detail.filter(|d| Some(d.node) == self.asked_detail) {
            self.detail = Some(detail);
        }
        for (purpose, detail) in update.paths {
            match purpose {
                Purpose::Copy => {
                    ctx.copy_text(shell::plain(&detail.path).to_string_lossy().into_owned());
                }
                Purpose::Open => self.open_file(ctx, detail),
                // Nothing helpful could be said if Explorer itself does not start.
                Purpose::Show => drop(shell::show_in_explorer(&detail.path)),
            }
        }
        if let Some(scene) = update.scene {
            let ended = was_scanning && !self.scanning();
            let missed = self.waiting.take().is_some_and(|(_, ended)| ended);
            self.waiting = Some((scene, ended || missed));
        }
        self.advance_staging(ctx, now);
    }

    /// Prepares the next scene in the background and shows it when it is ready.
    fn advance_staging(&mut self, ctx: &egui::Context, now: f64) {
        if let Some((_, receiver)) = &self.staging {
            match receiver.try_recv() {
                Ok(staged) => {
                    let (plan, _) = self.staging.take().expect("checked above");
                    self.show_staged(&plan, staged);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.staging = None,
            }
        }
        let Some((scene, ended)) = self.waiting.take() else {
            return;
        };
        let plan = self.plan(scene, ended);
        let (sender, receiver) = mpsc::channel();
        let job = (
            plan.clone(),
            Arc::clone(&self.animation),
            self.device.clone(),
        );
        let ctx = ctx.clone();
        thread::spawn(move || {
            let (plan, animation, device) = job;
            // Nobody listens any more after a rescan or on the way back to the start page.
            let _ = sender.send(stage(&plan, &animation, device.as_ref(), now));
            ctx.request_repaint();
        });
        self.staging = Some((plan, receiver));
    }

    /// Decides how to get from the current scene to the next one.
    fn plan(&self, scene: Arc<Scene>, ended: bool) -> Plan {
        let old = self.animation.scene();
        let scanning = self.scanning();
        let first = old.is_none();
        let same_folder = old.is_some_and(|old| old.focus == scene.focus);
        let turned = old.is_some_and(|old| (old.view, old.flat) != (scene.view, scene.flat));
        let rising = scene.view == View::Tree;
        let still = Motion {
            duration: 0.0,
            spread: 0.0,
            rising,
            source: None,
        };
        let motion = match (self.animate, scanning && (first || same_folder)) {
            (false, _) => still,
            _ if turned => Motion {
                duration: 1.1,
                spread: if rising { 0.8 } else { 0.4 },
                ..still
            },
            (true, true) => Motion {
                // Longer than the time between two scenes, so that nothing comes to a halt.
                duration: 1.4,
                spread: 1.0,
                source: Some(disc(scene.view, scene.flat)),
                ..still
            },
            (true, false) => Motion {
                duration: 0.8,
                spread: 0.3,
                rising: false,
                ..still
            },
        };
        Plan {
            // The tree starts as a bare trunk and gets larger with every folder found.
            growing: scanning && same_folder && rising,
            scene,
            motion,
            first,
            same_folder,
            turned,
            ended,
        }
    }

    fn show_staged(&mut self, plan: &Plan, staged: Staged) {
        let scene = &plan.scene;
        if self.pending == Some(scene.focus) {
            self.pending = None;
        }
        if let Some(old) = self.animation.scene() {
            let (from, to) = ((old.center, old.size), (scene.center, scene.size));
            if is_other_world(old, scene) {
                self.camera.rebase(from, to);
            } else if plan.same_folder {
                // A scan moves the opened folder around as it finds out about the sizes.
                self.camera.follow(from, to);
            }
        }
        self.animation = staged.animation;
        self.geometry = staged.geometry;
        if plan.turned || plan.first {
            self.camera.turn_to(pose(scene.view, scene.flat));
            self.moved = false;
        }
        if plan.turned
            || plan.first
            || (self.follow && !plan.same_folder)
            || ((plan.growing || plan.ended) && !self.moved)
        {
            self.reframe = true;
            self.snap |= plan.first;
        }
    }

    fn open(&mut self, dir: NodeId, follow: bool) {
        let is_open = self.animation.scene().is_some_and(|s| s.focus == dir);
        // Also sent for the current folder: another one may already be on its way.
        self.worker.open(dir);
        self.selected = None;
        self.pending = (!is_open).then_some(dir);
        self.follow = follow;
        if follow {
            self.moved = false;
            self.reframe |= is_open;
        }
    }

    /// The opened folder and the one around it.
    fn focus_box(&self) -> Option<(&SceneBox, Option<&SceneBox>)> {
        let scene = self.animation.scene()?;
        let focus = scene.boxes.iter().find(|b| b.dir == scene.focus)?;
        let parent = scene.boxes.iter().find(|b| Some(b.dir) == focus.parent);
        Some((focus, parent))
    }

    fn frame_folder(&mut self) {
        let Some((focus, _)) = self.focus_box() else {
            return;
        };
        let (mut center, mut half) = (focus.center, focus.half);
        let size = self.animation.scale;
        if self.scanning() && focus.parent.is_none() {
            // Leave room for the disc.
            match (self.view, self.flat) {
                (View::Tree, flat) => {
                    half[0] = half[0].max(size * 0.46);
                    if !flat {
                        half[2] = half[2].max(size * 0.46);
                    }
                }
                (View::Boxes, true) => {
                    half = [half[0].max(size * 0.95), half[1], half[2].max(size * 0.95)];
                }
                (View::Cloud, true) => {
                    half = [half[0].max(size * 0.87), half[1].max(size * 0.87), half[2]];
                }
                (_, false) => {
                    let above = size * 0.55 - half[1];
                    center[1] += above / 2.0;
                    half[1] += above / 2.0;
                }
            }
        }
        self.camera.frame(center, half, TOP, BOTTOM);
    }

    fn set_search(&mut self, text: String) {
        self.worker.search(text.trim());
        self.search = text;
        if self
            .found
            .as_ref()
            .is_some_and(|f| !self.search.trim().starts_with(&f.text))
        {
            self.found = None;
        }
    }

    /// Opens the folder of a line in a list and marks the file.
    fn open_row(&mut self, row: &Row) {
        if let Some(dir) = row.dir {
            self.open(dir, true);
        }
        self.selected = row.node.filter(|_| row.dir != row.node);
    }

    /// Asks for details whenever something else is selected.
    fn update_detail(&mut self) {
        let opened = self.animation.scene().map(|s| s.focus);
        let node = self.selected.or(self.pending).or(opened);
        if let Some(node) = node.filter(|&n| Some(n) != self.asked_detail) {
            self.asked_detail = Some(node);
            self.detail = None;
            self.worker.detail(node);
        }
    }

    /// What keeps the selection from being deleted.
    fn obstacle(&self, detail: &Detail, now: f64) -> Option<Obstacle> {
        let busy = self.is_busy() || now < self.rest_until;
        Obstacle::find(detail, self.scanning(), busy)
    }

    fn is_busy(&self) -> bool {
        self.checking.is_some() || self.deleting.is_some()
    }

    fn act(&mut self, ctx: &egui::Context, action: Action, now: f64) {
        let Some(detail) = self.detail.clone() else {
            return;
        };
        match action {
            Action::Open => self.open_file(ctx, detail),
            Action::Show => drop(shell::show_in_explorer(&detail.path)),
            Action::Recycle => self.check(ctx, detail, About::Recycle, now),
            Action::Delete => self.check(ctx, detail, About::Delete, now),
            Action::Ask => {
                let path = shell::plain(&detail.path);
                let prompt = ask::prompt(
                    self.settings.prompt(),
                    &path.to_string_lossy(),
                    detail.bytes,
                );
                let has_app = winanalyzer_core::opens_links("claude");
                let question = ask::question(self.settings.assistant, &prompt, has_app);
                if let Some(text) = question.copy {
                    ctx.copy_text(text);
                    self.message = Some((text::question_copied(), now + 8.0));
                }
                self.launch(ctx, move || winanalyzer_core::open_link(&question.link));
            }
        }
    }

    /// Programs only start after a question.
    fn open_file(&mut self, ctx: &egui::Context, detail: Detail) {
        if !detail.is_dir && winanalyzer_core::is_dangerous(&detail.name) {
            self.dialog = Some(Dialog::new(About::Run, detail, None));
        } else {
            self.launch_file(ctx, detail);
        }
    }

    fn launch_file(&self, ctx: &egui::Context, detail: Detail) {
        self.launch(ctx, move || {
            // Showing it is the next best thing if Windows does not know what to do with it.
            winanalyzer_core::open_path(&detail.path)
                || shell::show_in_explorer(&detail.path).is_ok()
        });
    }

    /// Opens something outside of the app. Programs can take a while to react.
    fn launch(&self, ctx: &egui::Context, open: impl FnOnce() -> bool + Send + 'static) {
        let (sender, ctx) = (self.messages.0.clone(), ctx.clone());
        thread::spawn(move || {
            if !open() {
                let _ = sender.send(text::cannot_open());
                ctx.request_repaint();
            }
        });
    }

    /// First step of a deletion: find out what is there now. The scan can be hours old.
    fn check(&mut self, ctx: &egui::Context, detail: Detail, about: About, now: f64) {
        if self.obstacle(&detail, now).is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let (ctx, path) = (ctx.clone(), detail.path.clone());
        thread::spawn(move || {
            let _ = sender.send(survey(&path));
            ctx.request_repaint();
        });
        self.checking = Some((detail, about, receiver));
    }

    /// Second step: ask the user, with the numbers of right now.
    fn finish_checking(&mut self, ctx: &egui::Context, now: f64) {
        // One question after the other.
        let Some((_, _, receiver)) = self.checking.as_ref().filter(|_| self.dialog.is_none())
        else {
            return;
        };
        let survey = match receiver.try_recv() {
            Ok(survey) => survey,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let (detail, about, _) = self.checking.take().expect("checked above");
        let Some(survey) = survey else {
            self.message = Some((text::has_changed(), now + 10.0));
            return;
        };
        let dialog = Dialog::new(about, detail, Some(survey));
        // Without surprises, the user may have chosen not to be asked.
        if about == About::Recycle && !self.settings.confirm_recycling && dialog.is_as_expected() {
            self.delete(ctx, dialog, now);
        } else {
            self.dialog = Some(dialog);
        }
    }

    /// Last step. Looks once more, because the question may have been open for a long time.
    fn delete(&mut self, ctx: &egui::Context, dialog: Dialog, now: f64) {
        let Dialog {
            about,
            detail,
            survey: Some(expected),
            ..
        } = dialog
        else {
            return;
        };
        let allowed = match about {
            About::Run => false,
            About::Recycle => true,
            About::Delete => dialog.understood,
        };
        if !allowed || self.obstacle(&detail, now).is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let (window, ctx, path) = (self.window, ctx.clone(), detail.path.clone());
        thread::spawn(move || {
            let outcome = match survey(&path) {
                Some(found) if found.mark == expected.mark && found.is_dir == expected.is_dir => {
                    let permanently = about == About::Delete;
                    Outcome::Tried(winanalyzer_core::delete(&path, permanently, window))
                }
                _ => Outcome::Changed,
            };
            let _ = sender.send(outcome);
            ctx.request_repaint();
        });
        self.deleting = Some((detail, self.scan_number, receiver));
        self.deleting_permanently = about == About::Delete;
    }

    /// Reports what became of a deletion and takes what is gone out of the picture.
    fn finish_deleting(&mut self, now: f64) {
        let Some((_, _, receiver)) = &self.deleting else {
            return;
        };
        let outcome = match receiver.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Outcome::Tried(Deletion::Incomplete),
        };
        let (detail, scan_number, _) = self.deleting.take().expect("checked above");
        self.rest_until = now + 1.5;
        let message = match outcome {
            Outcome::Tried(Deletion::Done) => {
                // After another scan, the id belongs to something else.
                if scan_number == self.scan_number {
                    self.forget(&detail);
                }
                if self.deleting_permanently {
                    text::is_deleted()
                } else {
                    text::is_recycled()
                }
            }
            Outcome::Tried(Deletion::Incomplete) => text::not_deleted(),
            Outcome::Tried(Deletion::Refused) => text::obstacle(Obstacle::Protected),
            Outcome::Changed => text::has_changed(),
        };
        self.message = Some((message, now + 10.0));
    }

    /// Takes something out of the picture that no longer exists.
    fn forget(&mut self, detail: &Detail) {
        let focus = self.pending.or(self.animation.scene().map(|s| s.focus));
        if focus == Some(detail.node)
            && let Some(parent) = detail.parent
        {
            self.open(parent, true);
        }
        if self.selected == Some(detail.node) {
            self.selected = None;
        }
        self.worker.remove(detail.node);
        self.asked_detail = None;
    }

    fn show_dialog(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        match dialog.show(ctx) {
            None => self.dialog = Some(dialog),
            Some(false) => {}
            Some(true) if dialog.about == About::Run => self.launch_file(ctx, dialog.detail),
            Some(true) => self.delete(ctx, dialog, now),
        }
    }

    fn toggle_highlight(&mut self, t: FileType) {
        self.highlight = (self.highlight != Some(t)).then_some(t);
    }

    /// Whether there is a scene and no other one on its way.
    #[cfg(test)]
    fn is_settled(&self) -> bool {
        self.animation.scene().is_some() && self.staging.is_none() && self.waiting.is_none()
    }

    /// The camera follows once the new scene arrives.
    fn arrange(&mut self, view: View, flat: bool) {
        self.view = view;
        self.flat = flat;
        self.worker.arrange(self.arrangement());
    }

    fn arrangement(&self) -> Arrangement {
        Arrangement {
            view: self.view,
            flat: self.flat,
            budget: self.quality.budget(),
        }
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        self.worker = start_worker(ctx, &self.root, self.arrangement());
        self.info = None;
        self.animation = Arc::new(Animation::new());
        self.geometry = None;
        self.staging = None;
        self.waiting = None;
        self.detail = None;
        self.asked_detail = None;
        self.dialog = None;
        self.checking = None;
        self.scan_number += 1;
        self.hover = None;
        self.selected = None;
        self.set_search(String::new());
        self.hover = None;
        self.hover_text = None;
        self.pending = None;
        self.follow = true;
        self.moved = false;
    }

    fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response, origin: Pos2) {
        let drag = response.drag_delta();
        if drag != Vec2::ZERO {
            let (dx, dy) = (f64::from(drag.x), f64::from(drag.y));
            if self.flat || response.dragged_by(egui::PointerButton::Secondary) {
                self.camera.pan(dx, dy);
            } else {
                self.camera.rotate(dx, dy);
            }
            self.moved = true;
            self.interacting = true;
        }
        if let Some(pointer) = response.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = (-f64::from(scroll) * 0.004).exp() / f64::from(pinch);
            if factor != 1.0 {
                self.interacting = true;
                let at = pointer - origin;
                self.zoom(factor, [f64::from(at.x), f64::from(at.y)]);
            }
        }
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape)) && !self.menu_was_open;
        if escape && !self.search.is_empty() {
            self.set_search(String::new());
        } else if escape
            && !self.search_had_focus
            && let Some((focus, _)) = self.focus_box()
            && let Some(parent) = focus.parent
        {
            self.open(parent, true);
        }
    }

    /// Zooming in opens the folder under the pointer, zooming out closes it again.
    fn zoom(&mut self, factor: f64, at: [f64; 2]) {
        let Some((focus, parent)) = self.focus_box() else {
            return;
        };
        let extent = |b: &SceneBox| b.half.into_iter().fold(0.0, f64::max);
        let focus_size = extent(focus);
        // Beyond these limits there is nothing to see.
        let limits = [focus_size * 0.02, 400.0];
        let factor = factor.clamp(
            limits[0] / self.camera.goal.span,
            limits[1] / self.camera.goal.span,
        );
        let enough = self.camera.size[0].min(self.camera.size[1]);
        let radius = |b: &SceneBox| Some(extent(b) * self.camera.project(b.center)?.scale);
        let Some(scene) = self.animation.scene() else {
            return;
        };
        let children = || scene.boxes.iter().filter(|b| b.level == 1);
        // What the pointer is on, and the place in the scene that should stay under it.
        let (child, spot) = match scene.view {
            View::Boxes => {
                let spot = self.camera.spot(at, scene.center, Plane::Floor);
                let contains = |b: &&SceneBox| {
                    [0, 2]
                        .iter()
                        .all(|&i| (spot[i] - b.center[i]).abs() <= b.half[i])
                };
                (children().find(contains), spot)
            }
            View::Cloud => (None, self.camera.spot(at, scene.center, Plane::Facing)),
            View::Tree => {
                // Branches overlap on screen. Take the one whose middle is closest.
                let nearest = children()
                    .filter_map(|b| {
                        let p = self.camera.project(b.center)?;
                        let off = (p.x - at[0]).hypot(p.y - at[1]) / (extent(b) * p.scale);
                        (off < 1.0).then_some((off, b))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, b)| b);
                let anchor = nearest.unwrap_or(focus).center;
                (nearest, self.camera.spot(at, anchor, Plane::Facing))
            }
        };
        let next = if factor < 1.0 {
            child.filter(|b| radius(b).is_some_and(|r| r > enough * 0.42))
        } else {
            parent
                .filter(|_| scene.view != View::Cloud)
                .filter(|b| radius(b).is_some_and(|r| r < enough * 0.38))
        };
        let next = next.map(|b| b.dir);
        self.camera.zoom_to(factor, spot);
        self.moved = true;
        if let Some(dir) = next
            && self.pending.is_none()
        {
            self.open(dir, false);
        }
    }

    fn matrix(&self) -> [[f32; 4]; 4] {
        self.camera
            .matrix(self.animation.origin, self.animation.scale)
    }

    /// The point under the pointer that is closest to the viewer.
    fn pick(&self, at: Vec2, now: f64) -> Option<usize> {
        const LARGEST: f64 = 17.0;
        const TOLERANCE: f64 = 3.0;
        let scene = self.animation.scene()?;
        let [width, height] = self.camera.size;
        let around = |sign: f64| {
            let reach = sign * (LARGEST + TOLERANCE);
            [
                ((f64::from(at.x) + reach) / width * 2.0 - 1.0) as f32,
                (1.0 - (f64::from(at.y) - reach) / height * 2.0) as f32,
            ]
        };
        let window = Window {
            min: around(-1.0),
            max: around(1.0),
        };
        let mut best: Option<(f64, usize)> = None;
        let candidates = self.animation.points_within(&self.matrix(), &window, now);
        for i in candidates.into_iter().flatten().map(|i| i as usize) {
            // Behind the points of the scene are those on their way out.
            let Some(p) = scene.points.get(i) else {
                break;
            };
            if self.highlight.is_some_and(|t| t != p.file_type) {
                continue;
            }
            let (pos, radius) = self.animation.point_at(i, now);
            let Some(s) = self.camera.project(pos) else {
                continue;
            };
            let reach = (radius * s.scale).clamp(0.85, LARGEST) + TOLERANCE;
            let distance = (s.x - f64::from(at.x)).hypot(s.y - f64::from(at.y));
            // Among small points that overlap, prefer the one closest to the pointer.
            let rank = s.depth + self.camera.pose.span * distance / reach * 0.05;
            if distance < reach && best.is_none_or(|(r, _)| rank < r) {
                best = Some((rank, i));
            }
        }
        best.map(|(_, i)| i)
    }

    /// The direct subfolder of the opened folder that contains a point.
    fn subfolder_of(&self, point: usize) -> Option<NodeId> {
        let scene = self.animation.scene()?;
        let mut dir = scene.points[point].dir;
        loop {
            let b = scene.boxes.iter().find(|b| b.dir == dir)?;
            if b.level <= 1 {
                return (dir != scene.focus).then_some(dir);
            }
            dir = b.parent?;
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, now: f64) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let size = [f64::from(rect.width()), f64::from(rect.height())];
        self.reframe |= size != self.camera.size && !self.moved;
        self.camera.size = size;
        if std::mem::take(&mut self.reframe) {
            self.frame_folder();
            if std::mem::take(&mut self.snap) {
                self.camera.pose = self.camera.goal;
            }
        }
        self.navigate(ui, &response, rect.min);

        if let Some(geometry) = &self.geometry {
            let pixel = ui.ctx().pixels_per_point();
            let fov = self.camera.pose.fov;
            let canvas = [rect.width() * pixel, rect.height() * pixel];
            // The shader divides by a depth that is measured in units of `scale` too.
            let point_scale = f64::from(canvas[1]) / 2.0 / (fov / 2.0).tan();
            let matrix = self.matrix();
            // Points just outside of the canvas can reach into it.
            let edge = [40.0 / rect.width(), 40.0 / rect.height()];
            let window = Window {
                min: edge.map(|e| -1.0 - e),
                max: edge.map(|e| 1.0 + e),
            };
            let paint = ScenePaint {
                geometry: Arc::clone(geometry),
                visible: self.animation.points_within(&matrix, &window, now),
                frame: Frame {
                    matrix,
                    colors: Default::default(),
                    canvas,
                    point_scale: point_scale as f32,
                    time: (now - self.animation.started) as f32,
                    duration: self.animation.duration,
                    pixel,
                    highlight: self.highlight.map_or(8, |t| t as u32),
                    padding: 0,
                },
            };
            ui.painter()
                .add(egui_wgpu::Callback::new_paint_callback(rect, paint));
        }

        let on_label = self.labels(ui, rect, now);
        self.header(ui, rect);
        self.controls(ui, rect);
        if !on_label {
            self.point_under_pointer(ui, rect, &response, now);
        }
        if response.secondary_clicked() {
            self.menu_node = match (self.hover, self.animation.scene()) {
                (Some(PointKey::File(node) | PointKey::Rest(node)), _) => node,
                (None, Some(scene)) => scene.focus,
                (None, None) => Tree::ROOT,
            };
        }
        node_menu(&response, self.menu_node, &self.worker);
        self.mark_selected(ui, rect, now);
        self.settings_button(ui, rect);
        self.message(ui, rect, now);
    }

    fn settings_button(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let place = Rect::from_min_max(
            pos2(rect.max.x - 220.0, rect.min.y + 12.0),
            pos2(rect.max.x - MARGIN, rect.min.y + 44.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.spacing_mut().button_padding = vec2(13.0, 7.0);
                if ui.add(outlined(text::settings())).clicked() {
                    self.next = Next::Settings;
                }
            });
        });
    }

    /// Tells what happened, above the buttons at the bottom.
    fn message(&mut self, ui: &egui::Ui, rect: Rect, now: f64) {
        let message = if self.deleting.is_some() {
            text::deleting()
        } else if self.checking.is_some() {
            text::checking()
        } else {
            match self.message {
                Some((message, until)) if now < until => {
                    let left = std::time::Duration::from_secs_f64(until - now);
                    ui.ctx().request_repaint_after(left);
                    message
                }
                _ => {
                    self.message = None;
                    return;
                }
            }
        };
        let galley = ui.painter().layout(
            message.to_owned(),
            FontId::proportional(15.0),
            Color32::WHITE,
            rect.width() - 2.0 * MARGIN - 24.0,
        );
        let size = galley.size() + vec2(24.0, 16.0);
        let min = pos2(rect.min.x + MARGIN, rect.max.y - 70.0 - size.y);
        ui.painter().rect(
            Rect::from_min_size(min, size),
            4.0,
            Color32::BLACK,
            Stroke::new(1.0, LINE),
            egui::StrokeKind::Inside,
        );
        ui.painter()
            .galley(min + vec2(12.0, 8.0), galley, Color32::WHITE);
    }

    /// Draws a ring around the file that was clicked in a list.
    fn mark_selected(&self, ui: &egui::Ui, rect: Rect, now: f64) {
        let (Some(node), Some(scene)) = (self.selected, self.animation.scene()) else {
            return;
        };
        let index_of = |key| scene.points.iter().position(|p| p.key == key);
        // Small files have no point of their own. Mark the one they are combined in.
        let Some(index) = index_of(PointKey::File(node))
            .or_else(|| index_of(PointKey::Rest(scene.focus)).filter(|_| self.pending.is_none()))
        else {
            return;
        };
        let (pos, radius) = self.animation.point_at(index, now);
        if let Some(p) = self.camera.project(pos) {
            let at = rect.min + vec2(p.x as f32, p.y as f32);
            let radius = (radius * p.scale).clamp(0.85, 17.0) as f32 + 6.0;
            ui.painter().with_clip_rect(rect).circle_stroke(
                at,
                radius,
                Stroke::new(2.0, Color32::WHITE),
            );
        }
    }

    fn point_under_pointer(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        response: &egui::Response,
        now: f64,
    ) {
        // While points fly around there is not much to aim at, and the search takes longer.
        if self.animate && self.animation.is_moving(now) && now - self.last_pick < 0.1 {
            return;
        }
        self.last_pick = now;
        let pointer = response.hover_pos().filter(|_| !response.dragged());
        let point = pointer.and_then(|p| self.pick(p - rect.min, now));
        let key = point.and_then(|i| Some(self.animation.scene()?.points[i].key));
        if key != self.hover {
            self.hover = key;
            self.hover_text = None;
            if let Some(key) = key {
                self.worker.hover(key);
            }
        }
        let (Some(pointer), Some(point)) = (pointer, point) else {
            return;
        };
        let file = match key {
            Some(PointKey::File(file)) => Some(file),
            _ => None,
        };
        let subfolder = self.subfolder_of(point);
        if subfolder.is_some() || file.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                if let Some(dir) = subfolder {
                    self.open(dir, true);
                }
                self.selected = file;
                return;
            }
        }
        let Some(hover) = self.hover_text.as_ref().filter(|h| Some(h.key) == key) else {
            return;
        };
        let Some(scene) = self.animation.scene() else {
            return;
        };
        let p = &scene.points[point];
        let title = match p.key {
            PointKey::File(_) => hover.title.clone(),
            PointKey::Rest(_) => format!("{}, {}", text::smaller(p.count), text::size(p.bytes)),
        };
        tooltip(ui, rect, pointer, &format!("{title}\n{}", hover.path));
    }

    /// Names of the folders. Returns whether the pointer is on one of them.
    fn labels(&mut self, ui: &mut egui::Ui, rect: Rect, now: f64) -> bool {
        let Some(scene) = self.animation.scene().cloned() else {
            return false;
        };
        let free = Rect::from_min_max(
            rect.min + vec2(4.0, TOP as f32 - 16.0),
            rect.max - vec2(4.0, BOTTOM as f32 - 8.0),
        );
        let mut wanted: Vec<(usize, Option<NodeId>, String, u64)> = scene
            .boxes
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let name = b.label.as_ref().filter(|_| b.bytes > 0)?;
                Some((
                    i,
                    Some(b.dir),
                    format!("{name}  {}", text::size(b.bytes)),
                    b.bytes,
                ))
            })
            .collect();
        wanted.sort_by_key(|w| std::cmp::Reverse(w.3));
        if scene.unread.is_some() {
            wanted.insert(0, (scene.boxes.len(), None, text::unread().to_owned(), 0));
        }

        let mut wanted: Vec<Label> = wanted
            .into_iter()
            .map(|(index, dir, text, _)| {
                let (center, half) = self.animation.box_at(index, now);
                Label {
                    text,
                    pos: [center[0], center[1] + half[1], center[2]],
                    action: dir.map(LabelAction::Open),
                    beside: false,
                }
            })
            .collect();
        wanted.extend(scene.labels.iter().map(|l| {
            let (name, action) = match &l.text {
                LabelText::Folder(dir, name) => (name.as_str(), Some(LabelAction::Open(*dir))),
                LabelText::Type(t) => (text::file_type(*t), Some(LabelAction::Highlight(*t))),
                LabelText::New => (text::new(), None),
                LabelText::Old => (text::old(), None),
            };
            Label {
                text: match l.bytes {
                    0 => name.to_owned(),
                    bytes => format!("{name}  {}", text::size(bytes)),
                },
                pos: l.pos,
                action,
                beside: scene.view == View::Tree,
            }
        }));

        let mut used: Vec<Rect> = Vec::new();
        let mut hovered = false;
        for Label {
            text: label,
            pos,
            action,
            beside,
        } in wanted
        {
            let Some(p) = self.camera.project(pos) else {
                continue;
            };
            let galley =
                ui.painter()
                    .layout_no_wrap(label, FontId::proportional(14.0), Color32::WHITE);
            let mut at = rect.min + vec2(p.x as f32, p.y as f32);
            if beside {
                // Next to the branch, not on top of it.
                let side = if at.x < rect.center().x { -1.0 } else { 1.0 };
                at.x += side * (galley.size().x / 2.0 + 18.0);
            }
            let place = Rect::from_center_size(at, galley.size() + vec2(12.0, 6.0));
            if !free.contains_rect(place) || used.iter().any(|u| u.expand(2.0).intersects(place)) {
                continue;
            }
            used.push(place);
            let mut fill = LABEL;
            if let Some(action) = action {
                let id = ui.scope_id().with(("label", label_id(&action)));
                let response = ui
                    .interact(place, id, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() {
                    hovered = true;
                    fill = HOVERED;
                }
                if let LabelAction::Open(dir) = action {
                    node_menu(&response, dir, &self.worker);
                }
                if response.clicked() {
                    match action {
                        LabelAction::Open(dir) => self.open(dir, true),
                        LabelAction::Highlight(t) => self.toggle_highlight(t),
                    }
                }
            }
            ui.painter().rect_filled(place, 3.0, fill);
            ui.painter()
                .galley(place.min + vec2(6.0, 3.0), galley, Color32::WHITE);
        }
        hovered
    }

    fn header(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(info) = self.info.clone() else {
            return;
        };
        let mut area = rect.shrink2(vec2(MARGIN, 14.0));
        // The button for the settings is on the right.
        area.max.x -= 150.0;
        let mut open = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if link(ui, text::drives()).clicked() {
                    self.next = Next::Leave;
                }
                for (dir, name) in &info.crumbs {
                    ui.label("›");
                    let place = link(ui, name).rect;
                    let id = ui.scope_id().with(("crumb", dir));
                    let link = ui
                        .interact(place, id, Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    node_menu(&link, *dir, &self.worker);
                    if link.clicked() {
                        open = Some(*dir);
                    }
                }
            });
            if let State::Failed(message) = &info.state {
                ui.label(message);
                return;
            }
            ui.label(egui::RichText::new(text::size(info.bytes)).size(42.0));
            ui.label(match info.state {
                State::Scanning => text::scanning(info.files),
                State::Stopped => text::stopped(info.files),
                _ => format!("{}. {}", text::files(info.files), text::hint(self.view)),
            });
        });
        if let Some(dir) = open {
            self.open(dir, true);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let area = Rect::from_min_max(
            pos2(rect.min.x + MARGIN, rect.max.y - 56.0),
            rect.max - vec2(MARGIN, 14.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().button_padding = vec2(13.0, 7.0);
                for (label, view) in [
                    (text::boxes(), View::Boxes),
                    (text::cloud(), View::Cloud),
                    (text::tree(), View::Tree),
                ] {
                    if choice(ui, label, self.view == view).clicked() {
                        self.arrange(view, self.flat);
                    }
                }
                ui.add_space(8.0);
                for (label, flat) in [("3D", false), ("2D", true)] {
                    if choice(ui, label, self.flat == flat).clicked() {
                        self.arrange(self.view, flat);
                    }
                }
                ui.add_space(8.0);
                let scanning = self.scanning();
                let label = if scanning {
                    text::stop()
                } else {
                    text::rescan()
                };
                // Until a deletion is done, its result belongs to this scan.
                if ui.add_enabled(!self.is_busy(), outlined(label)).clicked() {
                    if scanning {
                        self.worker.stop();
                    } else {
                        self.rescan(ui.ctx());
                    }
                }
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 3.0;
        self.search_field(ui);
        ui.add_space(12.0);

        let mut clicked = None;
        if self.search.trim().is_empty() {
            if let Some(info) = &self.info {
                let title = if info.lists_folders {
                    text::folders()
                } else {
                    text::largest_files()
                };
                clicked = self.list(ui, title, &info.rows);
                ui.add_space(8.0);
                for note in &info.notes {
                    ui.label(note);
                }
            }
        } else if let Some(found) = &self.found {
            if found.total == 0 {
                ui.label(text::nothing_found());
            } else {
                let height = ui.available_height() - 250.0;
                clicked = egui::ScrollArea::vertical()
                    .max_height(height.max(150.0))
                    .show(ui, |ui| {
                        self.list(ui, &text::matches(found.total), &found.rows)
                    })
                    .inner;
            }
        }
        if let Some(row) = clicked {
            self.open_row(&row);
        }

        ui.add_space(16.0);
        ui.label(egui::RichText::new(text::file_types()).size(17.0));
        egui::Grid::new("types")
            .num_columns(2)
            .spacing(vec2(4.0, 2.0))
            .show(ui, |ui| {
                for (i, t) in FileType::ALL.into_iter().enumerate() {
                    if type_row(ui, t, self.highlight == Some(t)).clicked() {
                        self.toggle_highlight(t);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }

    fn search_field(&mut self, ui: &mut egui::Ui) {
        let mut text = self.search.clone();
        let field = ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(text::search())
                .desired_width(f32::INFINITY)
                .margin(vec2(8.0, 7.0)),
        );
        let find = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F);
        if ui.input_mut(|i| i.consume_shortcut(&find)) {
            field.request_focus();
        }
        self.search_has_focus = field.has_focus();
        if text != self.search {
            self.set_search(text);
        }
    }

    /// Returns the line that was clicked.
    fn list(&self, ui: &mut egui::Ui, title: &str, rows: &[Row]) -> Option<Row> {
        ui.label(egui::RichText::new(title).size(17.0));
        ui.add_space(4.0);
        let most = rows.iter().map(|r| r.bytes).max().unwrap_or(0).max(1);
        let mut clicked = None;
        for row in rows {
            let selected = row.node.is_some() && row.node == self.selected;
            // Lines change places during a scan. An open menu has to stay with its folder.
            let id = ui.scope_id().with(("row", row.node));
            let response = list_row(ui, id, row, most, selected);
            if let Some(node) = row.node {
                node_menu(&response, node, &self.worker);
            }
            if response.clicked() {
                clicked = Some(row.clone());
            }
        }
        clicked
    }

    /// Windows puts its own dialogs on top of `window`, 0 for none.
    pub fn show(&mut self, ui: &mut egui::Ui, window: isize) -> Next {
        self.window = window;
        let now = self.started.elapsed().as_secs_f64();
        // After a pause without frames, continue smoothly instead of jumping.
        let frame_time = now - self.last_frame;
        let step = frame_time.min(0.05);
        self.last_frame = now;
        self.receive(ui.ctx(), now);
        self.finish_checking(ui.ctx(), now);
        self.finish_deleting(now);
        if now < self.rest_until {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.update_detail();
        if let Ok(message) = self.messages.1.try_recv() {
            self.message = Some((message, now + 8.0));
        }
        let turning = if self.animate {
            self.camera.advance(step)
        } else {
            self.camera.pose = self.camera.goal;
            false
        };

        egui::Panel::right("side")
            .exact_size(320.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(16.0))
            .show(ui, |ui| {
                let mut action = None;
                egui::Panel::bottom("actions")
                    .exact_size(186.0)
                    .resizable(false)
                    .frame(egui::Frame::new().inner_margin(egui::Margin {
                        top: 12,
                        ..Default::default()
                    }))
                    .show(ui, |ui| {
                        let obstacle = self.detail.as_ref().and_then(|d| self.obstacle(d, now));
                        let assistant = self.settings.assistant;
                        action = actions::panel(ui, self.detail.as_ref(), obstacle, assistant);
                    });
                egui::ScrollArea::vertical().show(ui, |ui| self.side_panel(ui));
                if let Some(action) = action {
                    self.act(ui.ctx(), action, now);
                }
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK))
            .show(ui, |ui| self.canvas(ui, now));
        self.menu_was_open = egui::Popup::is_any_open(ui.ctx()) || self.dialog.is_some();
        self.show_dialog(ui.ctx(), now);
        self.search_had_focus = self.search_has_focus;

        // Only after a frame that asked for the next one does the time in between say something
        // about the speed. Otherwise the app may just have been waiting for something to do.
        if self.was_moving && self.quality.frame(frame_time) {
            self.worker.arrange(self.arrangement());
        }
        self.was_moving = turning
            || std::mem::take(&mut self.interacting)
            || self.animation.is_moving(now)
            || self.camera.pose != self.camera.goal;
        if self.was_moving {
            ui.ctx().request_repaint();
        }
        std::mem::replace(&mut self.next, Next::Stay)
    }

    /// Whether Esc and the like belong to something in front of the scene.
    pub fn block_keys(&mut self) {
        self.menu_was_open = true;
    }
}

/// How to get from one scene to the next.
#[derive(Clone)]
struct Plan {
    scene: Arc<Scene>,
    motion: Motion,
    first: bool,
    same_folder: bool,
    turned: bool,
    growing: bool,
    /// The scan is over and folders are sorted by size now.
    ended: bool,
}

/// A scene that is ready to be shown.
struct Staged {
    animation: Arc<Animation>,
    geometry: Option<Arc<Geometry>>,
}

/// Matches up 100,000 points and uploads them, which would take too long between two frames.
fn stage(plan: &Plan, current: &Animation, device: Option<&Device>, now: f64) -> Staged {
    let mut animation = current.clone();
    animation.retarget(Arc::clone(&plan.scene), now, &plan.motion);
    Staged {
        geometry: device.map(|d| Arc::new(Geometry::new(d, &animation))),
        animation: Arc::new(animation),
    }
}

/// What the window should do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Stay,
    /// Back to the start page.
    Leave,
    Settings,
}

/// What became of a deletion.
#[derive(Clone, Copy, Debug)]
enum Outcome {
    Tried(Deletion),
    /// Something else is at the path now.
    Changed,
}

fn start_worker(ctx: &egui::Context, root: &std::path::Path, how: Arrangement) -> Worker {
    let ctx = ctx.clone();
    Worker::start(root.to_owned(), how, move || ctx.request_repaint())
}

struct Label {
    text: String,
    pos: [f64; 3],
    action: Option<LabelAction>,
    /// Next to the position instead of on top of it.
    beside: bool,
}

#[derive(Clone, Copy)]
enum LabelAction {
    Open(NodeId),
    Highlight(FileType),
}

/// Tells labels apart, for egui.
fn label_id(action: &LabelAction) -> (Option<NodeId>, Option<u32>) {
    match action {
        LabelAction::Open(dir) => (Some(*dir), None),
        LabelAction::Highlight(t) => (None, Some(*t as u32)),
    }
}

fn link(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Label::new(text).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Context menu for a file or folder.
fn node_menu(response: &egui::Response, node: NodeId, worker: &Worker) {
    response.context_menu(|ui| {
        for (label, purpose) in [
            (text::open(), Purpose::Open),
            (text::show_in_explorer(), Purpose::Show),
            (text::copy_path(), Purpose::Copy),
        ] {
            if ui.button(label).clicked() {
                worker.path(purpose, node);
                ui.close();
            }
        }
    });
}

fn list_row(
    ui: &mut egui::Ui,
    id: egui::Id,
    row: &Row,
    most: u64,
    selected: bool,
) -> egui::Response {
    let sense = if row.node.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let mut response = ui.interact(rect, id, sense);
    if row.node.is_some() {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if selected || (row.node.is_some() && response.hovered()) {
        let fill = if selected { ACTIVE } else { HOVERED };
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    let inner = rect.shrink2(vec2(6.0, 5.0));
    let size = ui.painter().text(
        inner.right_top(),
        Align2::RIGHT_TOP,
        text::size(row.bytes),
        FontId::proportional(15.0),
        Color32::WHITE,
    );
    let mut job = egui::text::LayoutJob::simple_singleline(
        row.name.clone(),
        FontId::proportional(15.0),
        Color32::WHITE,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(size.min.x - inner.min.x - 10.0);
    let name = ui.painter().layout_job(job);
    ui.painter().galley(inner.min, name, Color32::WHITE);

    let mut x = inner.min.x;
    for t in FileType::ALL {
        let width = inner.width() * (row.by_type[t as usize] as f64 / most as f64) as f32;
        let bar = Rect::from_min_size(pos2(x, inner.max.y - 6.0), vec2(width, 6.0));
        ui.painter().rect_filled(bar, 0.0, type_color(t));
        x += width;
    }
    response
}

fn type_row(ui: &mut egui::Ui, t: FileType, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(141.0, 23.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if active || response.hovered() {
        let fill = if active { ACTIVE } else { HOVERED };
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    let left = rect.left_center();
    ui.painter()
        .circle_filled(left + vec2(11.0, 0.0), 5.5, type_color(t));
    ui.painter().text(
        left + vec2(23.0, 0.0),
        Align2::LEFT_CENTER,
        text::file_type(t),
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    response
}

fn type_color(t: FileType) -> Color32 {
    let [r, g, b] = color(t);
    Color32::from_rgb(r, g, b)
}

fn tooltip(ui: &egui::Ui, canvas: Rect, pointer: Pos2, text: &str) {
    let galley = ui.painter().layout(
        text.to_owned(),
        FontId::proportional(14.0),
        Color32::WHITE,
        320.0,
    );
    let size = galley.size() + vec2(20.0, 12.0);
    let min = pos2(
        (pointer.x + 14.0).min(canvas.max.x - size.x - 6.0),
        (pointer.y - size.y - 10.0).max(canvas.min.y + 6.0),
    );
    let rect = Rect::from_min_size(min, size);
    ui.painter().rect(
        rect,
        4.0,
        Color32::BLACK,
        Stroke::new(1.0, LINE),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(min + vec2(10.0, 6.0), galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality;
    use std::fs;
    use std::time::Duration;

    /// The app without a window. Input goes in as events, like from the real mouse.
    struct Harness {
        app: Analysis,
        ctx: egui::Context,
        pointer: Pos2,
        copied: Option<String>,
        folder: tempfile::TempDir,
    }

    impl Harness {
        fn new() -> Harness {
            let folder = tempfile::tempdir().unwrap();
            for (dir, bytes) in [("big", 900_000), ("small", 300_000)] {
                let dir = folder.path().join(dir);
                fs::create_dir_all(dir.join("inner")).unwrap();
                fs::write(dir.join("inner").join("film.mp4"), vec![0; bytes]).unwrap();
                fs::write(dir.join("own.zip"), vec![0; bytes / 3]).unwrap();
            }
            let path = folder.path().to_owned();
            Harness::with_folder(folder, &path)
        }

        fn with_folder(folder: tempfile::TempDir, path: &std::path::Path) -> Harness {
            let ctx = egui::Context::default();
            let mut app = Analysis::new(&ctx, None, path.to_owned(), &Settings::default());
            app.animate = false;
            let mut harness = Harness {
                app,
                ctx,
                pointer: pos2(1.0, 1.0),
                copied: None,
                folder,
            };
            harness.until(|app| !app.scanning() && app.is_settled());
            harness.frame(vec![]);
            harness
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
                time: Some(self.app.started.elapsed().as_secs_f64()),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| {
                self.app.show(ui, 0);
            });
            for command in &output.platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = command {
                    self.copied = Some(text.clone());
                }
            }
            // Nothing is painted, so nobody else takes the font textures.
            output.textures_delta.clear();
        }

        fn until(&mut self, done: impl Fn(&Analysis) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !done(&self.app) {
                assert!(Instant::now() < deadline, "timed out");
                self.frame(vec![]);
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn arrange(&mut self, view: View, flat: bool) {
            self.app.arrange(view, flat);
            self.until(|app| {
                let scene = app.animation.scene().unwrap();
                (scene.view, scene.flat) == (view, flat)
            });
            self.frame(vec![]);
        }

        fn point_at(&mut self, at: Pos2) {
            self.pointer = at;
            self.frame(vec![egui::Event::PointerMoved(at)]);
            self.frame(vec![]);
        }

        fn click(&mut self, at: Pos2) {
            self.point_at(at);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
        }

        /// Shows a scene that does not come from the worker.
        fn show(&mut self, scene: Arc<Scene>, now: f64) {
            let plan = self.app.plan(scene, !self.app.scanning());
            let staged = stage(&plan, &self.app.animation, None, now);
            self.app.show_staged(&plan, staged);
        }

        fn path(&self) -> &std::path::Path {
            self.folder.path()
        }

        fn right_click(&mut self, at: Pos2) {
            self.point_at(at);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
            self.frame(vec![]);
        }

        fn drag(&mut self, from: Pos2, by: Vec2) {
            self.point_at(from);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![button(from, true)]);
            self.frame(vec![egui::Event::PointerMoved(from + by)]);
            self.frame(vec![button(from + by, false)]);
        }

        fn wheel(&mut self, lines: f32) {
            self.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, lines),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Default::default(),
            }]);
            for _ in 0..6 {
                std::thread::sleep(Duration::from_millis(8));
                self.frame(vec![]);
            }
        }

        fn escape(&mut self) {
            self.frame(vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
        }

        fn opened(&self) -> String {
            let info = self.app.info.as_ref().unwrap();
            info.crumbs.last().unwrap().1.clone()
        }

        fn until_opened(&mut self, name: &str) {
            self.until(|app| {
                let info = app.info.as_ref().unwrap();
                app.pending.is_none() && info.crumbs.last().unwrap().1 == name
            });
        }

        /// Where a box appears on screen.
        fn place_of(&self, name: &str) -> Pos2 {
            let scene = self.app.animation.scene().unwrap();
            let b = scene
                .boxes
                .iter()
                .find(|b| b.label.as_deref() == Some(name))
                .unwrap();
            let p = self.app.camera.project(b.center).unwrap();
            pos2(p.x as f32, p.y as f32)
        }
    }

    const SEARCH: Pos2 = pos2(1100.0, 30.0);
    const FIRST_ROW: Pos2 = pos2(1100.0, 100.0);
    const BUTTON_2D: Pos2 = pos2(352.0, 764.0);

    #[test]
    fn list_opens_folders_and_escape_returns() {
        let mut h = Harness::new();
        let top = h.opened();
        h.click(FIRST_ROW);
        h.until_opened("big");
        h.click(FIRST_ROW);
        h.until_opened("inner");
        // Files cannot be opened.
        h.click(FIRST_ROW);
        assert!(h.app.pending.is_none());
        h.escape();
        h.until_opened("big");
        h.escape();
        h.until_opened(&top);
        h.escape();
        assert!(h.app.pending.is_none());
    }

    #[test]
    fn search_finds_and_marks_a_file() {
        let mut h = Harness::new();
        let top = h.opened();
        h.click(SEARCH);
        h.frame(vec![egui::Event::Text("own".to_owned())]);
        h.until(|app| app.found.is_some());
        let found = h.app.found.clone().unwrap();
        assert_eq!(found.total, 2);
        assert_eq!(found.rows[0].name, "own.zip");
        h.click(FIRST_ROW);
        h.until_opened("big");
        assert_eq!(h.app.selected, found.rows[0].node);
        // The first Esc ends the search, the second one goes up.
        h.escape();
        assert_eq!((h.app.search.as_str(), h.app.pending), ("", None));
        assert!(h.app.found.is_none());
        h.escape();
        h.until_opened(&top);
        assert!(h.app.selected.is_none());
    }

    #[test]
    fn open_menu_keeps_its_folder_when_the_list_changes() {
        let mut h = Harness::new();
        h.right_click(FIRST_ROW);
        h.app.info.as_mut().unwrap().rows.swap(0, 1);
        h.frame(vec![]);
        h.frame(vec![]);
        for y in (10..90).step_by(6) {
            h.click(FIRST_ROW + vec2(30.0, y as f32));
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(4));
                h.frame(vec![]);
            }
            if h.copied.is_some() {
                break;
            }
            // The click missed the entry and closed the menu. Start again.
            h.app.info.as_mut().unwrap().rows.swap(0, 1);
            h.right_click(FIRST_ROW);
            h.app.info.as_mut().unwrap().rows.swap(0, 1);
            h.frame(vec![]);
        }
        let copied = h.copied.clone().expect("nothing copied");
        assert!(copied.ends_with("big"), "{copied}");
    }

    #[test]
    fn escape_closes_menus_and_leaves_the_search_field_first() {
        let mut h = Harness::new();
        let top = h.opened();
        h.click(FIRST_ROW);
        h.until_opened("big");
        h.right_click(FIRST_ROW);
        h.escape();
        assert!(h.app.pending.is_none(), "menu");
        h.frame(vec![]);
        h.click(SEARCH);
        h.escape();
        assert!(h.app.pending.is_none(), "search field");
        h.frame(vec![]);
        h.escape();
        h.until_opened(&top);
    }

    /// Selects a line of the list and waits until its details are known.
    fn select(h: &mut Harness, name: &str) -> Detail {
        let rows = h.app.info.clone().unwrap().rows;
        let row = rows.iter().find(|r| r.name == name).unwrap().clone();
        h.app.open_row(&row);
        h.until(|app| app.pending.is_none() && app.detail.as_ref().is_some_and(|d| d.name == name));
        h.app.detail.clone().unwrap()
    }

    /// Clicks on "delete" and waits for the question.
    fn ask_to_delete(h: &mut Harness, about: About) {
        let ctx = h.ctx.clone();
        let detail = h.app.detail.clone().unwrap();
        h.app.check(&ctx, detail, about, 1e9);
        assert!(h.app.checking.is_some() && h.app.dialog.is_none());
        h.until(|app| app.checking.is_none());
    }

    /// Confirms the question, including the checkbox, and waits for the result.
    fn confirm(h: &mut Harness) {
        let ctx = h.ctx.clone();
        let mut dialog = h.app.dialog.take().unwrap();
        // Without the checkbox, nothing happens.
        h.app.delete(&ctx, dialog.clone(), 1e9);
        assert!(h.app.deleting.is_none());
        dialog.understood = true;
        h.app.delete(&ctx, dialog, 1e9);
        assert!(h.app.deleting.is_some());
        h.until(|app| app.deleting.is_none());
    }

    #[test]
    fn deleting_asks_and_updates_the_picture() {
        let mut h = Harness::new();
        let top = h.opened();
        let files = h.app.info.as_ref().unwrap().files;
        let detail = select(&mut h, "small");
        assert_eq!(detail.files, 2);
        ask_to_delete(&mut h, About::Delete);
        h.frame(vec![]);
        // Esc closes the question and nothing else.
        h.escape();
        h.frame(vec![]);
        assert!(h.app.dialog.is_none() && detail.path.exists());
        assert_eq!(h.opened(), "small");

        ask_to_delete(&mut h, About::Delete);
        // Another selection in the meantime does not change what is deleted.
        h.app.open(Tree::ROOT, true);
        confirm(&mut h);
        assert!(!detail.path.exists());
        h.until(|app| app.info.as_ref().unwrap().files == files - 2);
        assert_eq!(h.opened(), top);
        let rows = &h.app.info.as_ref().unwrap().rows;
        assert!(rows.iter().all(|r| r.name != "small"));
        assert!(h.path().join("big").join("own.zip").exists());
    }

    #[test]
    fn deleting_the_opened_folder_goes_up() {
        let mut h = Harness::new();
        let top = h.opened();
        select(&mut h, "small");
        ask_to_delete(&mut h, About::Delete);
        confirm(&mut h);
        h.until_opened(&top);
        // The buttons are about the folder around it now. A second click must not hit it.
        let now = h.app.started.elapsed().as_secs_f64();
        assert!(h.app.rest_until > now);
    }

    #[test]
    fn the_question_shows_what_is_there_now() {
        let mut h = Harness::new();
        let detail = select(&mut h, "small");
        fs::write(detail.path.join("new.txt"), vec![0; 100_000]).unwrap();
        ask_to_delete(&mut h, About::Recycle);
        let dialog = h.app.dialog.as_ref().unwrap();
        assert_eq!(dialog.survey.as_ref().unwrap().files, 3);
        assert!(!dialog.is_as_expected());
    }

    #[test]
    fn questions_come_one_after_the_other() {
        let mut h = Harness::new();
        let detail = select(&mut h, "small");
        let ctx = h.ctx.clone();
        h.app.check(&ctx, detail.clone(), About::Recycle, 1e9);
        h.app.dialog = Some(Dialog::new(About::Run, detail, None));
        for _ in 0..20 {
            h.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.app.dialog.as_ref().unwrap().about, About::Run);
        h.app.dialog = None;
        h.until(|app| app.dialog.is_some());
        assert_eq!(h.app.dialog.as_ref().unwrap().about, About::Recycle);
    }

    #[test]
    fn replaced_contents_are_a_surprise() {
        let mut h = Harness::new();
        let detail = select(&mut h, "small");
        let look = |detail: &Detail| {
            Dialog::new(About::Recycle, detail.clone(), survey(&detail.path)).is_as_expected()
        };
        assert!(look(&detail));
        // The same number of files, but one of them is another one.
        fs::write(detail.path.join("own.zip"), vec![0; 900_000]).unwrap();
        assert!(!look(&detail));
    }

    #[test]
    fn changes_while_the_question_is_open_stop_the_deletion() {
        let mut h = Harness::new();
        let detail = select(&mut h, "small");
        ask_to_delete(&mut h, About::Delete);
        fs::write(detail.path.join("important.txt"), "x").unwrap();
        confirm(&mut h);
        assert_eq!(h.app.message.unwrap().0, text::has_changed());
        assert!(detail.path.join("important.txt").exists());
        assert!(detail.path.join("own.zip").exists());
    }

    #[test]
    fn recycling_without_a_question_only_without_surprises() {
        let mut h = Harness::new();
        h.app.settings.confirm_recycling = false;
        let detail = select(&mut h, "small");
        let ctx = h.ctx.clone();
        fs::write(detail.path.join("new.txt"), "x").unwrap();
        h.app.check(&ctx, detail, About::Recycle, 1e9);
        h.until(|app| app.checking.is_none());
        assert!(h.app.dialog.is_some() && h.app.deleting.is_none());
    }

    #[test]
    fn late_results_do_not_touch_another_scan() {
        let mut h = Harness::new();
        select(&mut h, "small");
        ask_to_delete(&mut h, About::Delete);
        let mut dialog = h.app.dialog.take().unwrap();
        dialog.understood = true;
        let ctx = h.ctx.clone();
        h.app.delete(&ctx, dialog, 1e9);
        h.app.rescan(&ctx);
        h.until(|app| app.deleting.is_none() && !app.scanning() && app.is_settled());
        for _ in 0..5 {
            h.frame(vec![]);
        }
        let rows = &h.app.info.as_ref().unwrap().rows;
        assert!(rows.iter().any(|r| r.name == "big"));
        assert!(h.path().join("big").exists());
    }

    #[test]
    fn root_and_protected_folders_cannot_be_deleted() {
        let mut h = Harness::new();
        h.until(|app| app.detail.is_some());
        let root = h.app.detail.clone().unwrap();
        assert!(root.is_root);
        let ctx = h.ctx.clone();
        let mut protected = select(&mut h, "small");
        protected.risk = Some(winanalyzer_core::Risk::Protected);
        let mut during_scan = protected.clone();
        during_scan.risk = None;
        for detail in [root, protected] {
            h.app.check(&ctx, detail.clone(), About::Delete, 1e9);
            assert!(h.app.checking.is_none());
            // Not even if a question had come up somehow.
            let mut dialog = Dialog::new(About::Delete, detail.clone(), survey(&detail.path));
            dialog.understood = true;
            h.app.delete(&ctx, dialog, 1e9);
            assert!(h.app.deleting.is_none());
        }
        h.app.info.as_mut().unwrap().state = State::Scanning;
        h.app.check(&ctx, during_scan, About::Delete, 1e9);
        assert!(h.app.checking.is_none());
        assert!(h.path().join("small").exists());
    }

    #[test]
    fn programs_ask_before_they_run() {
        let mut h = Harness::new();
        let mut detail = select(&mut h, "small");
        detail.is_dir = false;
        detail.name = "setup.exe".to_owned();
        h.app.detail = Some(detail);
        let ctx = h.ctx.clone();
        h.app.act(&ctx, Action::Open, 0.0);
        assert_eq!(h.app.dialog.take().unwrap().about, About::Run);
        // The context menu goes the same way.
        let detail = h.app.detail.clone().unwrap();
        h.app.open_file(&ctx, detail);
        assert_eq!(h.app.dialog.as_ref().unwrap().about, About::Run);
    }

    #[test]
    fn context_menu_copies_the_path() {
        let mut h = Harness::new();
        h.point_at(FIRST_ROW);
        for pressed in [true, false] {
            h.frame(vec![egui::Event::PointerButton {
                pos: FIRST_ROW,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Default::default(),
            }]);
        }
        h.frame(vec![]);
        // The menu opens below the pointer. "Copy path" is its second entry.
        for y in (10..90).step_by(6) {
            h.click(FIRST_ROW + vec2(30.0, y as f32));
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(4));
                h.frame(vec![]);
            }
            if h.copied.is_some() {
                break;
            }
            for pressed in [true, false] {
                h.frame(vec![egui::Event::PointerButton {
                    pos: FIRST_ROW,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
        }
        let copied = h.copied.clone().expect("nothing copied");
        assert!(
            copied.ends_with("big") && !copied.starts_with(r"\\?"),
            "{copied}"
        );
    }

    #[test]
    fn wheel_opens_and_closes_folders() {
        let mut h = Harness::new();
        let top = h.opened();
        for flat in [false, true] {
            h.arrange(View::Boxes, flat);
            h.point_at(h.place_of("small"));
            for _ in 0..40 {
                if h.opened() == "small" {
                    break;
                }
                h.wheel(1.0);
                h.until(|app| app.pending.is_none());
            }
            assert_eq!(h.opened(), "small");
            for _ in 0..60 {
                if h.opened() == top {
                    break;
                }
                h.wheel(-1.0);
                h.until(|app| app.pending.is_none());
            }
            assert_eq!(h.opened(), top);
        }
    }

    #[test]
    fn dragging_turns_in_3d_and_moves_in_2d() {
        let mut h = Harness::new();
        let before = h.app.camera.goal;
        h.drag(pos2(300.0, 600.0), vec2(80.0, 0.0));
        assert_ne!(h.app.camera.goal.yaw, before.yaw);
        assert_eq!(h.app.camera.goal.target, before.target);

        h.click(BUTTON_2D);
        assert!(h.app.flat);
        h.until(|app| app.animation.scene().unwrap().flat);
        h.frame(vec![]);
        let before = h.app.camera.goal;
        h.drag(pos2(300.0, 600.0), vec2(80.0, 0.0));
        assert_eq!(h.app.camera.goal.yaw, before.yaw);
        assert!(h.app.camera.goal.target[0] < before.target[0]);
    }

    #[test]
    fn point_shows_its_name_and_opens_its_folder() {
        let mut h = Harness::new();
        let scene = h.app.animation.scene().unwrap().clone();
        // Folder names may cover some of the points, depending on the order of the scan.
        let point = scene.points.iter().enumerate().find_map(|(i, p)| {
            let at = h.app.camera.project(h.app.animation.point_at(i, 1e9).0)?;
            h.point_at(pos2(at.x as f32, at.y as f32));
            (h.app.hover == Some(p.key)).then_some(p)
        });
        let point = point.expect("all points are covered");
        h.until(|app| app.hover_text.is_some());
        let title = h.app.hover_text.clone().unwrap().title;
        let name = match point.file_type {
            FileType::Video => "film.mp4",
            _ => "own.zip",
        };
        assert!(title.starts_with(name), "{title}");

        let top = h.opened();
        h.click(h.pointer);
        h.until(|app| app.pending.is_none() && app.info.as_ref().unwrap().crumbs.len() == 2);
        assert_ne!(h.opened(), top);
    }

    #[test]
    fn opening_by_wheel_keeps_the_folder_in_place() {
        let folder = tempfile::tempdir().unwrap();
        for i in 0..12 {
            for (name, bytes) in [("big", 1_500_000), ("small", 60_000)] {
                let dir = folder.path().join(format!("{name}{i}"));
                fs::create_dir(&dir).unwrap();
                fs::write(dir.join("f.zip"), vec![0; bytes]).unwrap();
            }
        }
        for flat in [false, true] {
            let mut h = Harness::with_folder(tempfile::tempdir().unwrap(), folder.path());
            h.arrange(View::Boxes, flat);
            let scene = h.app.animation.scene().unwrap().clone();
            let small = scene.boxes.iter().filter(|b| b.level == 1);
            let small = small.min_by_key(|b| b.bytes).unwrap().dir;
            let center = |h: &Harness| {
                let scene = h.app.animation.scene().unwrap();
                let b = scene.boxes.iter().find(|b| b.dir == small).unwrap();
                h.app
                    .camera
                    .project(b.center)
                    .map(|p| pos2(p.x as f32, p.y as f32))
            };
            let mut before = center(&h).unwrap();
            for _ in 0..80 {
                h.point_at(center(&h).unwrap());
                h.wheel(1.0);
                h.until(|app| app.pending.is_none());
                if h.app.animation.scene().unwrap().focus == small {
                    break;
                }
                before = center(&h).unwrap();
            }
            assert_eq!(h.app.animation.scene().unwrap().focus, small);
            let after = center(&h).unwrap();
            assert!((after - before).length() < 40.0, "{before:?} -> {after:?}");
        }
    }

    #[test]
    fn every_view_fits_the_window_and_keeps_the_folder() {
        let mut h = Harness::new();
        h.click(FIRST_ROW);
        h.until_opened("big");
        for flat in [false, true] {
            for view in [View::Cloud, View::Tree, View::Boxes] {
                h.arrange(view, flat);
                assert_eq!(h.opened(), "big");
                let scene = h.app.animation.scene().unwrap().clone();
                for p in scene.points.iter().filter(|p| !p.dimmed) {
                    let at = h.app.camera.project(p.pos).unwrap();
                    let inside = (0.0..988.0).contains(&at.x) && (100.0..760.0).contains(&at.y);
                    assert!(inside, "{view:?} flat {flat}: {at:?}");
                }
            }
        }
    }

    #[test]
    fn growing_tree_stays_in_view() {
        for flat in [false, true] {
            let windows = std::path::Path::new(r"C:\Windows");
            let ctx = egui::Context::default();
            let mut app = Analysis::new(&ctx, None, windows.to_owned(), &Settings::default());
            app.animate = false;
            app.arrange(View::Tree, flat);
            let mut h = Harness {
                app,
                ctx,
                pointer: pos2(1.0, 1.0),
                copied: None,
                folder: tempfile::tempdir().unwrap(),
            };
            h.until(|app| {
                let grown = |s: &Arc<Scene>| s.view == View::Tree && s.points.len() > 2000;
                app.animation.scene().is_some_and(grown)
            });
            h.frame(vec![]);
            for p in &h.app.animation.scene().unwrap().points {
                let at = h.app.camera.project(p.pos).expect("behind the camera");
                let inside = (0.0..988.0).contains(&at.x) && (100.0..760.0).contains(&at.y);
                assert!(inside, "flat {flat}: {at:?}");
            }
        }
    }

    #[test]
    fn wheel_opens_and_closes_branches() {
        let mut h = Harness::new();
        let top = h.opened();
        for flat in [false, true] {
            h.arrange(View::Tree, flat);
            let scene = h.app.animation.scene().unwrap().clone();
            let info = h.app.info.clone().unwrap();
            let small = info.rows.iter().find(|r| r.name == "small").unwrap().dir;
            for _ in 0..60 {
                let b = scene.boxes.iter().find(|b| Some(b.dir) == small).unwrap();
                let at = h.app.camera.project(b.center).unwrap();
                h.point_at(pos2(at.x as f32, at.y as f32));
                h.wheel(1.0);
                h.until(|app| app.pending.is_none());
                if h.opened() != top {
                    break;
                }
            }
            assert_eq!(h.opened(), "small");
            for _ in 0..60 {
                h.wheel(-1.0);
                h.until(|app| app.pending.is_none());
                if h.opened() == top {
                    break;
                }
            }
            assert_eq!(h.opened(), top);
        }
    }

    #[test]
    fn changing_the_view_starts_from_the_current_picture() {
        let mut h = Harness::new();
        for name in ["small", "inner"] {
            let rows = h.app.info.clone().unwrap().rows;
            let dir = rows.iter().find(|r| r.name == name).unwrap().dir.unwrap();
            h.app.open(dir, true);
            h.until_opened(name);
            h.frame(vec![]);
        }
        h.app.animate = true;
        for view in [View::Cloud, View::Boxes, View::Tree] {
            let film = |h: &Harness| {
                let now = h.app.started.elapsed().as_secs_f64();
                let scene = h.app.animation.scene().unwrap();
                let i = scene.points.iter().position(|p| !p.dimmed).unwrap();
                h.app
                    .camera
                    .project(h.app.animation.point_at(i, now).0)
                    .unwrap()
            };
            let before = film(&h);
            h.app.arrange(view, false);
            h.until(|app| app.animation.scene().unwrap().view == view);
            let after = film(&h);
            let jump = (after.x - before.x).hypot(after.y - before.y);
            assert!(jump < 80.0, "{view:?}: {before:?} -> {after:?}");
            // Let everything arrive before the next change.
            h.app.animate = false;
            std::thread::sleep(Duration::from_millis(1600));
            h.frame(vec![]);
            h.app.animate = true;
        }
    }

    #[test]
    fn slow_dragging_lowers_the_number_of_points() {
        let mut h = Harness::new();
        let before = h.app.animation.scene().unwrap().clone();
        h.point_at(pos2(300.0, 600.0));
        h.frame(vec![egui::Event::PointerButton {
            pos: h.pointer,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        for i in 0..45 {
            std::thread::sleep(Duration::from_millis(40));
            h.frame(vec![egui::Event::PointerMoved(pos2(
                310.0 + 5.0 * i as f32,
                600.0,
            ))]);
        }
        assert!(h.app.quality.budget() < quality::FULL);
        h.until(|app| !Arc::ptr_eq(app.animation.scene().unwrap(), &before));
    }

    /// Ten folders whose order of discovery is the opposite of their order by size.
    fn ten_folders() -> winanalyzer_core::Tree {
        use winanalyzer_core::{DirBatch, EntryKind, Tree};
        let mut tree = Tree::new(std::path::Path::new("root"));
        let mut batch = DirBatch::new();
        for i in 0..10 {
            batch.push(&[65 + i], EntryKind::Dir, 0, 0, 0);
        }
        tree.insert(Tree::ROOT, &batch);
        for (i, dir) in tree
            .children(Tree::ROOT)
            .collect::<Vec<_>>()
            .into_iter()
            .enumerate()
        {
            let mut batch = DirBatch::new();
            for f in 0..50 {
                let bytes = (i as u64 + 1) * 1000;
                batch.push(&[65 + f], EntryKind::File, bytes, bytes, 0);
            }
            tree.insert(dir, &batch);
        }
        tree
    }

    #[test]
    fn opened_folder_stays_in_view_when_the_scan_ends() {
        use winanalyzer_core::{Tree, ViewOptions, layout_boxes, layout_tree};
        let tree = ten_folders();
        for (layout, flat) in [
            (
                layout_boxes as fn(&Tree, NodeId, &ViewOptions) -> Scene,
                false,
            ),
            (layout_tree, false),
            (layout_tree, true),
        ] {
            for dir in tree.children(Tree::ROOT) {
                for moved in [false, true] {
                    let mut h = Harness::new();
                    let scene = |finished| {
                        let options = ViewOptions {
                            budget: 1000,
                            unread: 0,
                            finished,
                            flat,
                            now: 0,
                        };
                        Arc::new(layout(&tree, dir, &options))
                    };
                    h.app.info.as_mut().unwrap().state = State::Scanning;
                    h.show(scene(false), 0.0);
                    h.frame(vec![]);
                    h.frame(vec![]);
                    h.app.moved = moved;
                    h.app.info.as_mut().unwrap().state = State::Done;
                    h.show(scene(true), 0.0);
                    h.frame(vec![]);
                    h.frame(vec![]);
                    let scene = h.app.animation.scene().unwrap();
                    let bright = || scene.points.iter().filter(|p| !p.dimmed);
                    let seen = bright().filter(|p| {
                        h.app.camera.project(p.pos).is_some_and(|at| {
                            (0.0..988.0).contains(&at.x) && (60.0..800.0).contains(&at.y)
                        })
                    });
                    let (seen, all) = (seen.count(), bright().count());
                    // Branches change their shape a little, and the user's distance is kept.
                    let least = if moved { 7 } else { 9 };
                    assert!(seen * 10 >= all * least, "{seen} of {all}, moved {moved}");
                }
            }
        }
    }

    #[test]
    fn growing_tree_leaves_a_moved_camera_alone() {
        use winanalyzer_core::{Tree, ViewOptions, layout_tree};
        let tree = ten_folders();
        let mut h = Harness::new();
        let options = ViewOptions {
            budget: 1000,
            unread: 0,
            finished: false,
            flat: false,
            now: 0,
        };
        let scene = Arc::new(layout_tree(&tree, Tree::ROOT, &options));
        h.app.info.as_mut().unwrap().state = State::Scanning;
        h.show(scene.clone(), 0.0);
        h.frame(vec![]);
        // Directly instead of by mouse: the worker does not know the folders of this scene.
        h.app.camera.goal.span *= 0.5;
        h.app.moved = true;
        let goal = h.app.camera.goal;
        h.show(scene, 1.0);
        h.frame(vec![]);
        assert!((h.app.camera.goal.span / goal.span - 1.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_only_zooms_in_the_cloud() {
        let mut h = Harness::new();
        let top = h.opened();
        h.arrange(View::Cloud, false);
        h.point_at(pos2(480.0, 400.0));
        let before = h.app.camera.goal.span;
        for _ in 0..15 {
            h.wheel(1.0);
        }
        assert!(h.app.camera.goal.span < before / 2.0);
        assert_eq!(h.opened(), top);
    }

    #[test]
    fn rescan_shows_what_changed() {
        let mut h = Harness::new();
        let before = Arc::clone(&h.app.animation);
        let ctx = h.ctx.clone();
        h.app.rescan(&ctx);
        h.until(|app| !app.scanning() && app.is_settled());
        assert!(!Arc::ptr_eq(&h.app.animation, &before));
        assert!(h.app.hover.is_none());
    }

    #[test]
    fn points_can_be_hovered_while_they_move() {
        let mut h = Harness::new();
        let scene = h.app.animation.scene().unwrap().clone();
        let now = h.app.started.elapsed().as_secs_f64();
        let motion = Motion {
            duration: 60.0,
            spread: 0.0,
            rising: false,
            source: None,
        };
        let mut animation = (*h.app.animation).clone();
        animation.retarget(scene.clone(), now, &motion);
        h.app.animation = Arc::new(animation);
        let found = scene.points.iter().any(|p| {
            let at = h.app.camera.project(p.pos).unwrap();
            h.point_at(pos2(at.x as f32, at.y as f32));
            h.app.hover.is_some()
        });
        assert!(found);
    }

    #[test]
    fn returning_cancels_a_pending_folder() {
        let mut h = Harness::new();
        let top = h.opened();
        let scene = h.app.animation.scene().unwrap().clone();
        let other = scene.boxes.iter().find(|b| b.level == 1).unwrap().dir;
        h.app.moved = true;
        h.app.open(other, true);
        h.app.open(scene.focus, true);
        assert!(!h.app.moved);
        for _ in 0..40 {
            h.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.app.animation.scene().unwrap().focus, scene.focus);
        assert_eq!(h.opened(), top);
    }

    #[test]
    fn opened_folder_is_in_view() {
        let mut h = Harness::new();
        h.frame(vec![]);
        for name in ["big", "small"] {
            let at = h.place_of(name);
            assert!(
                (22.0..960.0).contains(&at.x) && (130.0..730.0).contains(&at.y),
                "{at:?}"
            );
        }
    }

    #[test]
    fn missing_folder_shows_a_message() {
        let mut h = Harness::new();
        h.app.root = PathBuf::from(r"C:\does\not\exist");
        let ctx = h.ctx.clone();
        h.app.rescan(&ctx);
        h.until(|app| matches!(&app.info, Some(i) if matches!(i.state, State::Failed(_))));
        h.frame(vec![]);
        h.escape();
        h.click(BUTTON_2D);
    }
}
