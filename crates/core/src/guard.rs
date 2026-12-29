//! What should not be deleted, or only after a second thought.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// Windows or the user account would stop working. Never deleted.
    Protected,
    /// Part of an installed program, which should be uninstalled instead.
    Program,
    /// Synchronized, so it would disappear from the cloud and other computers as well.
    Cloud,
}

/// Places on this computer that need care.
#[derive(Clone, Debug)]
pub struct Guard {
    windows: Option<PathBuf>,
    programs: Vec<PathBuf>,
    clouds: Vec<PathBuf>,
    /// Must stay, but their contents may go.
    keep: Vec<PathBuf>,
}

impl Guard {
    pub fn new() -> Guard {
        Guard::from(&|name| std::env::var_os(name))
    }

    fn from(variable: &dyn Fn(&str) -> Option<OsString>) -> Guard {
        let path = |name: &str| {
            variable(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let programs: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .into_iter()
            .filter_map(path)
            .collect();
        let clouds: Vec<PathBuf> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
            .into_iter()
            .filter_map(path)
            .collect();
        let mut keep = programs.clone();
        keep.extend(clouds.iter().cloned());
        keep.extend(
            ["ProgramData", "PUBLIC", "APPDATA", "LOCALAPPDATA"]
                .into_iter()
                .filter_map(path),
        );
        if let Some(profile) = path("USERPROFILE") {
            keep.extend(
                [
                    "AppData",
                    "Desktop",
                    "Documents",
                    "Downloads",
                    "Music",
                    "Pictures",
                    "Videos",
                ]
                .map(|name| profile.join(name)),
            );
            keep.extend(profile.parent().map(Path::to_owned));
            keep.push(profile);
        }
        Guard {
            windows: path("SystemRoot"),
            programs,
            clouds,
            keep,
        }
    }

    /// Judges a path. Follows links in the folders around it, so that a detour does not help.
    pub fn check(&self, path: &Path) -> Option<Risk> {
        self.judge(&resolve(path))
    }

    fn judge(&self, path: &Path) -> Option<Risk> {
        let Some(path) = names(path) else {
            // Relative paths and those with ".." do not come from a scan.
            return Some(Risk::Protected);
        };
        let within = |folder: &PathBuf| {
            names(folder)
                .is_some_and(|folder| path.len() > folder.len() && path.starts_with(&folder))
        };
        let contains = |other: &PathBuf| names(other).is_some_and(|other| other.starts_with(&path));

        // The drive itself, and what Windows keeps next to its own folder.
        const TOP: [&str; 9] = [
            "$recycle.bin",
            "system volume information",
            "recovery",
            "boot",
            "efi",
            "bootmgr",
            "pagefile.sys",
            "hiberfil.sys",
            "swapfile.sys",
        ];
        if path.len() < 2 || (path.len() == 2 && TOP.contains(&path[1].as_str())) {
            return Some(Risk::Protected);
        }
        if let Some(windows) = &self.windows {
            let is_temporary = within(&windows.join("Temp"));
            if contains(windows) || (within(windows) && !is_temporary) {
                return Some(Risk::Protected);
            }
        }
        if self.keep.iter().any(contains) {
            return Some(Risk::Protected);
        }
        if self.programs.iter().any(within) {
            return Some(Risk::Program);
        }
        self.clouds.iter().any(within).then_some(Risk::Cloud)
    }
}

impl Default for Guard {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolves links and short names in the folder around `path`, but keeps `path` itself: deleting
/// a link does not touch its target.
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
fn names(path: &Path) -> Option<Vec<String>> {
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
                names.push(prefix.as_os_str().to_string_lossy().into_owned())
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
    let is_absolute = matches!(
        Path::new(&text).components().next(),
        Some(Component::Prefix(_))
    );
    is_absolute.then_some(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        Guard::from(&|name| {
            let value = match name {
                "SystemRoot" => r"C:\Windows",
                "ProgramFiles" | "ProgramW6432" => r"C:\Program Files",
                "ProgramFiles(x86)" => r"C:\Program Files (x86)",
                "ProgramData" => r"C:\ProgramData",
                "USERPROFILE" => r"C:\Users\kim",
                "APPDATA" => r"C:\Users\kim\AppData\Roaming",
                "LOCALAPPDATA" => r"C:\Users\kim\AppData\Local",
                "OneDrive" => r"C:\Users\kim\OneDrive",
                _ => return None,
            };
            Some(value.into())
        })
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
            r"C:\Windows\System32",
            r"C:\Windows\System32\drivers\x.sys",
            r"C:\Windows\Temp",
            r"C:\Program Files",
            r"C:\Program Files (x86)",
            r"C:\ProgramData",
            r"C:\Users",
            r"C:\Users\kim",
            r"C:\Users\kim\AppData",
            r"C:\Users\kim\AppData\Local",
            r"C:\Users\kim\Documents",
            r"C:\Users\kim\OneDrive",
            r"D:\$RECYCLE.BIN",
            r"D:\System Volume Information",
            r"C:\pagefile.sys",
            r"C:\x\..\Windows",
            r"Windows",
            r"",
        ] {
            assert_eq!(
                guard().judge(Path::new(path)),
                Some(Risk::Protected),
                "{path}"
            );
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
            (r"C:\Users\kim\OneDrive\Bilder", Some(Risk::Cloud)),
            (r"C:\Users\kim\Downloads\setup.exe", None),
            (r"C:\Users\kim\AppData\Local\Tool", None),
            (r"D:\Games", None),
            (r"\\server\share\x", None),
            (r"D:\sub\$Recycle.Bin", None),
        ] {
            assert_eq!(guard().judge(Path::new(path)), risk, "{path}");
        }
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
}
