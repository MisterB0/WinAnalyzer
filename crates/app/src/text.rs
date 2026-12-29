//! Everything the user reads, in German and English.

use std::sync::atomic::{AtomicBool, Ordering};

use winanalyzer_core::{FileType, ReadStatus, ScanError, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    German,
    English,
}

static GERMAN: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// Tests run at the same time, so each of them has a language of its own.
    static IN_TEST: std::cell::Cell<Language> = const { std::cell::Cell::new(Language::German) };
}

pub fn set_language(language: Language) {
    GERMAN.store(language == Language::German, Ordering::Relaxed);
    #[cfg(test)]
    IN_TEST.set(language);
}

fn is_german() -> bool {
    #[cfg(test)]
    return IN_TEST.get() == Language::German;
    #[cfg(not(test))]
    GERMAN.load(Ordering::Relaxed)
}

fn pick<T>(german: T, english: T) -> T {
    if is_german() { german } else { english }
}

/// Defines functions for texts that never change.
macro_rules! texts {
    ($($name:ident: $german:literal, $english:literal;)*) => {
        $(pub fn $name() -> &'static str {
            pick($german, $english)
        })*
    };
}

texts! {
    choose: "Was möchtest du ansehen?", "What do you want to look at?";
    choose_folder: "Ordner wählen …", "Choose a folder …";
    looking_for_drives: "Laufwerke werden gesucht …", "Looking for drives …";
    no_drives: "Kein lesbares Laufwerk gefunden.", "No readable drive found.";
    drives: "Laufwerke", "Drives";
    folders: "Größte Ordner", "Largest folders";
    largest_files: "Größte Dateien", "Largest files";
    file_types: "Dateitypen", "File types";
    unread: "Noch nicht gelesen", "Not read yet";
    stop: "Scan abbrechen", "Stop scan";
    rescan: "Scan wiederholen", "Scan again";
    boxes: "Boxen", "Boxes";
    cloud: "Punktwolke", "Cloud";
    tree: "Baum", "Tree";
    new: "Neu", "New";
    old: "Alt", "Old";
    search: "Dateien und Ordner suchen", "Search files and folders";
    nothing_found: "Nichts gefunden.", "Nothing found.";
    show_in_explorer: "Im Explorer zeigen", "Show in Explorer";
    copy_path: "Pfad kopieren", "Copy path";
}

pub fn hint(view: View) -> &'static str {
    match view {
        View::Boxes => pick(
            "Gleich hohe Boxen: Je mehr Fläche, desto mehr Platz belegt der Ordner.",
            "All boxes are equally high: more floor space means more disk space.",
        ),
        View::Cloud => pick(
            "Jeder Haufen ist ein Dateityp. Vorne liegen neue Dateien, hinten alte.",
            "Each cluster is a file type. New files are in front, old ones behind.",
        ),
        View::Tree => pick(
            "Stamm und Äste bestehen aus den Dateien. Je dicker ein Ast, desto mehr Platz belegt \
             der Ordner.",
            "Trunk and branches are made of files. Thicker branches mean more disk space.",
        ),
    }
}

pub fn no_graphics(reason: &str) -> String {
    pick(
        format!(
            "Das Fenster konnte nicht geöffnet werden. WinAnalyzer braucht eine Grafikkarte mit \
             aktuellem Treiber.\n\nOhne Grafik funktioniert das Kommandozeilenprogramm \
             winanalyzer.exe.\n\nGrund: {reason}"
        ),
        format!(
            "The window could not be opened. WinAnalyzer needs a graphics card with a current \
             driver.\n\nThe command line program winanalyzer.exe works without one.\n\nReason: \
             {reason}"
        ),
    )
}

/// Formats bytes the way the Windows Explorer does: binary units, called KB, MB, GB.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["KB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 999.5 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let decimals = if value < 9.95 { 1 } else { 0 };
    format!("{value:.decimals$} {}", UNITS[unit]).replace('.', pick(",", "."))
}

pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(pick('.', ','));
        }
        out.push(digit);
    }
    out
}

pub fn files(n: u64) -> String {
    let word = match n {
        1 => pick("Datei", "file"),
        _ => pick("Dateien", "files"),
    };
    format!("{} {word}", count(n))
}

pub fn own_files(n: u64) -> String {
    format!("{} {}", files(n), pick("direkt hier", "right here"))
}

pub fn smaller(n: u64) -> String {
    format!("{} {}", files(n), pick("zusammengefasst", "combined"))
}

