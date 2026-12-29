//! The thread that owns the file tree. The window only ever sees finished results.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winanalyzer_core::{
    EntryKind, FileType, Guard, NodeId, PointKey, Risk, ScanOptions, ScanStats, Scene, Tree, View,
    ViewOptions, layout_boxes, layout_cloud, layout_tree, normalize_root, scan, search,
    volume_used,
};

use crate::text;

const SCENE_INTERVAL: Duration = Duration::from_secs(1);
const INFO_INTERVAL: Duration = Duration::from_millis(200);
const SEARCH_INTERVAL: Duration = Duration::from_secs(2);
const MAX_ROWS: usize = 7;
const MAX_HITS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Scanning,
    Done,
    Stopped,
    Failed(String),
}

/// One line in the side panel.
#[derive(Clone, Debug)]
pub struct Row {
    /// The file or folder, unless the line stands for several.
    pub node: Option<NodeId>,
    /// The folder to open on a click.
    pub dir: Option<NodeId>,
    pub name: String,
    pub bytes: u64,
    pub by_type: [u64; FileType::COUNT],
}

/// Facts about the opened folder.
#[derive(Clone, Debug)]
pub struct Info {
    pub state: State,
    /// From the scanned folder down to the opened one.
    pub crumbs: Vec<(NodeId, String)>,
    pub bytes: u64,
    pub files: u64,
    pub rows: Vec<Row>,
    /// Whether `rows` lists folders rather than files.
    pub lists_folders: bool,
    pub notes: Vec<String>,
}

/// Everything about the selected file or folder.
#[derive(Clone, Debug)]
pub struct Detail {
    pub node: NodeId,
    pub parent: Option<NodeId>,
    pub is_root: bool,
    pub name: String,
    /// As it is on disk, with the `\\?\` prefix.
    pub path: PathBuf,
    /// Not true for links to folders.
    pub is_dir: bool,
    /// Occupied on disk.
    pub bytes: u64,
    pub files: u64,
    /// File size, and seconds since 1970.
    pub logical: u64,
    pub modified: u32,
    pub risk: Option<Risk>,
}

/// Answer to [`Worker::search`].
#[derive(Clone, Debug)]
pub struct Found {
    /// What was searched for.
    pub text: String,
    pub total: u64,
    /// The largest matches.
    pub rows: Vec<Row>,
}

/// What to do with a path once it is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Open,
    Show,
    Copy,
}

#[derive(Clone, Debug)]
pub struct Hover {
    pub key: PointKey,
    pub title: String,
    pub path: String,
}

/// What is new since the last call to [`Worker::take`].
#[derive(Debug, Default)]
pub struct Update {
    pub scene: Option<Arc<Scene>>,
    pub info: Option<Info>,
    pub hover: Option<Hover>,
    pub found: Option<Found>,
    pub detail: Option<Detail>,
    pub paths: Vec<(Purpose, Detail)>,
}

/// How the opened folder is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrangement {
    pub view: View,
    pub flat: bool,
    /// Maximum number of points.
    pub budget: usize,
}

struct Request {
    focus: NodeId,
    arrangement: Arrangement,
    /// Taken by the thread when it answers.
    hover: Option<PointKey>,
    paths: Vec<(Purpose, NodeId)>,
    /// Kept up to date during a scan. Empty if nothing is searched for.
    search: String,
    /// The text was not looked for yet.
    search_is_new: bool,
    /// Kept up to date during a scan.
    detail: Option<NodeId>,
    /// Deleted since the last answer.
    removed: Vec<NodeId>,
    /// The language has changed.
    refresh: bool,
    quit: bool,
}

struct Shared {
    request: Mutex<Request>,
    changed: Condvar,
    cancel: AtomicBool,
    update: Mutex<Update>,
    wake: Box<dyn Fn() + Send + Sync>,
}

