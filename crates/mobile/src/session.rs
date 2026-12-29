//! One scanned folder or photo library, and the requests of the app about it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;
use winanalyzer_core::{
    DirBatch, EntryKind, FileType, LabelText, NodeId, PointKey, ReadStatus, ScanOptions, ScanStats,
    Scene, Tree, ViewOptions, layout_boxes, layout_cloud, layout_tree, scan,
};

use crate::stage::{Buffers, Hit, Input, Output, Stage, label_places};
use crate::{MAX_POINTS, lock};

/// How often the picture grows during a scan.
const GROWTH: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Session {
    state: Mutex<State>,
    stage: Mutex<Stage>,
    cancel: AtomicBool,
    /// Counts the pictures that were asked for. Only the last one is shown.
    asked: AtomicU64,
}

#[derive(Default)]
struct State {
    tree: Option<Tree>,
    progress: Progress,
    view: ViewName,
    items: Vec<Item>,
    /// Position in `items` for each file of a photo library.
    item_of: HashMap<NodeId, usize>,
    /// Describes the picture on the stage.
    scene: serde_json::Value,
}

#[derive(Clone, Default, Serialize)]
struct Progress {
    files: u64,
    bytes: u64,
    /// Folders that could not be read.
    unreadable: u64,
    done: bool,
    failed: bool,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ViewName {
    #[default]
    Cloud,
    Boxes,
    Tree,
}

/// A photo or video. The groups become the folders of the library.
#[derive(Clone, Deserialize)]
struct Item {
    asset: String,
    name: String,
    group: String,
    year: String,
    bytes: u64,
    modified: u32,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Request {
    /// Reads a folder in the background.
    Scan {
        path: PathBuf,
        view: ViewName,
    },
    /// Adds photos. With `show`, they appear in the picture; `done` says that these were all.
    Library {
        title: String,
        items: Vec<Item>,
        show: bool,
        done: bool,
    },
    Poll,
    /// Arranges the picture in the background.
    Show {
        view: ViewName,
        folder: usize,
    },
    Scene,
    /// The largest files below a folder, or its direct contents.
    List {
        folder: usize,
        contents: bool,
        file_type: Option<usize>,
        limit: usize,
    },
    Pick {
        x: f32,
        y: f32,
    },
    Detail {
        id: usize,
    },
    Select {
        ids: Vec<usize>,
    },
    /// Deletes files for good.
    Delete {
        ids: Vec<usize>,
    },
    /// Takes photos out of the picture that the system has deleted.
    Remove {
        ids: Vec<usize>,
    },
}

#[derive(Serialize)]
struct Row {
    id: usize,
    name: String,
    folder: bool,
    bytes: u64,
    files: u64,
    modified: u32,
    #[serde(rename = "type")]
    file_type: usize,
    /// Name of the folder around it.
    parent: String,
    path: String,
    asset: Option<String>,
}

pub fn error(text: &str) -> String {
    json!({ "error": text }).to_string()
}

impl Session {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn frame(&self, input: &Input, buffers: Buffers) -> Output {
        lock(&self.stage).frame(input, buffers)
    }

    pub fn call(self: &Arc<Self>, request: &str) -> String {
        match serde_json::from_str(request) {
            Ok(request) => self.answer(request).to_string(),
            Err(e) => error(&e.to_string()),
        }
    }

