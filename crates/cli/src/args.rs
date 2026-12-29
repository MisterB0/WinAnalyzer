//! Command line arguments.

use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::PathBuf;

pub const USAGE: &str = "\
Shows what takes up space in a folder or on a drive.

Usage: winanalyzer <PATH> [OPTIONS]

Options:
  --top N       Number of entries to list [default: 20]
  --threads N   Number of reader threads [default: one per core, at most 16; limit: 256]
  --logical     Show file sizes instead of the space occupied on disk
  --help        Show this help
  --version     Show the version";

#[derive(Debug)]
pub struct Args {
    pub path: PathBuf,
    pub top: usize,
    pub threads: Option<NonZeroUsize>,
    pub logical: bool,
}

#[derive(Debug)]
pub enum Command {
    Scan(Args),
    Help,
    Version,
}

/// Parses the arguments after the program name.
pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut path = None;
    let mut top = 20;
    let mut threads = None;
    let mut logical = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(Command::Help),
            Some("--version" | "-V") => return Ok(Command::Version),
            Some("--logical") => logical = true,
            Some("--top") => top = number("--top", args.next())?,
            Some("--threads") => threads = Some(number("--threads", args.next())?),
            Some(option) if option.starts_with('-') => {
                return Err(format!("unknown option {option}"));
            }
            _ if path.is_some() => return Err("only one path can be scanned at a time".into()),
            _ => path = Some(repair_quote(arg)),
        }
    }
    Ok(Command::Scan(Args {
        path: path.ok_or("no path given")?,
        top,
        threads,
        logical,
    }))
}

fn number<T: std::str::FromStr>(option: &str, value: Option<OsString>) -> Result<T, String> {
    value
        .as_ref()
        .and_then(|v| v.to_str())
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("{option} needs a number"))
}

/// `"C:\My Files\"` reaches us as `C:\My Files"`: the backslash escapes the closing quote.
/// Quotes are not allowed in Windows paths, so a trailing one can only be this.
fn repair_quote(arg: OsString) -> PathBuf {
    match arg.to_str().and_then(|s| s.strip_suffix('"')) {
        Some(path) => PathBuf::from(format!("{path}\\")),
        None => PathBuf::from(arg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    fn scan(args: &[&str]) -> Args {
        match parse_all(args) {
            Ok(Command::Scan(args)) => args,
            other => panic!("{args:?} gave {other:?}"),
        }
    }

    #[test]
    fn defaults() {
        let args = scan(&["C:"]);
        assert_eq!(args.path, PathBuf::from("C:"));
        assert_eq!((args.top, args.threads, args.logical), (20, None, false));
    }

    #[test]
    fn options_before_and_after_path() {
        for order in [
            ["--top", "5", "--logical", "X"],
            ["X", "--logical", "--top", "5"],
        ] {
            let args = scan(&order);
            assert_eq!(args.path, PathBuf::from("X"));
            assert_eq!((args.top, args.logical), (5, true));
        }
        assert_eq!(scan(&["X", "--threads", "3"]).threads, NonZeroUsize::new(3));
    }

    #[test]
    fn help_and_version() {
        assert!(matches!(parse_all(&["--help"]), Ok(Command::Help)));
        assert!(matches!(parse_all(&["--version"]), Ok(Command::Version)));
    }

    #[test]
    fn rejects_bad_usage() {
        for args in [
            &[][..],
            &["a", "b"],
            &["a", "--nope"],
            &["a", "--top"],
            &["a", "--top", "x"],
            &["a", "--threads", "0"],
        ] {
            assert!(parse_all(args).is_err(), "{args:?}");
        }
    }

    /// `winanalyzer "C:\My Files\"` arrives as `C:\My Files"`, because `\"` escapes the quote.
    #[test]
    fn repairs_quoted_trailing_backslash() {
        assert_eq!(
            scan(&["C:\\My Files\""]).path,
            PathBuf::from("C:\\My Files\\")
        );
    }
}
