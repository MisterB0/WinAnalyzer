//! Decides which folders and files are worth drawing. Shared by all views.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::batch::EntryKind;
use crate::file_type::FileType;
use crate::tree::{NodeId, Tree};

/// A folder that is drawn. `P` is where the view puts it.
pub(crate) struct Folder<P> {
    pub dir: NodeId,
    pub place: P,
    /// 0 for the folder passed to [`choose`].
    pub level: i32,
    /// Whether subfolders of it are drawn as well.
    pub has_folders: bool,
    files: Vec<NodeId>,
    file_bytes: u64,
    /// Number of files that get a point of their own.
    shown: usize,
    /// Contents of subfolders that are not drawn.
    hidden_bytes: u64,
    hidden_files: u64,
}

pub(crate) struct Limits {
    /// Points for files and summaries together.
    pub points: usize,
    pub folders: usize,
}

/// Picks folders, largest first, and shares the points among their files.
///
/// `plan` places the subfolders of a folder. Those it leaves out are summarized, except for
/// `skip`, which is ignored altogether. The first folder of the result is `start`.
pub(crate) fn choose<P>(
    tree: &Tree,
    start: NodeId,
    place: P,
    limits: &Limits,
    skip: Option<NodeId>,
    mut plan: impl FnMut(NodeId, &mut P) -> Vec<(NodeId, P)>,
) -> Vec<Folder<P>> {
    let max_folders = limits.folders.clamp(1, limits.points.max(1));
    let mut folders: Vec<Folder<P>> = Vec::new();
    let mut places = vec![Some(place)];
    let mut queue = BinaryHeap::from([(tree.allocated(start), Reverse(start), 0, 0)]);
    while let Some((bytes, Reverse(dir), place_index, parent)) = queue.pop() {
        if folders.len() >= max_folders {
            let mut files = files_below(tree, dir);
            let mut bytes = bytes;
            if let Some(skip) = skip.filter(|&s| is_below(tree, s, dir)) {
                bytes -= tree.allocated(skip);
                files -= files_below(tree, skip);
            }
            folders[parent].hide(bytes, files);
            continue;
        }
        let mut place = places[place_index].take().expect("each place is used once");
        let index = folders.len();
        let level = if index == 0 {
            0
        } else {
            folders[parent].has_folders = true;
            folders[parent].level + 1
        };
        let mut planned = plan(dir, &mut place);
        let mut folder = Folder {
            dir,
            place,
            level,
            has_folders: false,
            files: Vec::new(),
            file_bytes: 0,
            shown: 0,
            hidden_bytes: 0,
            hidden_files: 0,
        };
        for id in tree.children(dir) {
            if tree.kind(id) == EntryKind::File {
                folder.files.push(id);
                folder.file_bytes += tree.allocated(id);
            }
        }
        if let Some(skip) = skip.filter(|&s| tree.parent(s) == Some(dir)) {
            planned.retain(|(sub, _)| *sub != skip);
        }
        let mut elsewhere_bytes = folder.file_bytes;
        let mut elsewhere_files = folder.files.len() as u64;
        // The skipped folder can be any number of levels further down.
        let skipped = skip.filter(|&s| is_below(tree, s, dir));
        let on_the_way =
            skipped.filter(|&s| !planned.iter().any(|(sub, _)| is_below(tree, s, *sub)));
        if let Some(skip) = on_the_way {
            elsewhere_bytes += tree.allocated(skip);
            elsewhere_files += files_below(tree, skip);
        }
        for (sub, place) in planned {
            elsewhere_bytes += tree.allocated(sub);
            elsewhere_files += files_below(tree, sub);
            queue.push((tree.allocated(sub), Reverse(sub), places.len(), index));
            places.push(Some(place));
        }
        folder.hide(
            bytes - elsewhere_bytes,
            files_below(tree, dir) - elsewhere_files,
        );
        folders.push(folder);
    }

    // Every folder may need one point for its rest. Distribute what remains among the files.
    let mut left = limits.points.saturating_sub(folders.len());
    folders[0].show(left.div_ceil(2), &mut left);
    let total: u64 = folders[1..].iter().map(|f| f.file_bytes).sum();
    let share = left as f64 / total.max(1) as f64;
    for folder in &mut folders[1..] {
        folder.show((folder.file_bytes as f64 * share) as usize, &mut left);
    }
    // Some folders have fewer files than their share, so go around once more.
    for folder in &mut folders {
        folder.show(usize::MAX, &mut left);
    }
    for folder in &mut folders {
        folder.sort(tree);
    }
    folders
}

impl<P> Folder<P> {
    /// The largest files, which get a point each.
    pub(crate) fn shown(&self) -> &[NodeId] {
        &self.files[..self.shown]
    }