    fn answer(self: &Arc<Self>, request: Request) -> serde_json::Value {
        match request {
            Request::Scan { path, view } => {
                lock(&self.state).view = view;
                let session = Arc::clone(self);
                thread::spawn(move || session.scan(&path));
                json!({})
            }
            Request::Library {
                title,
                items,
                show,
                done,
            } => {
                let mut state = lock(&self.state);
                state.items.extend(items);
                state.progress = Progress {
                    files: state.items.len() as u64,
                    bytes: state.items.iter().map(|i| i.bytes).sum(),
                    done,
                    ..Progress::default()
                };
                if show || done {
                    let (tree, item_of) = library(&title, &state.items);
                    (state.tree, state.item_of) = (Some(tree), item_of);
                    self.arrange(&mut state, Tree::ROOT);
                }
                json!({})
            }
            Request::Poll => json!(lock(&self.state).progress),
            Request::Show { view, folder } => {
                let number = self.asked.fetch_add(1, Ordering::Relaxed) + 1;
                let session = Arc::clone(self);
                thread::spawn(move || {
                    let mut state = lock(&session.state);
                    state.view = view;
                    // During a scan, the next step of the scan shows the new view.
                    let dir = state.tree.as_ref().and_then(|t| {
                        let id = t.node(folder)?;
                        (t.kind(id) == EntryKind::Dir).then_some(id)
                    });
                    if session.asked.load(Ordering::Relaxed) == number
                        && let Some(dir) = dir
                    {
                        session.arrange(&mut state, dir);
                    }
                });
                json!({})
            }
            Request::Scene => lock(&self.state).scene.clone(),
            Request::List {
                folder,
                contents,
                file_type,
                limit,
            } => {
                let state = lock(&self.state);
                let rows = state.list(folder, contents, file_type, limit);
                json!(rows)
            }
            Request::Pick { x, y } => {
                let (id, folder) = match lock(&self.stage).pick(x, y) {
                    None => return json!(null),
                    Some(Hit::File(id)) => (id, false),
                    Some(Hit::Folder(id)) => (id, true),
                };
                json!({ "id": id.index(), "folder": folder })
            }
            Request::Detail { id } => {
                let state = lock(&self.state);
                let row = state
                    .tree
                    .as_ref()
                    .and_then(|t| Some(state.row(t, t.node(id)?)));
                json!(row)
            }
            Request::Select { ids } => {
                let state = lock(&self.state);
                let ids = ids.into_iter().filter_map(|i| state.tree.as_ref()?.node(i));
                let ids: HashSet<NodeId> = ids.collect();
                lock(&self.stage).select(ids);
                json!({})
            }
            Request::Delete { ids } => {
                let deleted = self.delete(&ids);
                json!({ "deleted": deleted })
            }
            Request::Remove { ids } => {
                lock(&self.state).remove(&ids);
                json!({})
            }
        }
    }

    fn scan(&self, root: &Path) {
        let mut shown: Option<Instant> = None;
        let result = scan(
            root,
            &ScanOptions::default(),
            &self.cancel,
            &mut |tree, stats| {
                let mut state = lock(&self.state);
                state.progress = progress(tree, stats, false);
                if shown.is_none_or(|t| t.elapsed() >= GROWTH) {
                    let turn = shown.is_none();
                    self.present(&mut state, tree, Tree::ROOT, false, turn);
                    shown = Some(Instant::now());
                }
                None
            },
        );
        if self.cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut state = lock(&self.state);
        match result {
            Ok(result) => {
                state.progress = progress(&result.tree, &result.stats, true);
                state.tree = Some(result.tree);
                self.arrange(&mut state, Tree::ROOT);
            }
            Err(_) => {
                state.progress.failed = true;
                state.progress.done = true;
            }
        }
    }

    fn arrange(&self, state: &mut State, dir: NodeId) {
        if let Some(tree) = state.tree.take() {
            self.present(state, &tree, dir, true, true);
            state.tree = Some(tree);
        }
    }

    fn present(&self, state: &mut State, tree: &Tree, dir: NodeId, finished: bool, turn: bool) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let options = ViewOptions {
            budget: MAX_POINTS - 2_000,
            unread: 0,
            finished,
            flat: false,
            now: now.map_or(0, |d| d.as_secs().try_into().unwrap_or(u32::MAX)),
        };
        let scene = match state.view {
            ViewName::Cloud => layout_cloud(tree, dir, &options),
            ViewName::Boxes => layout_boxes(tree, dir, &options),
            ViewName::Tree => layout_tree(tree, dir, &options),
        };
        state.scene = describe(tree, &scene);
        // While a library loads, its files get new ids each time. Their place in the list stays.
        let key = |key: PointKey| match key {
            PointKey::File(id) => state.item_of.get(&id).map_or(id.index(), |i| *i) as u64,
            PointKey::Rest(id) => 1 << 40 | id.index() as u64,
        };
        lock(&self.stage).set(&scene, key, turn);
    }

