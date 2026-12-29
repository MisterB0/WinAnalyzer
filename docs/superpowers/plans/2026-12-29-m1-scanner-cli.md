# Meilenstein 1: Scanner und CLI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `winanalyzer C:\` scannt ein Laufwerk oder einen Ordner parallel und zeigt die größten Einträge mit belegtem Platz.

**Architecture:** `scan()` läuft auf dem aufrufenden Thread und besitzt den Baum allein. Arbeits-Threads holen Ordner aus einer Warteschlange, lesen sie über die Windows-API und schicken je Ordner ein Paket zurück. `scan()` fügt es ein, vergibt die Kennungen und stellt die Unterordner in die Warteschlange. Die spätere App startet `scan()` auf einem eigenen Thread.

**Tech Stack:** Rust 1.95, Edition 2024, `windows-sys` 0.101, `tempfile` 3 (nur Tests), GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-29-winanalyzer-design.md`

## Global Constraints

- `rust-version = "1.95"`, Ziel `x86_64-pc-windows-msvc`, Windows 10 und 11
- Lizenz `MIT OR Apache-2.0`
- `unsafe` nur in `crates/core/src/win.rs`. Core: `#![deny(unsafe_code)]` mit `#[allow(unsafe_code)]` nur an `mod win`. CLI: `#![forbid(unsafe_code)]`
- Die App liest nur und stellt keine Netzwerkverbindung her
- Intern immer `\\?\`-Pfade
- Kein Fehler in einem Unterordner beendet den Scan
- Standardgröße ist der belegte Platz (`allocated`)
- Code, Kommentare, CLI-Ausgabe und README auf Englisch. Die zweisprachige Oberfläche folgt in Meilenstein 5
- Keine weiteren Abhängigkeiten in diesem Meilenstein

## Review Focus

1. **`winanalyzer C:` ohne Backslash:** Windows versteht darunter den aktuellen Ordner auf C:. Erwartet wird das ganze Laufwerk. (Task 4)
2. **Ordner mit sehr vielen Dateien:** Das Ergebnis passt nicht in einen Puffer. Es darf nichts fehlen oder doppelt sein. (Task 3)
3. **Namen, die auf Punkt oder Leerzeichen enden:** Normale Pfade kürzen sie. Der Ordner muss trotzdem gelesen werden. (Task 3)
4. **Der gewählte Startordner ist selbst eine Junction:** Er wurde bewusst gewählt und wird gescannt, statt leer zu erscheinen. (Task 4)
5. **Ausgabe in eine Pipe, die früh schließt** (`| Select-Object -First 1`): sauberes Ende ohne Panic. (Task 5)

## Geprüfte Fakten

Mit einer Wegwerf-Probe auf Windows 11 bestätigt:
- `FILE_ID_BOTH_DIR_INFO` ist in `windows-sys` 0.101 verfügbar. Nötige Features: `Win32_Foundation`, `Win32_Storage_FileSystem`, `Win32_Security`, `Win32_System_IO`.
- Bei gesetztem `FILE_ATTRIBUTE_REPARSE_POINT` steht der Reparse-Tag im Feld `EaSize`. Junctions liefern `0xA0000003`, Symlinks `0xA000000C`, beide mit Name-Surrogate-Bit `0x20000000`.
- Nur online verfügbare OneDrive-Dateien melden ihren geringen belegten Platz, und beim Lesen der Ordner wird nichts heruntergeladen.

## Dateien

```
Cargo.toml                      Workspace, gemeinsame Metadaten und Lints
.gitignore  LICENSE-MIT  LICENSE-APACHE  README.md
.github/workflows/ci.yml
crates/core/src/lib.rs          Öffentliche Schnittstelle
crates/core/src/file_type.rs    Endung -> Dateityp
crates/core/src/tree.rs         Datenmodell und Summen
crates/core/src/batch.rs        Ordnerpaket zwischen Leser und Baum
crates/core/src/win.rs          Einziges Modul mit unsafe
crates/core/src/queue.rs        Warteschlange der offenen Ordner
crates/core/src/scan.rs         Ablauf, Abbruch, Fortschritt
crates/core/tests/common/mod.rs Hilfen: Junction, gesperrter Ordner
crates/core/tests/scan.rs       Tests auf echten temporären Ordnern
crates/cli/src/main.rs          Einstieg und Ausgabe
crates/cli/src/args.rs          Argumente
crates/cli/src/format.rs        Größen und Tabelle
crates/cli/tests/cli.rs         Tests der fertigen .exe
```

---

### Task 1: Workspace, CI und Dateitypen

**Files:** Create: `Cargo.toml`, `.gitignore` (`/target`), beide Lizenzen, `README.md` (Name, ein Satz Zweck, „early development“), `.github/workflows/ci.yml`, `crates/core/Cargo.toml` (Paket `winanalyzer-core`), `crates/core/src/{lib,file_type}.rs`. `Cargo.lock` wird committet.

**Interfaces:**
- Produces:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FileType { Video, Image, Game, Code, Document, Audio, Archive, Other }
impl FileType {
    pub const COUNT: usize = 8;
    pub const ALL: [FileType; Self::COUNT];
    pub fn from_name(name: &[u16]) -> FileType; // UTF-16, wie Windows es liefert
}
```