    /// Bytes and number of files without a point of their own.
    pub(crate) fn rest(&self, tree: &Tree) -> (u64, u64) {
        let rest = &self.files[self.shown..];
        (
            self.hidden_bytes + rest.iter().map(|&f| tree.allocated(f)).sum::<u64>(),
            self.hidden_files + rest.len() as u64,
        )
    }

    fn hide(&mut self, bytes: u64, files: u64) {
        self.hidden_bytes += bytes;
        self.hidden_files += files;
    }

    /// Reserves up to `wanted` more points and takes them from `left`.
    fn show(&mut self, wanted: usize, left: &mut usize) {
        let more = wanted.min(self.files.len() - self.shown).min(*left);
        self.shown += more;
        *left -= more;
    }

    /// Moves the largest files to the front.
    fn sort(&mut self, tree: &Tree) {
        if 0 < self.shown && self.shown < self.files.len() {
            self.files
                .select_nth_unstable_by_key(self.shown, |&f| (Reverse(tree.allocated(f)), f));
        }
    }
}

pub(crate) fn files_below(tree: &Tree, dir: NodeId) -> u64 {
    tree.totals(dir).map_or(0, |t| t.files)
}

/// The type that takes up most space in a folder.
pub(crate) fn main_type(tree: &Tree, dir: NodeId) -> FileType {
    let by_type = tree
        .totals(dir)
        .map_or([0; FileType::COUNT], |t| t.allocated_by_type);
    FileType::ALL
        .into_iter()
        .max_by_key(|&t| by_type[t as usize])
        .unwrap_or(FileType::Other)
}

/// From the root down to `dir`, both included.
pub(crate) fn path_to(tree: &Tree, dir: NodeId) -> Vec<NodeId> {
    let mut path = vec![dir];
    while let Some(parent) = tree.parent(path[path.len() - 1]) {
        path.push(parent);
    }
    path.reverse();
    path
}

/// Whether `dir` is `folder` or somewhere inside of it.
fn is_below(tree: &Tree, dir: NodeId, folder: NodeId) -> bool {
    std::iter::successors(Some(dir), |&d| tree.parent(d)).any(|d| d == folder)
}

/// Evenly spread numbers from 0 to 1 that stay the same for a node (the R3 sequence).
pub(crate) fn spread(id: NodeId) -> [f64; 3] {
    [
        0.819_172_513_396_164_4,
        0.671_043_606_703_789_2,
        0.549_700_477_901_970_3,
    ]
    .map(|step| (id.index() as f64 * step).fract())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::DirBatch;

    /// `depth` levels with three folders and four files each.
    fn sample(depth: usize) -> Tree {
        let mut tree = Tree::new(std::path::Path::new("root"));
        let mut waiting = vec![(Tree::ROOT, depth)];
        while let Some((dir, depth)) = waiting.pop() {
            let mut batch = DirBatch::new();
            let folders = if depth > 0 { 3 } else { 0 };
            for i in 0..folders + 4 {
                let kind = if i < folders {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                };
                batch.push(&[65 + i as u16], kind, 0, 10 + i as u64, 0);
            }
            tree.insert(dir, &batch);
            let dirs = tree.children(dir).take(folders);
            waiting.extend(dirs.map(|d| (d, depth - 1)).collect::<Vec<_>>());
        }
        tree
    }

    fn all(tree: &Tree, dir: NodeId) -> Vec<(NodeId, ())> {
        tree.children(dir)
            .filter(|&c| tree.kind(c) == EntryKind::Dir)
            .map(|c| (c, ()))
            .collect()
    }

    #[test]
    fn everything_but_the_skipped_folder_is_counted() {
        let tree = sample(3);
        let mut skip = Tree::ROOT;
        for _ in 0..2 {
            skip = tree.children(skip).nth(1).unwrap();
            for folders in [1, 2, 5, 100] {
                let limits = Limits {
                    points: 60,
                    folders,
                };
                let chosen = choose(&tree, Tree::ROOT, (), &limits, Some(skip), |dir, ()| {
                    all(&tree, dir)
                });
                assert!(chosen.iter().all(|f| f.dir != skip));
                let bytes = |f: &Folder<()>| {
                    f.rest(&tree).0 + f.shown().iter().map(|&i| tree.allocated(i)).sum::<u64>()
                };
                let sum: u64 = chosen.iter().map(bytes).sum();
                assert_eq!(sum, tree.allocated(Tree::ROOT) - tree.allocated(skip));
                let points: usize = chosen.iter().map(|f| f.shown().len() + 1).sum();
                assert!(points <= 60, "{points}");
            }
        }
    }
}