    /// Deletes files that are still as the scan has found them. Never folders or links.
    fn delete(&self, ids: &[usize]) -> Vec<usize> {
        // Deleting can take a while, and the picture should keep moving meanwhile.
        let files: Vec<(usize, PathBuf, u64, u32)> = {
            let state = lock(&self.state);
            let Some(tree) = state.tree.as_ref().filter(|_| state.items.is_empty()) else {
                return Vec::new();
            };
            ids.iter()
                .filter_map(|&i| {
                    let id = tree
                        .node(i)
                        .filter(|&id| tree.kind(id) == EntryKind::File)?;
                    Some((i, tree.path(id), tree.logical(id), tree.modified(id)))
                })
                .collect()
        };
        let deleted: Vec<usize> = files
            .into_iter()
            .filter(|(_, path, bytes, modified)| {
                is_unchanged(path, *bytes, *modified) && fs::remove_file(path).is_ok()
            })
            .map(|(i, ..)| i)
            .collect();
        lock(&self.state).remove(&deleted);
        deleted
    }
}

impl State {
    fn remove(&mut self, ids: &[usize]) {
        let Some(tree) = &mut self.tree else {
            return;
        };
        for &i in ids {
            // The app only offers single files.
            if let Some(id) = tree.node(i).filter(|&id| tree.kind(id) == EntryKind::File) {
                tree.remove(id);
            }
        }
        let totals = tree.totals(Tree::ROOT);
        self.progress.files = totals.map_or(0, |t| t.files);
        self.progress.bytes = totals.map_or(0, |t| t.allocated);
    }

    fn list(
        &self,
        folder: usize,
        contents: bool,
        file_type: Option<usize>,
        limit: usize,
    ) -> Vec<Row> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let Some(dir) = tree.node(folder) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut open = vec![dir];
        while let Some(dir) = open.pop() {
            for id in tree.children(dir) {
                let is_dir = tree.kind(id) == EntryKind::Dir;
                if is_dir && !contents {
                    open.push(id);
                } else if is_dir && file_type.is_none() && tree.allocated(id) > 0
                    || tree.kind(id) == EntryKind::File
                        && file_type.is_none_or(|t| t == tree.file_type(id) as usize)
                {
                    found.push(id);
                }
            }
        }
        found.sort_by_key(|&id| (std::cmp::Reverse(tree.allocated(id)), id));
        found.truncate(limit);
        found.into_iter().map(|id| self.row(tree, id)).collect()
    }

    fn row(&self, tree: &Tree, id: NodeId) -> Row {
        let name = |id| tree.name(id).to_string_lossy().into_owned();
        let item = self.item_of.get(&id).map(|&i| &self.items[i]);
        Row {
            id: id.index(),
            name: name(id),
            folder: tree.kind(id) == EntryKind::Dir,
            bytes: tree.allocated(id),
            files: tree.totals(id).map_or(1, |t| t.files),
            modified: tree.modified(id),
            file_type: tree.file_type(id) as usize,
            parent: match (item, tree.parent(id)) {
                (Some(item), _) => item.group.clone(),
                (None, Some(parent)) if parent != Tree::ROOT => name(parent),
                _ => String::new(),
            },
            path: tree.path(id).to_string_lossy().into_owned(),
            asset: item.map(|i| i.asset.clone()),
        }
    }
}

fn is_unchanged(path: &Path, bytes: u64, modified: u32) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| {
        let time = meta.modified().ok();
        let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        meta.is_file()
            && meta.len() == bytes
            && time.map_or(0, |t| u32::try_from(t.as_secs()).unwrap_or(u32::MAX)) == modified
    })
}

fn progress(tree: &Tree, stats: &ScanStats, done: bool) -> Progress {
    let totals = tree.totals(Tree::ROOT);
    Progress {
        files: totals.map_or(0, |t| t.files),
        bytes: totals.map_or(0, |t| t.allocated),
        unreadable: stats.denied + stats.failed,
        done,
        failed: false,
    }
}

/// Names of years with the positions of their photos.
type Years<'a> = Vec<(&'a str, Vec<usize>)>;

/// Arranges photos in folders: one for each group, with one for each year in it.
fn library(title: &str, items: &[Item]) -> (Tree, HashMap<NodeId, usize>) {
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let batch = |names: &[&str]| {
        let mut batch = DirBatch::new();
        for name in names {
            batch.push(&units(name), EntryKind::Dir, 0, 0, 0);
        }
        batch.status = ReadStatus::Complete;
        batch
    };
    let mut groups: Vec<(&str, Years)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let group = position(&mut groups, &item.group);
        let year = position(&mut groups[group].1, &item.year);
        groups[group].1[year].1.push(i);
    }

    let mut tree = Tree::new(Path::new(title));
    let mut item_of = HashMap::with_capacity(items.len());
    let names: Vec<&str> = groups.iter().map(|g| g.0).collect();
    tree.insert(Tree::ROOT, &batch(&names));
    let dirs: Vec<NodeId> = tree.children(Tree::ROOT).collect();
    for (dir, (_, years)) in dirs.into_iter().zip(&groups) {
        let names: Vec<&str> = years.iter().map(|y| y.0).collect();
        tree.insert(dir, &batch(&names));
        let dirs: Vec<NodeId> = tree.children(dir).collect();
        for (dir, (_, members)) in dirs.into_iter().zip(years) {
            let mut files = DirBatch::new();
            for &i in members {
                let item = &items[i];
                let (name, bytes) = (units(&item.name), item.bytes);
                files.push(&name, EntryKind::File, bytes, bytes, item.modified);
            }
            files.status = ReadStatus::Complete;
            tree.insert(dir, &files);
            item_of.extend(tree.children(dir).zip(members.iter().copied()));
        }
    }
    (tree, item_of)
}

