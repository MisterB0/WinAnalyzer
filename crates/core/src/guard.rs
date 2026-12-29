//! What should not be deleted, or only after a second thought.

use std::path::{Component, Path, PathBuf};

use crate::win::{Known, known_folders};

/// Ordered by how serious it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// Synchronized, so it would disappear from the cloud and other computers as well.
    Cloud,
    /// Part of an installed program, which should be uninstalled instead.
    Program,
    /// Windows or a user account would suffer. Never deleted.
    Protected,
}

/// Places on this computer that need care, as lists of names in lower case.
#[derive(Clone, Debug)]
pub struct Guard {
    /// Protected with everything in them. If this is empty, Windows was not found, and nothing
    /// may be deleted at all.
    windows: Vec<Names>,
    /// Must stay, but their contents may go.
    keep: Vec<Names>,
    programs: Vec<Names>,
    clouds: Vec<Names>,
}

type Names = Vec<String>;

/// At the top of any drive or share: there might be another Windows installation, or the running
/// one, reached in an unusual way.
const TOP: [&str; 17] = [
    "windows",
    "users",
    "documents and settings",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "boot",
    "efi",
    "bootmgr",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "$windows.~bt",
    "$winreagent",
];

/// Within `ProgramData`, needed by Windows or to repair and uninstall programs.
const PROGRAM_DATA: [&str; 2] = ["microsoft", "package cache"];

/// Within any user profile, also of other accounts.
const PERSONAL: [&str; 9] = [
    "desktop",
    "documents",
    "downloads",
    "music",
    "pictures",
    "videos",
    "saved games",
    "onedrive",
    "contacts",
];

/// Within `AppData\*\Microsoft`: passwords, keys, certificates and the state of the desktop.
const ACCOUNT_DATA: [&str; 6] = [
    "windows",
    "credentials",
    "crypto",
    "protect",
    "systemcertificates",
    "vault",
];

impl Guard {
    pub fn new() -> Guard {
        Guard::from(known_folders())
    }

    fn from(folders: Vec<(Known, PathBuf)>) -> Guard {
        let mut guard = Guard {
            windows: Vec::new(),
            keep: Vec::new(),
            programs: Vec::new(),
            clouds: Vec::new(),
        };
        for (known, folder) in folders {
            // The folder might be reached through a link, or be one. Both ways count.
            for folder in both_forms(&folder) {
                let Some(names) = names(&folder).filter(|n| n.len() > 1) else {
                    continue;
                };
                match known {
                    Known::Windows => guard.windows.push(names),
                    Known::Programs => {
                        guard.keep.push(names.clone());
                        guard.programs.push(names);
                    }
                    Known::Cloud => {
                        guard.keep.push(names.clone());
                        guard.clouds.push(names);
                    }
                    Known::Personal => guard.keep.push(names),
                }
            }
        }
        guard
    }

    /// Judges a path both as it is written and with all links around it resolved, so that a
    /// detour does not help.
    pub fn check(&self, path: &Path) -> Option<Risk> {
        both_forms(path).iter().map(|p| self.judge(p)).max()?
    }

    fn judge(&self, path: &Path) -> Option<Risk> {
        let Some(path) = names(path) else {
            // Relative paths and those with ".." do not come from a scan.
            return Some(Risk::Protected);
        };
        let within = |folder: &Names| path.len() > folder.len() && path.starts_with(folder);
        let contains = |other: &Names| other.starts_with(&path);

        if self.windows.is_empty() || path.len() < 2 || self.is_important_anywhere(&path) {
            return Some(Risk::Protected);
        }
        let is_windows = |windows: &Names| {
            contains(windows) || (within(windows) && !is_temporary(&path[windows.len()..]))
        };
        if self.windows.iter().any(is_windows) || self.keep.iter().any(contains) {
            return Some(Risk::Protected);
        }
        if self.programs.iter().any(within) {
            return Some(Risk::Program);
        }
        self.clouds.iter().any(within).then_some(Risk::Cloud)
    }