- [ ] **Step 1:** `git init -b main`, Workspace und Core-Crate anlegen. Vorhandene Ordner `docs/` und `prototype/` in den ersten Commit aufnehmen.
- [ ] **Step 2: Tests schreiben** in `file_type.rs`

```rust
fn t(s: &str) -> FileType { FileType::from_name(&s.encode_utf16().collect::<Vec<_>>()) }

#[test] fn known_extensions() {
    for (name, want) in [("a.mp4", Video), ("a.jpg", Image), ("a.pak", Game), ("a.exe", Code), ("a.dll", Code),
        ("a.rs", Code), ("a.pdf", Document), ("a.flac", Audio), ("a.zip", Archive), ("a.sys", Other)] {
        assert_eq!(t(name), want, "{name}");
    }
}
#[test] fn case_is_ignored() { assert_eq!(t("FILM.MKV"), Video); }
#[test] fn only_last_extension_counts() { assert_eq!(t("photo.jpg.zip"), Archive); }
#[test] fn without_extension_is_other() {
    for n in ["README", ".mp4", "name.", "", "a.sehrlangeendung"] { assert_eq!(t(n), Other, "{n}"); }
}
#[test] fn invalid_unicode_is_other() { assert_eq!(FileType::from_name(&[0xD800, 0x2E, 0xD800]), Other); }
```

- [ ] **Step 3:** `cargo test -p winanalyzer-core file_type` ausführen. Erwartet: Kompilierfehler, `from_name` fehlt.
- [ ] **Step 4:** Implementieren. Endung in einen festen ASCII-Puffer kleinschreiben, dann `match`, ohne Speicheranforderung je Datei. Endungen:
  - Video: mp4 mkv mov avi wmv webm m4v mpg mpeg ts
  - Image: jpg jpeg png gif webp bmp tif tiff heic avif svg ico psd raw cr2 cr3 nef arw dng
  - Game: pak vpk bsa ba2 wad uasset ucas utoc rpf forge assets bundle
  - Code: exe dll msi lib obj pdb rlib rs c h cpp hpp cs java class jar js mjs jsx tsx py pyc go rb php html css json xml yaml yml toml sql sh ps1 bat wasm
  - Document: pdf doc docx xls xlsx ppt pptx odt ods odp txt md rtf epub csv
  - Audio: mp3 flac wav ogg opus m4a aac wma aiff mid
  - Archive: zip 7z rar tar gz xz bz2 zst cab iso img vhd vhdx