/// Scans a folder and answers questions about it. Dropping it stops the thread soon after.
pub struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    /// `wake` is called whenever [`Worker::take`] has something new.
    pub fn start(
        root: PathBuf,
        arrangement: Arrangement,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Worker {
        let shared = Arc::new(Shared {
            request: Mutex::new(Request {
                focus: Tree::ROOT,
                arrangement,
                hover: None,
                paths: Vec::new(),
                search: String::new(),
                search_is_new: false,
                detail: None,
                removed: Vec::new(),
                refresh: false,
                quit: false,
            }),
            changed: Condvar::new(),
            cancel: AtomicBool::new(false),
            update: Mutex::default(),
            wake: Box::new(wake),
        });
        {
            let shared = Arc::clone(&shared);
            thread::spawn(move || run(&root, &shared));
        }
        Worker { shared }
    }

    pub fn open(&self, dir: NodeId) {
        lock(&self.shared.request).focus = dir;
        self.shared.changed.notify_one();
    }

    pub fn arrange(&self, arrangement: Arrangement) {
        lock(&self.shared.request).arrangement = arrangement;
        self.shared.changed.notify_one();
    }

    /// Asks for the name and location of a point.
    pub fn hover(&self, key: PointKey) {
        lock(&self.shared.request).hover = Some(key);
        self.shared.changed.notify_one();
    }

    /// Asks for the location of a file or folder.
    pub fn path(&self, purpose: Purpose, node: NodeId) {
        lock(&self.shared.request).paths.push((purpose, node));
        self.shared.changed.notify_one();
    }

    /// Asks for everything about a file or folder.
    pub fn detail(&self, node: NodeId) {
        lock(&self.shared.request).detail = Some(node);
        self.shared.changed.notify_one();
    }

    /// Takes something out of the tree that was deleted. Only after the scan.
    pub fn remove(&self, node: NodeId) {
        lock(&self.shared.request).removed.push(node);
        self.shared.changed.notify_one();
    }

    /// Writes all texts anew.
    pub fn refresh(&self) {
        lock(&self.shared.request).refresh = true;
        self.shared.changed.notify_one();
    }

    pub fn search(&self, text: &str) {
        {
            let mut request = lock(&self.shared.request);
            text.clone_into(&mut request.search);
            request.search_is_new = true;
        }
        self.shared.changed.notify_one();
    }

    /// Ends the scan but keeps what was found.
    pub fn stop(&self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }

    pub fn take(&self) -> Update {
        std::mem::take(&mut *lock(&self.shared.update))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        lock(&self.shared.request).quit = true;
        self.stop();
        self.shared.changed.notify_one();
        // Not waiting for the thread keeps the window responsive if a drive does not answer.
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn run(root: &Path, shared: &Shared) {
    let mut publisher = Publisher::new(shared, root);
    let result = scan(
        root,
        &ScanOptions {
            background: true,
            ..ScanOptions::default()
        },
        &shared.cancel,
        &mut |tree, stats| {
            if shared.cancel.load(Ordering::Relaxed) || stats.complete {
                return None; // The final state is published below.
            }
            Some(publisher.publish(tree, stats, State::Scanning))
        },
    );
    let mut result = match result {
        Ok(result) => result,
        Err(error) => {
            lock(&shared.update).info = Some(Info {
                state: State::Failed(text::error(&error)),
                crumbs: Vec::new(),
                bytes: 0,
                files: 0,
                rows: Vec::new(),
                lists_folders: true,
                notes: Vec::new(),
            });
            (shared.wake)();
            return;
        }
    };

    let state = if result.stats.complete {
        State::Done
    } else {
        State::Stopped
    };
    publisher.scan_ended();
    loop {
        let removed = {
            let mut request = lock(&shared.request);
            if request.quit {
                return;
            }
            std::mem::take(&mut request.removed)
        };
        if !removed.is_empty() {
            for node in removed {
                result.tree.remove(node);
            }
            // The window goes to the folder around it, but might not have done so yet.
            let mut request = lock(&shared.request);
            while result.tree.is_removed(request.focus) {
                request.focus = result.tree.parent(request.focus).unwrap_or(Tree::ROOT);
            }
            drop(request);
            publisher.tree_changed();
        }
        publisher.publish(&result.tree, &result.stats, state.clone());
        let request = lock(&shared.request);
        // Holding the lock from the check to the wait means that no request can be missed.
        let answered = request.focus == publisher.focus
            && Some(request.arrangement) == publisher.arrangement
            && !request.search_is_new
            && !request.refresh
            && request.removed.is_empty()
            && request.detail == publisher.detail
            && request.paths.is_empty()
            && request.hover.is_none();
        if !request.quit && answered {
            drop(
                shared
                    .changed
                    .wait(request)
                    .unwrap_or_else(PoisonError::into_inner),
            );
        }
    }
}

/// Remembers what the window already knows, to send only what is due.
struct Publisher<'a> {
    shared: &'a Shared,
    /// The drive, if a whole one is scanned, and the bytes in use on it.
    drive: Option<PathBuf>,
    volume_used: Option<u64>,
    guard: Guard,
    detail: Option<NodeId>,
    focus: NodeId,
    arrangement: Option<Arrangement>,
    last_search: Option<Instant>,
    last_scene: Option<Instant>,
    last_info: Option<Instant>,
}

impl<'a> Publisher<'a> {
    fn new(shared: &'a Shared, root: &Path) -> Self {
        let drive = normalize_root(root)
            .ok()
            .filter(|full| full.parent().is_none());
        Publisher {
            shared,
            volume_used: drive.as_deref().and_then(|d| volume_used(d).ok()),
            drive,
            guard: Guard::new(),
            detail: None,
            focus: Tree::ROOT,
            arrangement: None,
            last_search: None,
            last_scene: None,
            last_info: None,
        }
    }

    fn scan_ended(&mut self) {
        self.last_search = None;
        self.last_scene = None;
        self.last_info = None;
    }

    fn tree_changed(&mut self) {
        self.volume_used = self.drive.as_deref().and_then(|d| volume_used(d).ok());
        self.detail = None;
        self.scan_ended();
    }

    /// Returns the folder the window wants to see.
    fn publish(&mut self, tree: &Tree, stats: &ScanStats, state: State) -> NodeId {
        let (focus, arrangement, hover, paths, search, search_is_new, detail, refresh) = {
            let mut request = lock(&self.shared.request);
            (
                request.focus,
                request.arrangement,
                request.hover.take(),
                std::mem::take(&mut request.paths),
                request.search.clone(),
                std::mem::take(&mut request.search_is_new),
                request.detail,
                std::mem::take(&mut request.refresh),
            )
        };
        let scanning = state == State::Scanning;
        let moved = focus != self.focus;
        let rearranged = Some(arrangement) != self.arrangement;
        let due = |last: Option<Instant>, interval| {
            moved || last.is_none_or(|t| scanning && t.elapsed() >= interval)
        };

        let mut update = Update::default();
        let info_is_due = refresh || due(self.last_info, INFO_INTERVAL);
        if detail != self.detail || info_is_due {
            update.detail = detail
                .filter(|&node| !tree.is_removed(node))
                .map(|node| self.detail(tree, node));
            self.detail = detail;
        }
        if info_is_due {
            update.info = Some(self.info(tree, stats, focus, state));
            self.last_info = Some(Instant::now());
        }
        update.hover = hover.map(|key| describe(tree, key));
        update.paths = paths
            .into_iter()
            .filter(|(_, node)| !tree.is_removed(*node))
            .map(|(purpose, node)| (purpose, self.detail(tree, node)))
            .collect();
        let searching = !search.is_empty()
            && (search_is_new
                || self
                    .last_search
                    .is_none_or(|t| scanning && t.elapsed() >= SEARCH_INTERVAL));
        if searching {
            update.found = Some(find(tree, &search));
            self.last_search = Some(Instant::now());
        }
        if rearranged || due(self.last_scene, SCENE_INTERVAL) {
            let unread = self
                .volume_used
                .map_or(0, |used| used.saturating_sub(tree.allocated(Tree::ROOT)));
            let options = ViewOptions {
                budget: arrangement.budget,
                unread,
                finished: !scanning,
                flat: arrangement.flat,
                now: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX)),
            };
            let layout = match arrangement.view {
                View::Boxes => layout_boxes,
                View::Cloud => layout_cloud,
                View::Tree => layout_tree,
            };
            let mut scene = layout(tree, focus, &options);
            scene.sort_points();
            update.scene = Some(Arc::new(scene));
            self.last_scene = Some(Instant::now());
        }
        self.focus = focus;
        self.arrangement = Some(arrangement);

        let has_news = update.scene.is_some()
            || update.info.is_some()
            || update.hover.is_some()
            || update.found.is_some()
            || update.detail.is_some()
            || !update.paths.is_empty();
        if has_news {
            {
                let mut pending = lock(&self.shared.update);
                pending.scene = update.scene.or(pending.scene.take());
                pending.info = update.info.or(pending.info.take());
                pending.hover = update.hover.or(pending.hover.take());
                pending.found = update.found.or(pending.found.take());
                pending.detail = update.detail.or(pending.detail.take());
                pending.paths.append(&mut update.paths);
            }
            (self.shared.wake)();
        }
        focus
    }

    fn detail(&self, tree: &Tree, node: NodeId) -> Detail {
        let path = tree.path(node);
        Detail {
            node,
            parent: tree.parent(node),
            is_root: node == Tree::ROOT,
            name: tree.name(node).to_string_lossy().into_owned(),
            is_dir: tree.kind(node) == EntryKind::Dir,
            bytes: tree.allocated(node),
            files: tree.totals(node).map_or(0, |t| t.files),
            logical: tree.logical(node),
            modified: tree.modified(node),
            risk: self.guard.check(&path),
            path,
        }
    }

    fn info(&self, tree: &Tree, stats: &ScanStats, focus: NodeId, state: State) -> Info {
        let mut crumbs = vec![(focus, tree.name(focus).to_string_lossy().into_owned())];
        let mut dir = focus;
        while let Some(parent) = tree.parent(dir) {
            crumbs.push((parent, tree.name(parent).to_string_lossy().into_owned()));
            dir = parent;
        }
        crumbs.reverse();
        crumbs[0].1 = display_path(&crumbs[0].1);

        let (dirs, files): (Vec<_>, Vec<_>) = tree
            .children(focus)
            .filter(|&c| tree.kind(c) != EntryKind::Link)
            .partition(|&c| tree.kind(c) == EntryKind::Dir);
        let lists_folders = !dirs.is_empty();
        let mut rows: Vec<Row> = largest(tree, if lists_folders { dirs } else { files.clone() })
            .into_iter()
            .map(|id| Row {
                node: Some(id),
                dir: (tree.kind(id) == EntryKind::Dir).then_some(id),
                name: tree.name(id).to_string_lossy().into_owned(),
                bytes: tree.allocated(id),
                by_type: by_type(tree, id),
            })
            .collect();
        if lists_folders && !files.is_empty() {
            let mut by_type = [0; FileType::COUNT];
            for &file in &files {
                by_type[tree.file_type(file) as usize] += tree.allocated(file);
            }
            rows.push(Row {
                node: None,
                dir: None,
                name: text::own_files(files.len() as u64),
                bytes: by_type.iter().sum(),
                by_type,
            });
            rows.sort_by_key(|r| std::cmp::Reverse(r.bytes));
        }

        let mut notes = Vec::new();
        if state != State::Scanning {
            if state == State::Done
                && focus == Tree::ROOT
                && let Some(used) = self.volume_used
            {
                notes.push(text::unaccounted(used, tree.allocated(Tree::ROOT)));
            }
            let unreadable = stats.denied + stats.failed;
            if unreadable > 0 {
                notes.push(text::unreadable(unreadable));
            }
        }
        Info {
            state,
            crumbs,
            bytes: tree.allocated(focus),
            files: tree.totals(focus).map_or(0, |t| t.files),
            rows,
            lists_folders,
            notes,
        }
    }
}