    /// Rules by name alone, for every drive.
    fn is_important_anywhere(&self, path: &Names) -> bool {
        let name = |i: usize| path.get(i).map(String::as_str);
        let top = name(1).unwrap_or_default();
        if path.len() == 2 {
            return TOP.contains(&top);
        }
        if top == "windows" {
            return !is_temporary(&path[2..]);
        }
        if top == "programdata" {
            return PROGRAM_DATA.contains(&path[2].as_str());
        }
        if top == "users" || top == "documents and settings" {
            let inside = |i: usize| name(i).unwrap_or_default();
            // The profiles themselves, their part of the registry, and the containers for the
            // data of all programs.
            return path.len() == 3
                || inside(3).starts_with("ntuser")
                || (path.len() == 4 && PERSONAL.contains(&inside(3)))
                || (inside(3) == "appdata"
                    && (path.len() <= 5
                        || (inside(5) == "microsoft"
                            && (path.len() == 6 || ACCOUNT_DATA.contains(&inside(6))))));
        }
        false
    }
}

impl Default for Guard {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the rest of a path below the Windows folder is something in `Temp`.
fn is_temporary(rest: &[String]) -> bool {
    rest.len() > 1 && rest[0] == "temp"
}

/// As written, and with links and short names resolved.
fn both_forms(path: &Path) -> Vec<PathBuf> {
    let resolved = resolve(path);
    if resolved == path {
        vec![resolved]
    } else {
        vec![path.to_owned(), resolved]
    }
}

/// Resolves links and short names in the folder around `path`, but keeps `path` itself if it is
/// a link: deleting a link does not touch its target.
fn resolve(path: &Path) -> PathBuf {
    match (path.parent().map(Path::canonicalize), path.file_name()) {
        (Some(Ok(parent)), Some(name)) => {
            let full = parent.join(name);
            // The name itself can be a short one, like `PROGRA~1`.
            match full.symlink_metadata() {
                Ok(meta) if !meta.is_symlink() => full.canonicalize().unwrap_or(full),
                _ => full,
            }
        }
        _ => path.to_owned(),
    }
}

/// Drive or share and all names in lower case. `None` if the path is not a plain absolute one.
fn names(path: &Path) -> Option<Names> {
    let text = path.to_string_lossy().to_lowercase();
    let text = if let Some(share) = text.strip_prefix(r"\\?\unc\") {
        format!(r"\\{share}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    };
    let mut names = Vec::new();
    for component in Path::new(&text).components() {
        match component {
            Component::Prefix(prefix) => {
                names.push(prefix.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir | Component::CurDir => {}
            Component::Normal(name) => {
                // Windows ignores dots and spaces at the end of names.
                let name = name.to_string_lossy();
                names.push(name.trim_end_matches(['.', ' ']).to_owned());
            }
            Component::ParentDir => return None,
        }
    }
    let first = Path::new(&text).components().next();
    matches!(first, Some(Component::Prefix(_))).then_some(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A computer where the documents are in OneDrive and the music is on another drive.
    fn guard() -> Guard {
        use Known::*;
        let folders = [
            (Windows, r"C:\Windows"),
            (Programs, r"C:\Program Files"),
            (Programs, r"C:\Program Files (x86)"),
            (Personal, r"C:\ProgramData"),
            (Personal, r"C:\Users"),
            (Personal, r"C:\Users\kim"),
            (Personal, r"C:\Users\kim\AppData\Roaming"),
            (Personal, r"C:\Users\kim\Downloads"),
            (Personal, r"C:\Users\kim\OneDrive\Dokumente"),
            (Personal, r"D:\Musik"),
            (Cloud, r"C:\Users\kim\OneDrive"),
        ];
        Guard::from(folders.map(|(k, p)| (k, PathBuf::from(p))).to_vec())
    }

    #[test]
    fn important_folders_are_protected() {
        for path in [
            r"C:\",
            r"C:",
            r"\\?\C:\",
            r"D:\",
            r"\\server\share",
            r"C:\Windows",
            r"c:\WINDOWS",
            r"\\?\C:\Windows\",
            r"C:\Windows.",
            r"C:\Windows\.",
            r"C:\Windows\System32",
            r"C:\Windows\System32\drivers\x.sys",
            r"C:\Windows\Temp",
            r"C:\Program Files",
            r"C:\Program Files (x86)",
            r"C:\ProgramData",
            r"C:\ProgramData\Microsoft",
            r"C:\ProgramData\Microsoft\Windows\Start Menu",
            r"C:\ProgramData\Package Cache\{x}",
            r"C:\Users",
            r"C:\Users\kim",
            r"C:\Users\other",
            r"C:\Users\Default",
            r"C:\Users\Public",
            r"C:\Users\other\Documents",
            r"C:\Users\other\Desktop",
            r"C:\Users\kim\NTUSER.DAT",
            r"C:\Users\kim\AppData",
            r"C:\Users\kim\AppData\Local",
            r"C:\Users\kim\AppData\LocalLow",
            r"C:\Users\kim\AppData\Roaming\Microsoft",
            r"C:\Users\kim\AppData\Roaming\Microsoft\Credentials\x",
            r"C:\Users\kim\Downloads",
            r"C:\Users\kim\OneDrive",
            r"C:\Users\kim\OneDrive\Dokumente",
            r"D:\Musik",
            r"D:\Windows",
            r"D:\Windows\System32",
            r"D:\Users",
            r"D:\Users\kim",
            r"D:\$RECYCLE.BIN",
            r"D:\System Volume Information",
            r"\\localhost\C$\Windows\System32",
            r"\\localhost\C$\Users\kim",
            r"C:\pagefile.sys",
            r"C:\x\..\Windows",
            r"Windows",
            r"",
        ] {
            let risk = guard().judge(Path::new(path));
            assert_eq!(risk, Some(Risk::Protected), "{path}");
        }
    }

    #[test]
    fn everything_else_can_go() {
        for (path, risk) in [
            (r"C:\Windows\Temp\x", None),
            (r"C:\Windows.old", None),
            (r"C:\WindowsApps", None),
            (r"C:\Program Files\Tool", Some(Risk::Program)),
            (
                r"\\?\C:\Program Files (x86)\Tool\a.dll",
                Some(Risk::Program),
            ),
            (r"C:\ProgramData\Tool", None),
            (r"C:\Users\kim\OneDrive\Bilder", Some(Risk::Cloud)),
            (
                r"C:\Users\kim\OneDrive\Dokumente\Brief.txt",
                Some(Risk::Cloud),
            ),
            (r"C:\Users\kim\Downloads\setup.exe", None),
            (r"C:\Users\kim\AppData\Local\Tool", None),
            (r"C:\Users\kim\AppData\Local\Microsoft\Teams", None),
            (r"D:\Games", None),
            (r"D:\Musik\Album", None),
            (r"\\server\share\x", None),
            (r"D:\sub\$Recycle.Bin", None),
            (r"D:\sub\Windows", None),
        ] {
            assert_eq!(guard().judge(Path::new(path)), risk, "{path}");
        }
    }

    #[test]
    fn without_windows_nothing_may_go() {
        let guard = Guard::from(vec![]);
        let risk = guard.judge(Path::new(r"D:\Games"));
        assert_eq!(risk, Some(Risk::Protected));
    }

    #[test]
    fn detours_through_links_do_not_help() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("innocent");
        crate::common::junction(&link, Path::new(r"C:\Windows"));
        let guard = Guard::new();
        assert_eq!(guard.check(&link.join("System32")), Some(Risk::Protected));
        // The link itself may go, because its target stays.
        assert_eq!(guard.check(&link), None);
    }

    #[test]
    fn moved_folders_are_protected_in_both_places() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |p: &str| tmp.path().join(p);
        fs::create_dir_all(at("real").join("kim").join("docs")).unwrap();
        crate::common::junction(&at("link"), &at("real"));
        let guard = Guard::from(vec![
            (Known::Windows, PathBuf::from(r"C:\Windows")),
            (Known::Personal, at("link").join("kim").join("docs")),
        ]);
        for path in ["real", "real/kim", "real/kim/docs", "link/kim/docs"] {
            let path = at(&path.replace('/', "\\"));
            assert_eq!(guard.check(&path), Some(Risk::Protected), "{path:?}");
        }
        assert_eq!(guard.check(&at("real").join("kim").join("other")), None);
    }

    #[test]
    fn this_computer_is_known() {
        let guard = Guard::new();
        assert!(!guard.windows.is_empty() && !guard.programs.is_empty());
        for (_, folder) in known_folders() {
            assert_eq!(guard.check(&folder), Some(Risk::Protected), "{folder:?}");
        }
    }
}