/// Index of the entry with this name, which is added if there is none.
fn position<'a, T: Default>(list: &mut Vec<(&'a str, T)>, name: &'a str) -> usize {
    list.iter().position(|e| e.0 == name).unwrap_or_else(|| {
        list.push((name, T::default()));
        list.len() - 1
    })
}

fn describe(tree: &Tree, scene: &Scene) -> serde_json::Value {
    let name = |id| tree.name(id).to_string_lossy().into_owned();
    let mut path: Vec<_> = std::iter::successors(Some(scene.focus), |&id| tree.parent(id))
        .map(|id| json!({ "id": id.index(), "name": name(id) }))
        .collect();
    path.reverse();
    let labels: Vec<_> = label_places(scene)
        .map(|(text, bytes, _)| match text {
            LabelText::Folder(id, name) => {
                json!({ "folder": id.index(), "text": name, "bytes": bytes })
            }
            LabelText::Type(t) => json!({ "type": t as usize, "bytes": bytes }),
            LabelText::New => json!({ "text": "new" }),
            LabelText::Old => json!({ "text": "old" }),
        })
        .collect();
    let totals = tree.totals(scene.focus);
    json!({
        "path": path,
        "labels": labels,
        "files": totals.map_or(0, |t| t.files),
        "bytes": totals.map_or(0, |t| t.allocated),
        "types": totals.map_or([0; FileType::COUNT], |t| t.allocated_by_type),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::BALL_MIDDLE;
    use crate::{MAX_LABELS, MAX_LINES};
    use serde_json::Value;

    fn call(s: &Arc<Session>, request: Value) -> Value {
        let answer: Value = serde_json::from_str(&s.call(&request.to_string())).unwrap();
        assert!(answer.get("error").is_none(), "{request}: {answer}");
        answer
    }

    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("Trip");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("film.mp4"), vec![1; 900_000]).unwrap();
        fs::write(sub.join("photo.jpg"), vec![1; 300_000]).unwrap();
        fs::write(dir.path().join("notes.txt"), vec![1; 50_000]).unwrap();
        dir
    }

    fn scanned(dir: &Path, view: &str) -> Arc<Session> {
        let s = Arc::<Session>::default();
        call(&s, json!({ "op": "scan", "path": dir, "view": view }));
        let start = Instant::now();
        while call(&s, json!({ "op": "poll" }))["done"] != true {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
        s
    }

    fn files(s: &Arc<Session>) -> Vec<Value> {
        let request = json!({ "op": "list", "folder": 0, "contents": false, "limit": 100 });
        call(s, request).as_array().unwrap().clone()
    }

    fn id(rows: &[Value], name: &str) -> u64 {
        let row = rows.iter().find(|r| r["name"] == name);
        row.unwrap_or_else(|| panic!("{name} is missing"))["id"]
            .as_u64()
            .unwrap()
    }

    struct Memory(Vec<f32>, Vec<i32>, Vec<f32>, Vec<f32>);

    impl Memory {
        fn new() -> Memory {
            Memory(
                vec![0.0; 4 * MAX_POINTS],
                vec![0; MAX_POINTS],
                vec![0.0; 4 * MAX_LINES],
                vec![0.0; 2 * MAX_LABELS],
            )
        }

        fn frame(&mut self, s: &Session, input: Input) -> Output {
            let input = Input {
                width: 400.0,
                height: 360.0,
                seconds: 0.05,
                highlight: 8,
                ..input
            };
            let buffers = Buffers {
                transforms: &mut self.0,
                colors: &mut self.1,
                lines: &mut self.2,
                labels: &mut self.3,
            };
            s.frame(&input, buffers)
        }

        fn middle(&self, i: usize) -> (f32, f32) {
            let [scale, _, left, top] = self.0[4 * i..4 * i + 4] else {
                unreachable!()
            };
            (left + scale * BALL_MIDDLE, top + scale * BALL_MIDDLE)
        }

        fn settle(&mut self, s: &Session) -> Output {
            for _ in 0..200 {
                let out = self.frame(s, Input::default());
                if out.moving == 0 {
                    return out;
                }
            }
            panic!("keeps moving");
        }
    }

    #[test]
    fn scans_and_lists_the_largest_files_first() {
        let dir = folder();
        let s = scanned(dir.path(), "cloud");
        let rows = files(&s);
        let names: Vec<_> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["film.mp4", "photo.jpg", "notes.txt"]);
        assert_eq!(rows[0]["parent"], "Trip");
        let only =
            json!({ "op": "list", "folder": 0, "contents": false, "file_type": 1, "limit": 9 });
        assert_eq!(call(&s, only).as_array().unwrap().len(), 1);
        let contents = json!({ "op": "list", "folder": 0, "contents": true, "limit": 9 });
        assert_eq!(call(&s, contents)[0]["folder"], true);
    }

    #[test]
    fn a_missing_folder_is_reported() {
        let s = scanned(Path::new("/does/not/exist"), "cloud");
        assert_eq!(call(&s, json!({ "op": "poll" }))["failed"], true);
    }

    #[test]
    fn everything_is_on_the_screen_and_can_be_picked() {
        let dir = folder();
        for view in ["cloud", "boxes", "tree"] {
            let s = scanned(dir.path(), view);
            let mut memory = Memory::new();
            let out = memory.settle(&s);
            assert!(out.points >= 3, "{view}: {out:?}");
            assert_eq!(out.lines > 0, view == "boxes");
            for i in 0..out.points as usize {
                let (x, y) = memory.middle(i);
                assert!(
                    (0.0..400.0).contains(&x) && (0.0..360.0).contains(&y),
                    "{view}"
                );
            }
            let last = out.points as usize - 1;
            let (x, y) = memory.middle(last);
            assert!(call(&s, json!({ "op": "pick", "x": x, "y": y }))["id"].is_u64());
            assert!(call(&s, json!({ "op": "pick", "x": -90.0, "y": -90.0 })).is_null());
        }
    }

    #[test]
    fn an_opened_folder_fills_the_screen() {
        let dir = folder();
        for name in ["Before", "Later"] {
            fs::create_dir(dir.path().join(name)).unwrap();
            fs::write(dir.path().join(name).join("a.zip"), vec![1; 400_000]).unwrap();
        }
        let s = scanned(dir.path(), "boxes");
        let mut memory = Memory::new();
        memory.settle(&s);
        let contents = json!({ "op": "list", "folder": 0, "contents": true, "limit": 9 });
        let rows = call(&s, contents);
        for name in ["Trip", "Before", "Later"] {
            let folder = id(rows.as_array().unwrap(), name);
            let version = memory.frame(&s, Input::default()).version;
            call(
                &s,
                json!({ "op": "show", "view": "boxes", "folder": folder }),
            );
            while memory.frame(&s, Input::default()).version == version {
                thread::sleep(Duration::from_millis(2));
            }
            let out = memory.settle(&s);
            // The corners of the opened folder and everything in it.
            let bright = &memory.2[..4 * out.bright_lines as usize];
            for end in bright.chunks(2) {
                let inside = (0.0..400.0).contains(&end[0]) && (0.0..360.0).contains(&end[1]);
                assert!(inside, "{name}: {end:?}");
            }
            let width = |i: usize| {
                let values = bright.chunks(2).map(|e| e[i]);
                let range = values.fold((f32::MAX, 0f32), |r, v| (r.0.min(v), r.1.max(v)));
                range.1 - range.0
            };
            assert!(width(0) > 200.0 || width(1) > 180.0, "{name} is too small");
        }
    }

    #[test]
    fn zooming_keeps_the_place_between_the_fingers() {
        let dir = folder();
        let s = scanned(dir.path(), "boxes");
        let mut memory = Memory::new();
        memory.settle(&s);
        let label = |m: &Memory| (m.3[0], m.3[1]);
        let before = label(&memory);
        let input = Input {
            zoom: 1.5,
            focal_x: before.0,
            focal_y: before.1,
            ..Input::default()
        };
        memory.frame(&s, input);
        let after = label(&memory);
        let distance = (after.0 - before.0).hypot(after.1 - before.1);
        assert!(distance < 12.0, "{before:?} {after:?}");
    }

    #[test]
    fn deletes_only_chosen_files_and_updates_the_totals() {
        let dir = folder();
        let s = scanned(dir.path(), "cloud");
        let film = id(&files(&s), "film.mp4");
        let answer = call(&s, json!({ "op": "delete", "ids": [film] }));
        assert_eq!(answer["deleted"], json!([film]));
        assert!(!dir.path().join("Trip/film.mp4").exists());
        assert!(dir.path().join("Trip/photo.jpg").exists());
        assert_eq!(files(&s).len(), 2);
        assert_eq!(call(&s, json!({ "op": "poll" }))["files"], 2);
        // A second request for the same file does nothing.
        let answer = call(&s, json!({ "op": "delete", "ids": [film, 99_999] }));
        assert_eq!(answer["deleted"], json!([]));
    }

    #[test]
    fn changed_files_and_folders_are_never_deleted() {
        let dir = folder();
        let s = scanned(dir.path(), "cloud");
        let photo = id(&files(&s), "photo.jpg");
        let contents = json!({ "op": "list", "folder": 0, "contents": true, "limit": 9 });
        let trip = id(call(&s, contents).as_array().unwrap(), "Trip");
        fs::write(dir.path().join("Trip/photo.jpg"), "something new").unwrap();
        let answer = call(&s, json!({ "op": "delete", "ids": [photo, trip, 0] }));
        assert_eq!(answer["deleted"], json!([]));
        assert!(dir.path().join("Trip/photo.jpg").exists());
        assert!(dir.path().join("Trip/film.mp4").exists());
    }

    fn item(i: usize, group: &str) -> Value {
        json!({
            "asset": format!("asset-{i}"), "name": format!("IMG_{i}.MOV"), "group": group,
            "year": (2020 + i % 3).to_string(), "bytes": 1000 * (i + 1), "modified": 1_700_000_000,
        })
    }

    #[test]
    fn libraries_have_groups_and_years_and_are_never_deleted_as_files() {
        let s = Arc::<Session>::default();
        let add = |items: Vec<Value>, done: bool| {
            let request = json!({
                "op": "library", "title": "Photos", "items": items, "show": true, "done": done,
            });
            call(&s, request);
        };
        add((0..5).map(|i| item(i, "Videos")).collect(), false);
        add((5..9).map(|i| item(i, "Selfies")).collect(), true);
        let rows = files(&s);
        assert_eq!((rows.len(), &rows[0]["asset"]), (9, &json!("asset-8")));
        assert_eq!(rows[0]["parent"], "Selfies");
        let scene = call(&s, json!({ "op": "scene" }));
        assert_eq!(
            (&scene["files"], &scene["bytes"]),
            (&json!(9), &json!(45_000))
        );

        let first = rows[0]["id"].clone();
        let answer = call(&s, json!({ "op": "delete", "ids": [first] }));
        assert_eq!(answer["deleted"], json!([]));
        call(&s, json!({ "op": "remove", "ids": [first] }));
        assert_eq!(files(&s).len(), 8);
    }

    /// Run with `cargo test --release -p winanalyzer-mobile -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn speed() {
        let s = Arc::<Session>::default();
        let groups = ["Videos", "Photos", "Live", "Screenshots"];
        let items: Vec<Value> = (0..100_000).map(|i| item(i, groups[i % 4])).collect();
        let request = json!({
            "op": "library", "title": "Photos", "items": items, "show": true, "done": true,
        });
        let start = Instant::now();
        call(&s, request);
        println!("100,000 photos arranged after {:?}", start.elapsed());
        let mut memory = Memory::new();
        memory.frame(&s, Input::default());
        let start = Instant::now();
        let points = (0..200).map(|_| memory.frame(&s, Input::default()).points);
        let points = points.max();
        println!("{points:?} points in {:?} per frame", start.elapsed() / 200);
        let start = Instant::now();
        files(&s);
        println!("listed after {:?}", start.elapsed());
    }

    #[test]
    fn nonsense_is_answered_with_an_error() {
        let s = Arc::<Session>::default();
        assert!(s.call("nonsense").contains("error"));
        assert!(files(&s).is_empty());
        assert!(call(&s, json!({ "op": "scene" })).is_null());
        assert_eq!(Memory::new().frame(&s, Input::default()).points, 0);
    }
}