fn largest(tree: &Tree, mut ids: Vec<NodeId>) -> Vec<NodeId> {
    let key = |&id: &NodeId| (std::cmp::Reverse(tree.allocated(id)), id);
    if ids.len() > MAX_ROWS {
        ids.select_nth_unstable_by_key(MAX_ROWS, key);
        ids.truncate(MAX_ROWS);
    }
    ids.sort_by_key(key);
    ids
}

fn find(tree: &Tree, text: &str) -> Found {
    let result = search(tree, text, MAX_HITS);
    let rows = result.hits.into_iter().map(|id| {
        let is_dir = tree.kind(id) == EntryKind::Dir;
        Row {
            node: Some(id),
            dir: if is_dir { Some(id) } else { tree.parent(id) },
            name: tree.name(id).to_string_lossy().into_owned(),
            bytes: tree.allocated(id),
            by_type: by_type(tree, id),
        }
    });
    Found {
        text: text.to_owned(),
        total: result.total,
        rows: rows.collect(),
    }
}

fn by_type(tree: &Tree, id: NodeId) -> [u64; FileType::COUNT] {
    tree.totals(id).map_or_else(
        || {
            let mut by_type = [0; FileType::COUNT];
            by_type[tree.file_type(id) as usize] = tree.allocated(id);
            by_type
        },
        |t| t.allocated_by_type,
    )
}

