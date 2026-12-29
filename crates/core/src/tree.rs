//! The scanned file system: flat arrays indexed by [`NodeId`], with totals per directory.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::batch::{DirBatch, EntryKind, ReadStatus};
use crate::file_type::FileType;
use crate::path::{SEPARATOR, from_units, to_units};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

impl NodeId {
    /// Position in the order of discovery. See [`Tree::node`].
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Sums over everything below a directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirTotals {
    pub logical: u64,
    pub allocated: u64,
    pub files: u64,
    /// Subdirectories at any depth, not counting the directory itself.
    pub dirs: u64,
    /// Indexed by `FileType as usize`.
    pub allocated_by_type: [u64; FileType::COUNT],
}

impl DirTotals {
    fn add(&mut self, other: &DirTotals) {
        self.logical += other.logical;
        self.allocated += other.allocated;
        self.files += other.files;
        self.dirs += other.dirs;
        for (sum, value) in self
            .allocated_by_type
            .iter_mut()
            .zip(other.allocated_by_type)
        {
            *sum += value;
        }
    }
}

impl DirTotals {
    fn subtract(&mut self, other: &DirTotals) {
        self.logical -= other.logical;
        self.allocated -= other.allocated;
        self.files -= other.files;
        self.dirs -= other.dirs;
        for (sum, value) in self
            .allocated_by_type
            .iter_mut()
            .zip(other.allocated_by_type)
        {
            *sum -= value;
        }
    }
}

#[derive(Debug)]
struct Dir {
    first_child: u32,
    child_count: u32,
    status: ReadStatus,
    totals: DirTotals,
}

/// Marks nodes that have no entry in `Tree::dirs`, and the root's missing parent.
const NONE: u32 = u32::MAX;

/// One array per field keeps a node small: millions of files have to fit in memory.
#[derive(Debug, Default)]
pub struct Tree {
    parents: Vec<u32>,
    name_starts: Vec<u32>,
    name_lens: Vec<u16>,
    names: Vec<u16>,
    kinds: Vec<EntryKind>,
    file_types: Vec<FileType>,
    logical: Vec<u64>,
    allocated: Vec<u64>,
    modified: Vec<u32>,
    dir_slots: Vec<u32>,
    dirs: Vec<Dir>,
    /// Deleted by the user. Few, so looking them up is cheaper than a field for every node.
    removed: HashSet<u32>,
}

impl Tree {
    pub const ROOT: NodeId = NodeId(0);

    pub fn new(root_path: &Path) -> Tree {
        let mut tree = Tree::default();
        let name = to_units(root_path.as_os_str());
        tree.push_node(NONE, &name, EntryKind::Dir, 0, 0, 0);
        tree
    }

    /// Adds the contents of `dir`. Must be called at most once per directory.
    pub fn insert(&mut self, dir: NodeId, batch: &DirBatch) {
        let slot = self.dir_slots[dir.index()] as usize;
        debug_assert_eq!(self.dirs[slot].status, ReadStatus::Pending);
        self.dirs[slot].first_child = to_u32(self.parents.len());
        self.dirs[slot].child_count = to_u32(batch.len());
        self.dirs[slot].status = batch.status;

        let mut added = DirTotals::default();
        for e in batch.iter() {
            match e.kind {
                EntryKind::File => {
                    let file_type =
                        self.push_node(dir.0, e.name, e.kind, e.logical, e.allocated, e.modified);
                    added.files += 1;
                    added.logical += e.logical;
                    added.allocated += e.allocated;
                    added.allocated_by_type[file_type as usize] += e.allocated;
                }
                EntryKind::Dir => {
                    self.push_node(dir.0, e.name, e.kind, 0, 0, e.modified);
                    added.dirs += 1;
                }
                EntryKind::Link => {
                    self.push_node(dir.0, e.name, e.kind, 0, 0, e.modified);
                }
            }
        }

        let mut ancestor = Some(dir);
        while let Some(id) = ancestor {
            let slot = self.dir_slots[id.index()] as usize;
            self.dirs[slot].totals.add(&added);
            ancestor = self.parent(id);
        }
    }

    /// Direct children in the order Windows listed them. Empty for files and links.
    pub fn children(&self, dir: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let range = self
            .dir(dir)
            .map_or(0..0, |d| d.first_child..d.first_child + d.child_count);
        range
            .map(NodeId)
            .filter(|id| self.removed.is_empty() || !self.removed.contains(&id.0))
    }

