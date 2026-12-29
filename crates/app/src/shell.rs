//! Hands paths to the Windows Explorer.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Opens the folder that contains `path` and selects it there.
pub fn show_in_explorer(path: &Path) -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Command::new(PathBuf::from(windows).join("explorer.exe"))
        // Explorer has its own rules for quotes, so they must not be added automatically.
        .raw_arg(explorer_argument(path, |p| p.symlink_metadata().is_ok()))
        .spawn()
        .map(drop)
}

/// A path without the `\\?\` prefix, the way people know it and other programs accept it.
pub fn plain(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        // Names with invalid Unicode are rare. They keep the prefix.
        return path.to_owned();
    };
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else {
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text))
    }
}

fn explorer_argument(path: &Path, exists: impl Fn(&Path) -> bool) -> OsString {
    let path = plain(path);
    // Explorer opens the documents folder instead if it cannot handle a path, or if the file
    // was deleted since the scan. The closest folder that works is more helpful.
    let target = path
        .ancestors()
        .find(|p| is_understood(p) && exists(p))
        .unwrap_or(&path);
    let select = target == path && path.parent().is_some();
    let mut argument = OsString::from(if select { "/select,\"" } else { "\"" });
    argument.push(target);
    argument.push("\"");
    argument
}

fn is_understood(path: &Path) -> bool {
    const MAX_PATH: usize = 260;
    let odd = |c: std::path::Component<'_>| {
        let name = c.as_os_str().to_string_lossy();
        matches!(c, std::path::Component::Normal(_)) && (name.ends_with('.') || name.ends_with(' '))
    };
    path.to_str().is_some()
        && path.as_os_str().encode_wide().count() < MAX_PATH
        && !path.components().any(odd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_for_explorer() {
        let long = format!(r"C:\dir\{}\file.txt", "x".repeat(254));
        for (path, want) in [
            (
                r"\\?\C:\My Files, new & old\a b.txt",
                r#"/select,"C:\My Files, new & old\a b.txt""#,
            ),
            (r"\\?\UNC\srv\share\x", r#"/select,"\\srv\share\x""#),
            (r"\\?\C:\", r#""C:\""#),
            (r"\\?\C:\dir\dot.\x", r#""C:\dir""#),
            (r"C:\dir\space ", r#""C:\dir""#),
            (long.as_str(), r#""C:\dir""#),
        ] {
            let argument = explorer_argument(Path::new(path), |_| true);
            assert_eq!(argument, want, "{path}");
        }
        let gone = |p: &Path| !p.ends_with("gone.txt");
        assert_eq!(
            explorer_argument(Path::new(r"C:\dir\gone.txt"), gone),
            r#""C:\dir""#
        );
    }
}