pub fn size_and_length(allocated: &str, logical: &str) -> String {
    pick(
        format!("{allocated} belegt, {logical} Dateigröße"),
        format!("{allocated} on disk, {logical} file size"),
    )
}

pub fn drive_usage(used: u64, total: u64, free: u64) -> String {
    let (used, total, free) = (size(used), size(total), size(free));
    pick(
        format!("{used} von {total} belegt, {free} frei"),
        format!("{used} of {total} used, {free} free"),
    )
}

pub fn scanning(n: u64) -> String {
    let files = files(n);
    pick(
        format!("Scan läuft, {files} gefunden. Größen sind vorläufig."),
        format!("Scanning, {files} found. Sizes are preliminary."),
    )
}

pub fn stopped(n: u64) -> String {
    let files = files(n);
    pick(
        format!("{files}. Der Scan wurde abgebrochen, die Größen sind unvollständig."),
        format!("{files}. The scan was stopped, sizes are incomplete."),
    )
}

pub fn matches(n: u64) -> String {
    let word = match n {
        1 => pick("Treffer", "match"),
        _ => pick("Treffer", "matches"),
    };
    format!("{} {word}", count(n))
}

pub fn unreadable(n: u64) -> String {
    let count = count(n);
    match n {
        1 => pick(
            format!("{count} Ordner war nicht lesbar."),
            format!("{count} folder could not be read."),
        ),
        _ => pick(
            format!("{count} Ordner waren nicht lesbar."),
            format!("{count} folders could not be read."),
        ),
    }
}

pub fn unaccounted(used: u64, scanned: u64) -> String {
    match used.checked_sub(scanned) {
        Some(rest) => format!(
            "{}: {}",
            pick("Nicht zugeordnet", "Not accounted for"),
            size(rest)
        ),
        None => pick(
            "Mehr gefunden als belegt: Dateien mit mehreren Hardlinks zählen mehrfach.",
            "More found than in use: files with several hard links are counted more than once.",
        )
        .into(),
    }
}

pub fn file_type(t: FileType) -> &'static str {
    match t {
        FileType::Video => pick("Videos", "Videos"),
        FileType::Image => pick("Bilder", "Images"),
        FileType::Game => pick("Spieldaten", "Game data"),
        FileType::Code => pick("Programme und Code", "Programs and code"),
        FileType::Document => pick("Dokumente", "Documents"),
        FileType::Audio => pick("Audio", "Audio"),
        FileType::Archive => pick("Archive", "Archives"),
        FileType::Other => pick("System und Sonstiges", "System and other"),
    }
}

pub fn error(error: &ScanError) -> String {
    match error {
        ScanError::NotFound(path) => {
            let path = path.display();
            pick(
                format!("{path} gibt es nicht."),
                format!("{path} does not exist."),
            )
        }
        ScanError::NotADirectory(path) => {
            let path = path.display();
            pick(
                format!("{path} ist kein Ordner."),
                format!("{path} is not a folder."),
            )
        }
        ScanError::RootUnreadable(path, ReadStatus::AccessDenied) => {
            let path = path.display();
            pick(
                format!("Kein Zugriff auf {path}."),
                format!("Access to {path} was denied."),
            )
        }
        ScanError::RootUnreadable(path, _) => {
            let path = path.display();
            pick(
                format!("{path} lässt sich nicht lesen."),
                format!("{path} cannot be read."),
            )
        }
        ScanError::InvalidPath(e) => pick(
            format!("Ungültiger Pfad: {e}"),
            format!("Invalid path: {e}"),
        ),
        ScanError::NoThreads(e) => pick(
            format!("Der Scan konnte nicht starten: {e}"),
            format!("The scan could not start: {e}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn german() {
        for (bytes, want) in [
            (0, "0 B"),
            (1536, "1,5 KB"),
            (20 << 20, "20 MB"),
            (1023 << 20, "1,0 GB"),
            (812 << 30, "812 GB"),
        ] {
            assert_eq!(size(bytes), want);
        }
        assert_eq!(files(1), "1 Datei");
        assert_eq!(files(2_282_363), "2.282.363 Dateien");
        assert_eq!(unreadable(1), "1 Ordner war nicht lesbar.");
        assert_eq!(rescan(), "Scan wiederholen");
    }

    #[test]
    fn english() {
        set_language(Language::English);
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(files(1), "1 file");
        assert_eq!(files(2_282_363), "2,282,363 files");
        assert_eq!(unreadable(2), "2 folders could not be read.");
        assert_eq!(rescan(), "Scan again");
        assert_eq!(matches(1), "1 match");
    }
}