    /// The inverse of [`NodeId::index`]. `None` if there is no such node or it was removed.
    pub fn node(&self, index: usize) -> Option<NodeId> {
        let id = NodeId(u32::try_from(index).ok()?);
        (index < self.parents.len() && !self.is_removed(id)).then_some(id)
    }

    /// All nodes in the order they were found, starting with the root.
    pub fn nodes(&self) -> impl Iterator<Item = NodeId> + use<> {
        (0..to_u32(self.parents.len())).map(NodeId)
    }

    /// Takes a file or folder with all its contents out of the tree and all totals. The root
    /// stays. Only for finished scans: folders that are still being read would come back.
    pub fn remove(&mut self, id: NodeId) {
        // An id from another scan must not do any harm.
        if id == Tree::ROOT || id.index() >= self.parents.len() || self.is_removed(id) {
            return;
        }
        let gone = self.dir(id).map_or_else(
            || {
                let mut gone = DirTotals::default();
                if self.kind(id) == EntryKind::File {
                    gone.files = 1;
                    gone.logical = self.logical(id);
                    gone.allocated = self.allocated(id);
                    gone.allocated_by_type[self.file_type(id) as usize] = gone.allocated;
                }
                gone
            },
            |dir| {
                let mut gone = dir.totals.clone();
                gone.dirs += 1;
                gone
            },
        );
        let mut ancestor = self.parent(id);
        while let Some(dir) = ancestor {
            let slot = self.dir_slots[dir.index()] as usize;
            self.dirs[slot].totals.subtract(&gone);
            ancestor = self.parent(dir);
        }
        self.removed.insert(id.0);
    }

    /// Whether the node or a folder around it was removed.
    pub fn is_removed(&self, id: NodeId) -> bool {
        !self.removed.is_empty()
            && std::iter::successors(Some(id), |&id| self.parent(id))
                .any(|id| self.removed.contains(&id.0))
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.parents[id.index()];
        (parent != NONE).then_some(NodeId(parent))
    }

    /// The name exactly as stored on disk. For the root this is the full path.
    pub fn name(&self, id: NodeId) -> OsString {
        from_units(self.name_units(id))
    }

    pub fn path(&self, id: NodeId) -> PathBuf {
        PathBuf::from(from_units(&self.path_units(id)))
    }

    pub fn kind(&self, id: NodeId) -> EntryKind {
        self.kinds[id.index()]
    }

    /// File size in bytes. For directories, the sum of everything below.
    pub fn logical(&self, id: NodeId) -> u64 {
        self.dir(id)
            .map_or(self.logical[id.index()], |d| d.totals.logical)
    }

    /// Bytes occupied on disk. For directories, the sum of everything below.
    pub fn allocated(&self, id: NodeId) -> u64 {
        self.dir(id)
            .map_or(self.allocated[id.index()], |d| d.totals.allocated)
    }

    /// Last write time in seconds since 1970, UTC.
    pub fn modified(&self, id: NodeId) -> u32 {
        self.modified[id.index()]
    }

    /// `Other` for directories and links.
    pub fn file_type(&self, id: NodeId) -> FileType {
        self.file_types[id.index()]
    }

    /// `None` for files and links.
    pub fn totals(&self, dir: NodeId) -> Option<&DirTotals> {
        self.dir(dir).map(|d| &d.totals)
    }

    /// `None` for files and links.
    pub fn status(&self, dir: NodeId) -> Option<ReadStatus> {
        self.dir(dir).map(|d| d.status)
    }

    /// The path as UTF-16, built by hand because `PathBuf::push` interprets its argument.
    pub(crate) fn path_units(&self, id: NodeId) -> Vec<u16> {
        let mut chain = vec![id];
        while let Some(parent) = self.parent(chain[chain.len() - 1]) {
            chain.push(parent);
        }
        let mut path = Vec::new();
        for &node in chain.iter().rev() {
            if !path.is_empty() && path.last() != Some(&SEPARATOR) {
                path.push(SEPARATOR);
            }
            path.extend_from_slice(self.name_units(node));
        }
        path
    }

    pub(crate) fn name_units(&self, id: NodeId) -> &[u16] {
        let start = self.name_starts[id.index()] as usize;
        &self.names[start..start + usize::from(self.name_lens[id.index()])]
    }