fn describe(tree: &Tree, key: PointKey) -> Hover {
    let (title, dir) = match key {
        PointKey::File(file) => {
            let mut size = text::size(tree.allocated(file));
            let logical = text::size(tree.logical(file));
            if logical != size {
                size = text::size_and_length(&size, &logical);
            }
            let name = tree.name(file).to_string_lossy().into_owned();
            let dir = tree.parent(file).unwrap_or(Tree::ROOT);
            (format!("{name}, {size}"), dir)
        }
        PointKey::Rest(dir) => (String::new(), dir),
    };
    Hover {
        key,
        title,
        path: display_path(&tree.path(dir).to_string_lossy()),
    }
}

fn display_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    const BOXES: Arrangement = Arrangement {
        view: View::Boxes,
        flat: false,
        budget: 1000,
    };

    fn start(root: &Path) -> Worker {
        Worker::start(root.to_owned(), BOXES, || {})
    }

    /// Collects updates until `done` accepts what has arrived so far.
    fn wait(worker: &Worker, done: impl Fn(&Update) -> bool) -> Update {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut all = Update::default();
        loop {
            let new = worker.take();
            all.scene = new.scene.or(all.scene);
            all.info = new.info.or(all.info);
            all.hover = new.hover.or(all.hover);
            all.found = new.found.or(all.found);
            all.detail = new.detail.or(all.detail);
            if done(&all) {
                return all;
            }
            assert!(Instant::now() < deadline, "timed out with {all:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn state(update: &Update) -> Option<&State> {
        update.info.as_ref().map(|i| &i.state)
    }

    #[test]
    fn finishes_with_scene_and_info() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub").join("film.mp4"), vec![0; 50_000]).unwrap();
        fs::write(tmp.path().join("a.zip"), vec![0; 9_000]).unwrap();
        let worker = start(tmp.path());
        let update = wait(&worker, |u| {
            state(u) == Some(&State::Done) && u.scene.is_some()
        });
        let info = update.info.unwrap();
        assert_eq!((info.files, info.crumbs.len()), (2, 1));
        assert_eq!(info.rows[0].name, "sub");
        assert_eq!(
            info.rows[0].by_type[FileType::Video as usize],
            info.rows[0].bytes
        );
        assert_eq!(info.rows[1].name, crate::text::own_files(1));
        assert_eq!(update.scene.unwrap().points.len(), 2);
    }

    #[test]
    fn open_and_hover_answer_after_the_scan() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub").join("film.mp4"), vec![0; 50_000]).unwrap();
        let worker = start(tmp.path());
        let first = wait(&worker, |u| {
            state(u) == Some(&State::Done) && u.scene.is_some()
        });
        let sub = first.info.unwrap().rows[0].dir.unwrap();
        worker.open(sub);
        let second = wait(&worker, |u| {
            u.scene.as_ref().is_some_and(|s| s.focus == sub)
        });
        let second = wait(&worker, |_| true).info.or(second.info).unwrap();
        assert_eq!(second.crumbs.last().unwrap().1, "sub");
        assert_eq!(
            (second.rows[0].name.as_str(), second.rows[0].dir),
            ("film.mp4", None)
        );

        let key = first.scene.unwrap().points[0].key;
        worker.hover(key);
        let hover = wait(&worker, |u| u.hover.is_some()).hover.unwrap();
        assert_eq!(hover.key, key);
        assert!(hover.title.starts_with("film.mp4"), "{}", hover.title);
        assert!(hover.path.ends_with("sub"), "{}", hover.path);
    }

    #[test]
    fn asking_twice_gets_two_answers() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("film.mp4"), "x").unwrap();
        let worker = start(tmp.path());
        let first = wait(&worker, |u| {
            state(u) == Some(&State::Done) && u.scene.is_some()
        });
        let key = first.scene.unwrap().points[0].key;
        for _ in 0..2 {
            worker.hover(key);
            wait(&worker, |u| u.hover.is_some());
        }
    }

    #[test]
    fn arrange_changes_the_view_during_and_after_the_scan() {
        for finished in [false, true] {
            let worker = start(Path::new(r"C:\Windows\System32\drivers"));
            wait(&worker, |u| {
                u.scene.is_some() && (!finished || state(u) == Some(&State::Done))
            });
            for view in [View::Cloud, View::Tree, View::Boxes] {
                worker.arrange(Arrangement { view, ..BOXES });
                wait(&worker, |u| {
                    u.scene.as_ref().is_some_and(|s| s.view == view)
                });
            }
            worker.arrange(Arrangement {
                budget: 50,
                ..BOXES
            });
            let few = |u: &Update| u.scene.as_ref().is_some_and(|s| s.points.len() <= 50);
            wait(&worker, few);
        }
    }

    #[test]
    fn removed_files_disappear_everywhere() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub").join("film.mp4"), vec![0; 50_000]).unwrap();
        fs::write(tmp.path().join("a.zip"), vec![0; 9_000]).unwrap();
        let worker = start(tmp.path());
        let first = wait(&worker, |u| {
            state(u) == Some(&State::Done) && u.scene.is_some()
        });
        let sub = first.info.unwrap().rows[0].dir.unwrap();
        worker.detail(sub);
        let detail = wait(&worker, |u| u.detail.is_some()).detail.unwrap();
        assert_eq!(
            (detail.name.as_str(), detail.files, detail.is_dir),
            ("sub", 1, true)
        );
        assert!(detail.path.ends_with("sub") && detail.risk.is_none());

        // The folder itself is open while it is removed.
        worker.open(sub);
        wait(&worker, |u| {
            u.scene.as_ref().is_some_and(|s| s.focus == sub)
        });
        worker.remove(sub);
        let after = wait(&worker, |u| {
            u.scene.as_ref().is_some_and(|s| s.focus == Tree::ROOT) && u.info.is_some()
        });
        let info = after.info.unwrap();
        assert_eq!((info.files, info.rows.len()), (1, 1));
        worker.search("film");
        assert_eq!(wait(&worker, |u| u.found.is_some()).found.unwrap().total, 0);
    }

    #[test]
    fn repeated_search_is_answered_again() {
        let tmp = tempdir().unwrap();
        fs::write(tmp.path().join("film.mp4"), "x").unwrap();
        let worker = start(tmp.path());
        wait(&worker, |u| state(u) == Some(&State::Done));
        for _ in 0..20 {
            worker.search("film");
            wait(&worker, |u| u.found.is_some());
            worker.search("");
        }
    }

    #[test]
    fn finds_files_and_their_paths() {
        let tmp = tempdir().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub").join("Film.mp4"), vec![0; 50_000]).unwrap();
        let worker = start(tmp.path());
        worker.search("film");
        // Asked during the scan or not, the final answer has to be complete.
        let update = wait(&worker, |u| {
            state(u) == Some(&State::Done) && u.found.as_ref().is_some_and(|f| f.total == 1)
        });
        let row = update.found.unwrap().rows.remove(0);
        assert_eq!(row.name, "Film.mp4");
        assert_ne!(row.dir, row.node);
        worker.path(Purpose::Copy, row.node.unwrap());
        worker.path(Purpose::Show, row.dir.unwrap());
        let mut paths = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while paths.len() < 2 && Instant::now() < deadline {
            paths.append(&mut worker.take().paths);
        }
        assert_eq!((paths[0].0, paths[1].0), (Purpose::Copy, Purpose::Show));
        assert!(paths[0].1.path.ends_with(r"sub\Film.mp4") && paths[1].1.path.ends_with("sub"));
    }

    #[test]
    fn missing_folder_reports_failure() {
        let tmp = tempdir().unwrap();
        let worker = start(&tmp.path().join("nowhere"));
        let update = wait(&worker, |u| u.info.is_some());
        assert!(matches!(state(&update), Some(State::Failed(m)) if m.contains("nowhere")));
    }

    #[test]
    fn drop_during_scan_returns_quickly() {
        let worker = start(Path::new(r"C:\Windows"));
        wait(&worker, |u| u.info.is_some());
        let started = Instant::now();
        drop(worker);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stop_keeps_what_was_found() {
        let worker = start(Path::new(r"C:\Windows"));
        wait(&worker, |u| u.scene.is_some());
        worker.stop();
        let update = wait(&worker, |u| state(u) == Some(&State::Stopped));
        assert!(!update.info.unwrap().rows.is_empty());
    }
}
