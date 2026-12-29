//! Everything the user reads, in German and English.

use std::sync::atomic::{AtomicBool, Ordering};

use winanalyzer_core::{FileType, ReadStatus, ScanError, View};

use crate::actions::Obstacle;
use crate::ask::Assistant;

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
    reading: "Wird gelesen …", "Reading …";
    unreadable_drive: "Nicht lesbar", "Not readable";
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
    open: "Öffnen", "Open";
    in_explorer: "Im Explorer", "In Explorer";
    recycle: "In den Papierkorb", "Recycle";
    delete: "Endgültig löschen", "Delete for good";
    cancel: "Abbrechen", "Cancel";
    run: "Starten", "Run";
    run_title: "Programm starten?", "Run this program?";
    run_warning: "Diese Datei wird beim Öffnen ausgeführt. Starte nur, was du kennst.", "This file does something when it is opened. Only run what you know.";
    recycle_title: "In den Papierkorb verschieben?", "Move to the recycle bin?";
    delete_title: "Endgültig löschen?", "Delete for good?";
    cannot_be_undone: "Das umgeht den Papierkorb und lässt sich nicht rückgängig machen.", "This bypasses the recycle bin and cannot be undone.";
    understood: "Ja, ohne Papierkorb löschen", "Yes, delete without the recycle bin";
checking: "Aktueller Inhalt wird geprüft …", "Checking the current contents …";
    is_program: "Das gehört zu einem installierten Programm. Deinstalliere es besser über die Windows-Einstellungen, sonst bleiben Reste zurück.", "This belongs to an installed program. Better uninstall it in the Windows settings, or parts of it stay behind.";
    is_in_cloud: "Das liegt in OneDrive und verschwindet auch in der Cloud und auf deinen anderen Geräten.", "This is in OneDrive and will also disappear from the cloud and your other devices.";
    deleting: "Wird gelöscht …", "Deleting …";
    is_recycled: "Entfernt. Was im Papierkorb liegt, belegt weiter Platz, bis du ihn leerst.", "Removed. What is in the recycle bin keeps using space until you empty it.";
    is_deleted: "Gelöscht.", "Deleted.";
    not_deleted: "Nicht oder nur teilweise gelöscht. Wiederhole den Scan, um den aktuellen Stand zu sehen.", "Not deleted, or only in part. Scan again to see the current state.";
    has_changed: "Das hat sich seit dem Scan geändert und wurde nicht angefasst. Wiederhole den Scan.", "This has changed since the scan and was not touched. Scan again.";
    cannot_open: "Das ließ sich nicht öffnen.", "This could not be opened.";
    question_copied: "Die Frage liegt auch in der Zwischenablage, falls das Eingabefeld leer bleibt.", "The question is also on the clipboard, in case the input field stays empty.";
    settings: "Einstellungen", "Settings";
    close: "Schließen", "Close";
    reset: "Zurücksetzen", "Reset";
    language: "Sprache", "Language";
    like_windows: "Wie Windows", "Like Windows";
    first_view: "Ansicht beim Start", "View at the start";
    animations: "Animationen", "Animations";
    on: "An", "On";
    off: "Aus", "Off";
    number_of_points: "Anzahl der Punkte", "Number of points";
    automatic: "Automatisch", "Automatic";
    few: "20.000", "20,000";
    medium: "50.000", "50,000";
    many: "100.000", "100,000";
    before_recycling: "Vor dem Papierkorb", "Before recycling";
    ask_first: "Nachfragen", "Ask";
    do_not_ask: "Nicht nachfragen", "Do not ask";
    assistant: "KI-Assistent", "AI assistant";
    prompt: "Frage an die KI", "Question for the AI";
    prompt_placeholders: "{path} und {size} werden durch Pfad und Größe ersetzt. Leer lassen für den Standardtext.", "{path} and {size} are replaced by path and size. Leave empty for the default text.";
    default_prompt: "Bitte hilf mir, das hier ordentlich von meinem Windows-PC zu entfernen, mit allen Abhängigkeiten und Resten (Dienste, Autostart, Registry, AppData):\n\n{path}\nGröße: {size}\n\nErkläre mir zuerst, wozu es gehört und ob ich es gefahrlos entfernen kann. Nutze wenn möglich das offizielle Deinstallationsprogramm. Lösche nichts, bevor ich zugestimmt habe.", "Please help me remove this from my Windows PC properly, with all its dependencies and leftovers (services, autostart, registry, AppData):\n\n{path}\nSize: {size}\n\nFirst explain what it belongs to and whether I can remove it safely. Use the official uninstaller if there is one. Do not delete anything before I agree.";
}

pub fn ask(assistant: &str) -> String {
    pick(
        format!("Sauber entfernen mit {assistant}"),
        format!("Remove cleanly with {assistant}"),
    )
}

pub fn about_assistant(assistant: Assistant) -> &'static str {
    match assistant {
        Assistant::Claude => pick(
            "Öffnet einen Chat mit vorbereiteter Frage, in der Claude-App oder im Browser. \
             Claude erklärt dir die Schritte. Pfad und Größe stehen in der Frage.",
            "Opens a chat with a prepared question, in the Claude app or the browser. Claude \
             explains the steps. The question contains the path and size.",
        ),
        Assistant::ClaudeCode => pick(
            "Öffnet eine Sitzung in der Claude-App, die selbst auf deinem PC arbeiten kann. \
             Lies genau, was sie tun will, bevor du zustimmst.",
            "Opens a session in the Claude app that can work on your PC itself. Read carefully \
             what it wants to do before you agree.",
        ),
        Assistant::ChatGpt => pick(
            "Öffnet ChatGPT im Browser. Die Frage wird dort womöglich sofort abgeschickt. Pfad \
             und Größe stehen in der Frage.",
            "Opens ChatGPT in the browser, which may send the question right away. It contains \
             the path and size.",
        ),
    }
}

pub fn obstacle(obstacle: Obstacle) -> &'static str {
    match obstacle {
        Obstacle::Scanning => pick(
            "Löschen geht, sobald der Scan fertig ist.",
            "You can delete once the scan is done.",
        ),
        Obstacle::Busy => deleting(),
        Obstacle::Root => pick(
            "Wähle einen Ordner oder eine Datei darin aus.",
            "Choose a folder or file inside of it.",
        ),
        Obstacle::Protected => pick(
            "Geschützt: Windows oder dein Benutzerkonto braucht das.",
            "Protected: Windows or your account needs this.",
        ),
    }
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

pub fn contains_unreadable(n: u64) -> String {
    let count = count(n);
    pick(
        format!(
            "Achtung: {count} Ordner darin ließen sich nicht lesen. Ihr Inhalt fehlt in diesen Zahlen."
        ),
        format!(
            "Careful: {count} of the folders in it could not be read. These numbers do not include their contents."
        ),
    )
}

pub fn differs_from_scan(n: u64) -> String {
    let files = files(n);
    pick(
        format!("Der Inhalt hat sich seit dem Scan geändert. Da waren es {files}."),
        format!("The contents have changed since the scan, which found {files}."),
    )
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
        FileType::Code => pick("Programme, Code", "Programs, code"),
        FileType::Document => pick("Dokumente", "Documents"),
        FileType::Audio => pick("Audio", "Audio"),
        FileType::Archive => pick("Archive", "Archives"),
        FileType::Other => pick("Sonstiges", "Other"),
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