    fn dir(&self, id: NodeId) -> Option<&Dir> {
        self.dirs.get(self.dir_slots[id.index()] as usize)
    }

    fn push_node(
        &mut self,
        parent: u32,
        name: &[u16],
        kind: EntryKind,
        logical: u64,
        allocated: u64,
        modified: u32,
    ) -> FileType {
        let file_type = match kind {
            EntryKind::File => FileType::from_name(name),
            EntryKind::Dir | EntryKind::Link => FileType::Other,
        };
        self.parents.push(parent);
        self.name_starts.push(to_u32(self.names.len()));
        self.name_lens
            .push(u16::try_from(name.len()).expect("name longer than 65535 units"));
        self.names.extend_from_slice(name);
        self.kinds.push(kind);
        self.file_types.push(file_type);
        self.logical.push(logical);
        self.allocated.push(allocated);
        self.modified.push(modified);
        if kind == EntryKind::Dir {
            self.dir_slots.push(to_u32(self.dirs.len()));
            self.dirs.push(Dir {
                first_child: 0,
                child_count: 0,
                status: ReadStatus::Pending,
                totals: DirTotals::default(),
            });
        } else {
            self.dir_slots.push(NONE);
        }
        file_type
    }
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).expect("more than 4 billion entries")
}

#[cfg(test)]
mod tests {
    use super::*;
    use EntryKind::*;
    use std::os::windows::ffi::OsStrExt;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn batch(entries: &[(&str, EntryKind, u64, u64)]) -> DirBatch {
        let mut b = DirBatch::new();
        for &(name, kind, logical, allocated) in entries {
            b.push(&wide(name), kind, logical, allocated, 0);
        }
        b.status = ReadStatus::Complete;
        b
    }

    fn find(tree: &Tree, dir: NodeId, name: &str) -> NodeId {
        tree.children(dir)
            .find(|&c| tree.name(c) == name)
            .unwrap_or_else(|| panic!("{name} not found"))
    }

