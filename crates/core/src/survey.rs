//! A fresh look at a file or folder right before it is deleted.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

use crate::batch::EntryKind;
use crate::scan::{ScanOptions, scan};
use crate::tree::Tree;

/// What is at a path at the moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survey {
    pub is_dir: bool,
    pub files: u64,
    /// Bytes occupied on disk, file size for a single file.
    pub bytes: u64,
    /// Last write time in seconds since 1970, only for a single file.
    pub modified: Option<u32>,
    /// Folders whose contents remain unknown.
    pub unreadable: u64,
    /// Differs if files were added, removed or renamed. For a single file, also if it was
    /// written to.
    pub mark: u64,
}

/// Reads everything below `path`, without following links. `None` if nothing is there or it
/// cannot be read at all.
pub fn survey(path: &Path) -> Option<Survey> {
    let meta = path.symlink_metadata().ok()?;
    let mut mark = DefaultHasher::new();
    if !meta.is_dir() {
        // Links are deleted as such, whatever they point to.
        let is_file = meta.is_file();
        (is_file, meta.file_size(), meta.last_write_time()).hash(&mut mark);
        return Some(Survey {
            is_dir: false,
            files: is_file.into(),
            bytes: if is_file { meta.file_size() } else { 0 },
            modified: is_file.then(|| {
                let time = meta.modified().ok();
                let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                time.map_or(0, |t| t.as_secs().try_into().unwrap_or(u32::MAX))
            }),
            unreadable: 0,
            mark: mark.finish(),
        });
    }
    let result = scan(
        path,
        &ScanOptions {
            background: true,
            ..ScanOptions::default()
        },
        &AtomicBool::new(false),
        &mut |_, _| None,
    );
    let Ok(result) = result else {
        // There is something, but nobody may look inside.
        return Some(Survey {
            is_dir: true,
            files: 0,
            bytes: 0,
            modified: None,
            unreadable: 1,
            mark: 0,
        });
    };
    let tree = &result.tree;
    // Folders are read in any order, so the parts have to add up in any order.
    let names = tree.nodes().skip(1).fold(0u64, |sum, id| {
        let mut hasher = DefaultHasher::new();
        tree.path_units(id).hash(&mut hasher);
        (tree.kind(id) == EntryKind::Dir).hash(&mut hasher);
        sum.wrapping_add(hasher.finish())
    });
    let totals = tree.totals(Tree::ROOT)?;
    Some(Survey {
        is_dir: true,
        files: totals.files,
        bytes: totals.allocated,
        modified: None,
        unreadable: result.stats.denied + result.stats.failed,
        mark: names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{Locked, junction, verbatim};
    use std::fs;

    #[test]
    fn folders_change_with_their_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("dir");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub").join("a"), "x").unwrap();
        let look = || survey(&verbatim(&dir)).unwrap();
        let before = look();
        assert_eq!(
            (before.is_dir, before.files, before.unreadable),
            (true, 1, 0)
        );
        // Programs write to their files all the time. That is no reason to stop.
        fs::write(dir.join("sub").join("a"), "xyz").unwrap();
        assert_eq!(look().mark, before.mark);
        fs::write(dir.join("new"), "").unwrap();
        assert_ne!(look().mark, before.mark);
        fs::remove_file(dir.join("new")).unwrap();
        assert_eq!(look().mark, before.mark);
        fs::rename(dir.join("sub").join("a"), dir.join("a")).unwrap();
        assert_ne!(look().mark, before.mark);
    }

    #[test]
    fn single_files_change_with_their_contents() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a");
        fs::write(&file, "one").unwrap();
        let before = survey(&file).unwrap();
        assert_eq!((before.is_dir, before.files, before.bytes), (false, 1, 3));
        assert_eq!(survey(&file).unwrap(), before);
        // The same length, but something else.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&file, "two").unwrap();
        assert_ne!(survey(&file).unwrap().mark, before.mark);
        assert!(survey(&tmp.path().join("nothing")).is_none());
    }

    #[test]
    fn unreadable_parts_are_counted_and_links_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["dir/locked", "other"] {
            fs::create_dir_all(tmp.path().join(name)).unwrap();
            fs::write(tmp.path().join(name).join("f"), "x").unwrap();
        }
        junction(
            &tmp.path().join("dir").join("link"),
            &tmp.path().join("other"),
        );
        let locked = Locked::new(&tmp.path().join("dir").join("locked"));
        let look = survey(&tmp.path().join("dir")).unwrap();
        assert_eq!((look.files, look.unreadable), (0, 1));
        let link = survey(&tmp.path().join("dir").join("link")).unwrap();
        assert_eq!((link.is_dir, link.files), (false, 0));
        let inside = survey(&tmp.path().join("dir").join("locked")).unwrap();
        assert_eq!((inside.is_dir, inside.unreadable), (true, 1));
        drop(locked);
    }
}