- [ ] **Step 5:** Tests erneut ausführen. Erwartet: 5 bestanden.
- [ ] **Step 6:** CI anlegen: `windows-latest`, bei Push und Pull Request, `permissions: contents: read`, `actions/checkout@v7`. Zwei parallele Jobs: `lint` (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`) und `test` (`cargo test --workspace --locked`, `cargo build --release --locked`). Rust 1.95 über `rustup toolchain install`. Alle Befehle vorher lokal ausführen.
- [ ] **Step 7:** Commit `feat: add workspace and file type detection`

---

### Task 2: Datenmodell und Summen

**Files:** Create: `crates/core/src/{batch,tree}.rs`

**Interfaces:**
- Consumes: `FileType`
- Produces:
```rust
// batch.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind { File, Dir, Link } // Link: angezeigt, nie verfolgt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadStatus { Pending, Complete, AccessDenied, Vanished, Failed(u32) } // u32: Windows-Fehlercode
pub struct DirBatch { /* gemeinsamer Namenspuffer + Einträge */ pub status: ReadStatus }
impl DirBatch {
    pub fn new() -> Self; // status = Pending
    pub fn push(&mut self, name: &[u16], kind: EntryKind, logical: u64, allocated: u64, modified: u32);
    pub fn len(&self) -> usize;
}
// tree.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(u32);
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirTotals { pub logical: u64, pub allocated: u64, pub files: u64, pub dirs: u64,
                       pub allocated_by_type: [u64; FileType::COUNT] }
impl Tree {
    pub const ROOT: NodeId;
    pub fn new(root_path: &Path) -> Tree;
    pub fn insert(&mut self, dir: NodeId, batch: &DirBatch); // höchstens einmal je Ordner
    pub fn children(&self, dir: NodeId) -> impl Iterator<Item = NodeId> + '_; // leer bei Dateien und Links
    pub fn parent(&self, id: NodeId) -> Option<NodeId>;
    pub fn name(&self, id: NodeId) -> OsString; // Wurzel: root_path
    pub fn path(&self, id: NodeId) -> PathBuf;
    pub fn kind(&self, id: NodeId) -> EntryKind;
    pub fn logical(&self, id: NodeId) -> u64;    // bei Ordnern die Summe
    pub fn allocated(&self, id: NodeId) -> u64;  // bei Ordnern die Summe
    pub fn modified(&self, id: NodeId) -> u32;   // Sekunden seit 1970, UTC
    pub fn file_type(&self, id: NodeId) -> FileType;
    pub fn totals(&self, dir: NodeId) -> Option<&DirTotals>; // None bei Dateien und Links
    pub fn status(&self, dir: NodeId) -> Option<ReadStatus>; // neue Ordner: Pending
}
```

`dirs` zählt alle Unterordner ohne den Ordner selbst. Links zählen weder als Datei noch als Ordner und haben Größe 0.

- [ ] **Step 1: Tests schreiben** in `tree.rs`. Hilfsfunktion `find(&Tree, NodeId, &str) -> NodeId` sucht ein Kind nach Namen.
  - `totals_reach_every_ancestor`: Wurzel mit `a/` und `x.mp4` (logisch 10, belegt 16), `a/` mit `b/`, `b/` mit `y.zip` (5, 8). Erwartet: Wurzel `allocated == 24`, `logical == 15`, `files == 2`, `dirs == 2`, Video 16, Archive 8. `a` hat `allocated == 8`, `dirs == 1`.
  - `insertion_order_does_not_change_totals`: zwei Geschwisterordner in beiden Reihenfolgen einfügen, `totals(ROOT)` ist gleich.
  - `parent_equals_sum_of_children`: für jeden Ordner eines dreistufigen Baums ist `allocated(dir)` die Summe über `children(dir)`.
  - `links_have_no_size`: Link mit übergebener Größe 99 ergibt `allocated == 0`, `files == 0`, `totals(link) == None`, keine Kinder.
  - `invalid_unicode_survives`: Name `[0xD800, 0x61]` kommt über `name().encode_wide()` unverändert zurück.
  - `path_joins_names`: Wurzel `\\?\C:\` mit `a\b` ergibt `\\?\C:\a\b`, ohne doppelten Backslash.
  - `failed_dir_keeps_entries_read_so_far`: Paket mit einem Eintrag und `Failed(5)` ergibt ein Kind und genau diesen Status.
- [ ] **Step 2:** `cargo test -p winanalyzer-core tree` ausführen. Erwartet: Kompilierfehler, `Tree` fehlt.
- [ ] **Step 3:** Implementieren: ein Array je Feld, Kinder eines Ordners hintereinander, ein gemeinsamer `Vec<u16>` für Namen. Summen und Status nur für Ordner in einer eigenen Tabelle. `insert` summiert zuerst das Paket und addiert dann einmal je übergeordnetem Ordner. Zielgröße laut Spec: höchstens 150 MB je Million Dateien.
- [ ] **Step 4:** Tests erneut ausführen. Erwartet: 7 bestanden.
- [ ] **Step 5:** Commit `feat: add file tree with aggregated totals`

---

### Task 3: Ordner über die Windows-API lesen

**Files:** Create: `crates/core/src/win.rs`, `crates/core/tests/common/mod.rs`. Tests stehen in `win.rs` und binden die Hilfen per `#[path = "../tests/common/mod.rs"] mod common;` ein. `common/mod.rs` beginnt mit `#![allow(dead_code)]`, weil nicht jeder Test alle Hilfen nutzt.

**Interfaces:**
- Consumes: `DirBatch`, `EntryKind`, `ReadStatus`
- Produces:
```rust
pub(crate) struct DirReader { buffer: Vec<u64> } // 64 KiB, 8-Byte-Ausrichtung
impl DirReader {
    pub(crate) fn new() -> Self;
    pub(crate) fn read(&mut self, path: &[u16], batch: &mut DirBatch); // path: \\?\, ohne Null; setzt batch.status
}
pub fn volume_used(path: &Path) -> std::io::Result<u64>; // gesamt minus insgesamt frei
// tests/common/mod.rs
pub fn junction(link: &Path, target: &Path);       // cmd /c mklink /J, prüft den Exitcode
pub struct Locked(PathBuf);                        // icacls /inheritance:r, Drop: icacls /reset
impl Locked { pub fn new(dir: &Path) -> Self; }    // prüft, dass std::fs::read_dir danach scheitert
pub fn verbatim(path: &Path) -> PathBuf;           // \\?\ voranstellen
```

- [ ] **Step 1: Tests schreiben**
  - `reads_names_sizes_and_kinds`: Datei mit 10.000 Bytes und ein Unterordner. Genau 2 Einträge, `logical == 10_000`, `allocated >= 10_000`, Status `Complete`. `.` und `..` fehlen.
  - `empty_directory_is_complete`: 0 Einträge, `Complete`.
  - `more_entries_than_one_buffer`: 3.000 leere Dateien mit je 60 Zeichen langem Namen. Genau 3.000 verschiedene Namen.
  - `junction_is_a_link`: Eintrag hat `EntryKind::Link`.
  - `denied_directory`: mit `Locked` ergibt sich `AccessDenied` und 0 Einträge.
  - `missing_directory`: `Vanished`.
  - `trailing_dot_and_space`: über `\\?\` angelegte Ordner `dot.` und `space ` mit je einer Datei werden gelesen.
  - `modified_time_matches_std`: Abweichung zu `std::fs::metadata().modified()` höchstens 1 s.
  - `filetime_before_1970_is_zero`: Umrechnung von `0` ergibt `0`, von `116_444_736_010_000_000` ergibt `1`.
- [ ] **Step 2:** `cargo test -p winanalyzer-core win` ausführen. Erwartet: Kompilierfehler, `DirReader` fehlt.
- [ ] **Step 3:** Implementieren:
  - `CreateFileW` mit `FILE_LIST_DIRECTORY`, allen drei Share-Rechten, `OPEN_EXISTING`, `FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL`. Handle in einem Typ mit `Drop`.
  - `GetFileInformationByHandleEx(FileIdBothDirectoryInfo)` wiederholen. `ERROR_NO_MORE_FILES` beendet immer erfolgreich, `ERROR_FILE_NOT_FOUND` nur beim ersten Aufruf nach dem Öffnen.
  - Link, wenn Reparse-Attribut gesetzt ist und `EaSize & 0x2000_0000 != 0`. Alle anderen Reparse-Ordner sind `Dir`.
  - Fehlercodes: `ERROR_ACCESS_DENIED` wird `AccessDenied`. `ERROR_FILE_NOT_FOUND` und `ERROR_PATH_NOT_FOUND` werden `Vanished`. Alles andere wird `Failed(code)`.
  - Vor jedem Zugriff prüfen, dass Eintrag und Name im Puffer liegen. Sonst `Failed(ERROR_INVALID_DATA)`.
  - `volume_used` über `GetDiskFreeSpaceExW`. Jeder `unsafe`-Block bekommt einen `// SAFETY:`-Kommentar.
- [ ] **Step 4:** Tests erneut ausführen. Erwartet: 9 bestanden, keine Reste im Temp-Ordner.
- [ ] **Step 5:** Commit `feat: read directories through the Windows API`

---

### Task 4: Paralleler Scan

**Files:** Create: `crates/core/src/{queue,scan}.rs`, `crates/core/tests/scan.rs`

**Interfaces:**
- Consumes: `Tree`, `DirBatch`, `DirReader`
- Produces:
```rust
// queue.rs, Mutex + Condvar
pub(crate) struct Job { pub dir: NodeId, pub path: Vec<u16> }
impl JobQueue { pub(crate) fn push_all(&self, jobs: Vec<Job>); pub(crate) fn pop(&self) -> Option<Job>; // blockiert; None nach close()
                pub(crate) fn close(&self); }
// scan.rs
pub struct ScanOptions { pub threads: NonZeroUsize } // Default: verfügbare Kerne, höchstens 16
#[derive(Clone, Debug, Default)]
pub struct ScanStats { pub denied: u64, pub vanished: u64, pub failed: u64, pub links: u64,
                       pub complete: bool, pub elapsed: Duration }
pub struct ScanResult { pub tree: Tree, pub stats: ScanStats }
#[derive(Debug)]
pub enum ScanError { NotFound(PathBuf), NotADirectory(PathBuf), RootUnreadable(PathBuf, ReadStatus), InvalidPath(std::io::Error) }
pub fn scan(root: &Path, options: &ScanOptions, cancel: &AtomicBool,
            on_progress: &mut dyn FnMut(&Tree, &ScanStats)) -> Result<ScanResult, ScanError>;
pub fn normalize_root(root: &Path) -> std::io::Result<PathBuf>;
```

`ScanError` implementiert `Display` und `Error`. `complete` ist nur dann `false`, wenn der Scan abgebrochen wurde. Nicht lesbare Ordner stehen in den Zählern.

- [ ] **Step 1: Tests schreiben**
  - `normalize_root`: `C:` und `C:\` ergeben `\\?\C:\`, `\\srv\share\x` ergibt `\\?\UNC\srv\share\x`, `\\?\C:\x` bleibt gleich, ein relativer Pfad wird absolut.
  - `finds_everything`: 4 Ebenen mit je 3 Ordnern und je 5 Dateien zu 100 Bytes, einmal mit 1 und einmal mit 8 Threads. `files`, `dirs` und `logical` sind exakt und in beiden Läufen gleich.
  - `junction_loop_terminates`: Junction auf den eigenen Elternordner. `links == 1`, Dateien werden einmal gezählt.
  - `junction_as_root_is_scanned`: Start auf einer Junction liefert den Inhalt des Ziels.
  - `denied_folder_does_not_stop_scan`: ein gesperrter neben einem lesbaren Ordner. `denied == 1`, `status(gesperrt) == AccessDenied`, die lesbare Datei ist gezählt, `complete == true`.
  - `long_paths`: 12 verschachtelte Ordner mit je 40 Zeichen, unten eine Datei. Sie wird gefunden, ihr Pfad ist länger als 260 Zeichen.
  - `cancel_returns_partial_result`: `on_progress` setzt `cancel` beim ersten Aufruf. Ergebnis ist `Ok` mit `complete == false`, der Aufruf endet innerhalb von 5 s.
  - `cancelled_before_start`: `cancel` ist schon gesetzt. `Ok`, `complete == false`.
  - `bad_roots`: fehlender Pfad ergibt `NotFound`, eine Datei `NotADirectory`, ein gesperrter Ordner `RootUnreadable`.
- [ ] **Step 2:** `cargo test -p winanalyzer-core` ausführen. Erwartet: Kompilierfehler, `scan` fehlt.
- [ ] **Step 3:** Implementieren:
  - `std::thread::scope`, Rückkanal `mpsc::sync_channel(threads * 4)`, je Thread ein `DirReader`.
  - Warteschlange arbeitet den neuesten Eintrag zuerst ab, damit nur wenige Pfade gleichzeitig im Speicher liegen. Der Vorrang für den betrachteten Ordner kommt in Meilenstein 3 an dieselbe Stelle.
  - `scan()` zählt offene Ordner und endet bei 0. Es wartet mit `recv_timeout(50 ms)` und prüft dabei `cancel`.
  - Beim Ende zuerst die Warteschlange schließen, dann den Empfänger verwerfen. So kann kein Thread beim Senden hängen bleiben.
  - `on_progress` nach dem ersten Paket, danach höchstens alle 100 ms und einmal am Ende.
- [ ] **Step 4:** Tests ausführen, danach die Scan-Tests zehnmal hintereinander, um Wettläufe zu finden. Erwartet: jedes Mal grün.
- [ ] **Step 5:** Commit `feat: scan directory trees in parallel`

---

### Task 5: Kommandozeile

**Files:** Create: `crates/cli/Cargo.toml` (Paket und Programm `winanalyzer`), `crates/cli/src/{main,args,format}.rs`, `crates/cli/tests/cli.rs`. Modify: `README.md`

**Interfaces:**
- Consumes: `scan`, `ScanOptions`, `ScanResult`, `ScanError`, `volume_used`, `normalize_root`
- Produces:
```rust
pub struct Args { pub path: PathBuf, pub top: usize /* 20 */, pub threads: Option<NonZeroUsize>, pub logical: bool }
pub enum Command { Scan(Args), Help, Version }
pub fn parse(args: impl Iterator<Item = OsString>) -> Result<Command, String>;
pub fn size(bytes: u64) -> String;
```

Aufruf: `winanalyzer <PATH> [--top N] [--threads N] [--logical] [--help] [--version]`. Exitcodes: 0 fertig, 1 Scan nicht möglich, 2 falscher Aufruf. Beispielausgabe:

```
C:\  823.4 GiB in 1,204,881 files, 187,220 folders (12.3 s)

   410.2 GiB  49.8%  Users\
   160.0 GiB  19.4%  Program Files\
     9.1 GiB   1.1%  (12 more)

Not accounted for: 14.2 GiB (protected folders, shadow copies, file system data)
3 folders could not be read. Run as administrator to include them.
```

Die Tabelle zeigt die direkten Einträge des Startordners. `Not accounted for` erscheint nur beim Scan eines ganzen Laufwerks mit belegtem Platz. Ist die gescannte Summe größer, steht dort `Scanned size exceeds used space because hard links are counted more than once.` Pfade werden ohne `\\?\` angezeigt.

- [ ] **Step 1: Unit-Tests schreiben**
  - `size`: `0` ergibt `0 B`, `1023` ergibt `1023 B`, `1024` ergibt `1.0 KiB`, `1_073_741_824` ergibt `1.0 GiB`, `1_048_575` ergibt `1.0 MiB` (nicht `1024.0 KiB`).
  - `parse`: Standardwerte. `--top 5` und `--logical` vor und nach dem Pfad. Fehler bei fehlendem Pfad, zwei Pfaden, unbekannter Option, `--top` ohne Zahl und `--threads 0`.
- [ ] **Step 2: Tests der `.exe` schreiben** über `env!("CARGO_BIN_EXE_winanalyzer")`
  - `lists_largest_first`: Ordner `big` (1 MiB) und `small` (1 KiB). Exitcode 0, `big` steht vor `small`.
  - `top_groups_the_rest`: 5 Dateien mit `--top 2` ergeben `(3 more)`.
  - `missing_path`: Exitcode 1, Pfad steht in stderr, stdout ist leer.
  - `bad_usage`: Exitcode 2.
  - `closed_pipe`: stdout-Ende sofort schließen. Kein `panicked` in stderr, Exitcode 0.
- [ ] **Step 3:** `cargo test -p winanalyzer` ausführen. Erwartet: Kompilierfehler.
- [ ] **Step 4:** Implementieren. Ausgabe mit `writeln!` auf gesperrtes stdout, `BrokenPipe` gilt als Erfolg. Fortschritt nur auf stderr und nur im Terminal, höchstens alle 100 ms auf einer Zeile.
- [ ] **Step 5:** Tests erneut ausführen. Erwartet: alle bestanden.
- [ ] **Step 6: Am echten System prüfen** mit dem Release-Build:
  - Laufwerk komplett scannen: endet ohne Absturz, Summe und `Not accounted for` sind plausibel zur Anzeige in Windows.
  - OneDrive-Ordner scannen, freien Platz vorher und nachher vergleichen: Es wurde nichts heruntergeladen.
  - Einen Ordner mit lokalen Dateien mit „Größe auf Datenträger“ im Explorer vergleichen. Abweichungen erklären.
- [ ] **Step 7:** README ergänzen: Bauen, Aufruf, Beispielausgabe mit erfundenen Zahlen, bekannte Grenze Hardlinks, Lizenz. Keine Tempo-Versprechen vor Meilenstein 2.
- [ ] **Step 8:** `cargo fmt --all --check`, Clippy, alle Tests und Release-Build ausführen, dann Commit `feat: add command line scanner`

## Fertig, wenn
- Ein ganzes Laufwerk wird gescannt und die größten Einträge erscheinen.
- Alle CI-Befehle laufen lokal grün. Die CI selbst läuft erst, wenn das Repository auf GitHub liegt. Das Veröffentlichen gehört nicht zu diesem Plan.