    fn new_tree() -> Tree {
        Tree::new(Path::new(r"\\?\C:\"))
    }

    #[test]
    fn totals_reach_every_ancestor() {
        let mut t = new_tree();
        t.insert(
            Tree::ROOT,
            &batch(&[("a", Dir, 0, 0), ("x.mp4", File, 10, 16)]),
        );
        let a = find(&t, Tree::ROOT, "a");
        t.insert(a, &batch(&[("b", Dir, 0, 0)]));
        let b = find(&t, a, "b");
        t.insert(b, &batch(&[("y.zip", File, 5, 8)]));

        let root = t.totals(Tree::ROOT).unwrap();
        assert_eq!((root.allocated, root.logical), (24, 15));
        assert_eq!((root.files, root.dirs), (2, 2));
        assert_eq!(root.allocated_by_type[FileType::Video as usize], 16);
        assert_eq!(root.allocated_by_type[FileType::Archive as usize], 8);
        let a = t.totals(a).unwrap();
        assert_eq!((a.allocated, a.files, a.dirs), (8, 1, 1));
    }

    #[test]
    fn insertion_order_does_not_change_totals() {
        let totals = [["a", "b"], ["b", "a"]].map(|order| {
            let mut t = new_tree();
            t.insert(Tree::ROOT, &batch(&[("a", Dir, 0, 0), ("b", Dir, 0, 0)]));
            for name in order {
                let size = if name == "a" { 7 } else { 11 };
                let dir = find(&t, Tree::ROOT, name);
                t.insert(dir, &batch(&[("f.rs", File, size, size), ("d", Dir, 0, 0)]));
            }
            t.totals(Tree::ROOT).unwrap().clone()
        });
        assert_eq!(totals[0], totals[1]);
        assert_eq!(totals[0].allocated, 18);
    }

    #[test]
    fn parent_equals_sum_of_children() {
        let mut t = new_tree();
        let level = batch(&[
            ("a", Dir, 0, 0),
            ("b", Dir, 0, 0),
            ("f", File, 3, 4),
            ("g", File, 5, 8),
        ]);
        t.insert(Tree::ROOT, &level);
        for name in ["a", "b"] {
            let dir = find(&t, Tree::ROOT, name);
            t.insert(dir, &level);
            let inner = find(&t, dir, "a");
            t.insert(inner, &batch(&[("h", File, 1, 2)]));
        }
        let mut pending = vec![Tree::ROOT];
        let mut checked = 0;
        while let Some(dir) = pending.pop() {
            let sum: u64 = t.children(dir).map(|c| t.allocated(c)).sum();
            assert_eq!(t.allocated(dir), sum);
            pending.extend(t.children(dir).filter(|&c| t.kind(c) == Dir));
            checked += 1;
        }
        assert_eq!(checked, 7);
        assert_eq!(t.allocated(Tree::ROOT), 3 * 12 + 2 * 2);
    }

    #[test]
    fn removed_nodes_leave_all_totals() {
        let build = |with_a: bool| {
            let mut t = new_tree();
            let mut entries = vec![("b", Dir, 0, 0), ("x.mp4", File, 10, 16), ("l", Link, 0, 0)];
            if with_a {
                entries.push(("a", Dir, 0, 0));
            }
            t.insert(Tree::ROOT, &batch(&entries));
            if with_a {
                let a = find(&t, Tree::ROOT, "a");
                t.insert(a, &batch(&[("inner", Dir, 0, 0), ("y.zip", File, 5, 8)]));
                let inner = find(&t, a, "inner");
                t.insert(inner, &batch(&[("z.mp4", File, 7, 32)]));
            }
            t
        };
        let mut t = build(true);
        let a = find(&t, Tree::ROOT, "a");
        let z = t.children(find(&t, a, "inner")).next().unwrap();
        t.remove(z);
        assert_eq!(t.totals(a).unwrap().allocated, 8);
        t.remove(a);
        t.remove(a);
        assert_eq!(t.totals(Tree::ROOT), build(false).totals(Tree::ROOT));
        assert!(t.children(Tree::ROOT).all(|c| c != a));
        assert!(t.is_removed(z) && t.is_removed(a) && !t.is_removed(Tree::ROOT));
        t.remove(find(&t, Tree::ROOT, "x.mp4"));
        t.remove(find(&t, Tree::ROOT, "l"));
        assert_eq!(t.allocated(Tree::ROOT), 0);
        t.remove(Tree::ROOT);
        assert_eq!(t.children(Tree::ROOT).count(), 1);
    }

    #[test]
    fn links_have_no_size() {
        let mut t = new_tree();
        t.insert(Tree::ROOT, &batch(&[("l", Link, 99, 99)]));
        let link = find(&t, Tree::ROOT, "l");
        assert_eq!((t.allocated(link), t.logical(link)), (0, 0));
        assert_eq!(t.allocated(Tree::ROOT), 0);
        assert_eq!(t.totals(Tree::ROOT).unwrap().files, 0);
        assert_eq!(t.totals(link), None);
        assert_eq!(t.children(link).count(), 0);
    }

    #[test]
    fn invalid_unicode_survives() {
        let mut t = new_tree();
        let mut b = DirBatch::new();
        b.push(&[0xD800, 0x61], File, 0, 0, 0);
        t.insert(Tree::ROOT, &b);
        let id = t.children(Tree::ROOT).next().unwrap();
        assert_eq!(t.name(id).encode_wide().collect::<Vec<_>>(), [0xD800, 0x61]);
    }

    #[test]
    fn path_joins_names() {
        let mut t = new_tree();
        t.insert(Tree::ROOT, &batch(&[("a", Dir, 0, 0)]));
        let a = find(&t, Tree::ROOT, "a");
        t.insert(a, &batch(&[("b", File, 0, 0)]));
        let b = find(&t, a, "b");
        assert_eq!(t.path(b).as_os_str(), r"\\?\C:\a\b");
        assert_eq!(t.path(Tree::ROOT).as_os_str(), r"\\?\C:\");
        assert_eq!(t.parent(b), Some(a));
        assert_eq!(t.parent(Tree::ROOT), None);
    }

    #[test]
    fn failed_dir_keeps_entries_read_so_far() {
        let mut t = new_tree();
        assert_eq!(t.status(Tree::ROOT), Some(ReadStatus::Pending));
        let mut b = batch(&[("a", File, 1, 1)]);
        b.status = ReadStatus::Failed(5);
        t.insert(Tree::ROOT, &b);
        assert_eq!(t.children(Tree::ROOT).count(), 1);
        assert_eq!(t.status(Tree::ROOT), Some(ReadStatus::Failed(5)));
    }
}
