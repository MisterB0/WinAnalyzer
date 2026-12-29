//! Everything the user reads. German for now, a second language follows.

use winanalyzer_core::{FileType, ReadStatus, ScanError, View};

pub const FOLDERS: &str = "Größte Ordner";
pub const FILES: &str = "Größte Dateien";
pub const FILE_TYPES: &str = "Dateitypen";
pub const UNREAD: &str = "Noch nicht gelesen";
pub const STOP: &str = "Scan abbrechen";
pub const RESCAN: &str = "Scan wiederholen";
pub const BOXES: &str = "Boxen";
pub const CLOUD: &str = "Punktwolke";
pub const TREE: &str = "Baum";
pub const NEW: &str = "Neu";
pub const OLD: &str = "Alt";

pub fn hint(view: View) -> &'static str {
    match view {
        View::Boxes => "Gleich hohe Boxen: Je mehr Fläche, desto mehr Platz belegt der Ordner.",
        View::Cloud => "Jeder Haufen ist ein Dateityp. Vorne liegen neue Dateien, hinten alte.",
        View::Tree => {
            "Stamm und Äste bestehen aus den Dateien. Je dicker ein Ast, desto mehr Platz \
             belegt der Ordner."
        }
    }
}

pub fn no_graphics(reason: &str) -> String {
    format!(
        "Das Fenster konnte nicht geöffnet werden. WinAnalyzer braucht eine Grafikkarte mit \
         aktuellem Treiber.\n\nOhne Grafik funktioniert das Kommandozeilenprogramm \
         winanalyzer.exe.\n\nGrund: {reason}"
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
    format!("{value:.decimals$} {}", UNITS[unit]).replace('.', ",")
}

pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

pub fn files(n: u64) -> String {
    format!("{} {}", count(n), if n == 1 { "Datei" } else { "Dateien" })
}

pub fn own_files(n: u64) -> String {
    format!("{} direkt hier", files(n))
}

pub fn smaller(n: u64) -> String {
    format!("{} zusammengefasst", files(n))
}

pub fn scanning(n: u64) -> String {
    format!("Scan läuft, {} gefunden. Größen sind vorläufig.", files(n))
}

pub fn stopped(n: u64) -> String {
    format!(
        "{}. Der Scan wurde abgebrochen, die Größen sind unvollständig.",
        files(n)
    )
}

pub fn unreadable(n: u64) -> String {
    let folders = if n == 1 { "Ordner war" } else { "Ordner waren" };
    format!("{} {folders} nicht lesbar.", count(n))
}

pub fn unaccounted(used: u64, scanned: u64) -> String {
    match used.checked_sub(scanned) {
        Some(rest) => format!("Nicht zugeordnet: {}", size(rest)),
        None => "Mehr gefunden als belegt: Dateien mit mehreren Hardlinks zählen mehrfach.".into(),
    }
}

pub fn file_type(t: FileType) -> &'static str {
    match t {
        FileType::Video => "Videos",
        FileType::Image => "Bilder",
        FileType::Game => "Spieldaten",
        FileType::Code => "Programme und Code",
        FileType::Document => "Dokumente",
        FileType::Audio => "Audio",
        FileType::Archive => "Archive",
        FileType::Other => "System und Sonstiges",
    }
}

pub fn error(error: &ScanError) -> String {
    match error {
        ScanError::NotFound(path) => format!("{} gibt es nicht.", path.display()),
        ScanError::NotADirectory(path) => format!("{} ist kein Ordner.", path.display()),
        ScanError::RootUnreadable(path, ReadStatus::AccessDenied) => {
            format!("Kein Zugriff auf {}.", path.display())
        }
        ScanError::RootUnreadable(path, _) => {
            format!("{} lässt sich nicht lesen.", path.display())
        }
        ScanError::InvalidPath(e) => format!("Ungültiger Pfad: {e}"),
        ScanError::NoThreads(e) => format!("Der Scan konnte nicht starten: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_counts() {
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
    }
}
