# WinAnalyzer

See what takes up space on a Windows drive, as thousands of points you can fly through.

![Files fly into boxes during the scan, then form a cloud and a tree](docs/images/demo.gif)

WinAnalyzer shows every large file as a point and combines the small ones. The points find their place while the scan is still running, and you can switch between three views at any time.

| View | What it shows |
|---|---|
| Boxes | Folders as nested boxes. More floor space means more disk space |
| Cloud | A cluster for each file type, new files in front and old ones behind |
| Tree | Trunk and branches made of nothing but files. Thicker branches mean more disk space |

All views work in 3D and 2D. The app speaks English and German.

## Download

Get the zip file from the [releases page](../../releases), unpack it and start `winanalyzer-app.exe`. Nothing needs to be installed. You need Windows 10 or 11 (64-bit) and a graphics card with a current driver.

The program is not signed yet, so Windows may warn that it protected your PC. If you trust the download, choose **More info** and **Run anyway**. The release page lists a SHA-256 checksum to compare with.

## Using the app

Choose a drive or a folder to start. You can also pass one on the command line: `winanalyzer-app.exe D:\Photos`.

| Input | Effect |
|---|---|
| Mouse wheel | Zoom. In boxes and tree, opens the folder under the pointer or closes it again |
| Drag | Turn in 3D, move in 2D |
| Drag with the right button | Move |
| Click on a point, a folder name or a list entry | Go to that folder and select the file |
| Right-click | Open, show in Explorer, copy path |
| Click on a file type | Highlight files of that type |
| Ctrl+F | Search by name |
| Esc | End the search, or go up one folder |

If your computer cannot keep up, WinAnalyzer reduces the number of points.

### Cleaning up

The panel at the lower right shows the selected file, or the folder you are in, with these buttons:

- **Open** and **In Explorer**
- **Recycle** moves it to the recycle bin. The space becomes free when you empty the bin.
- **Delete for good** skips the bin. This cannot be undone, so it takes an extra confirmation.
- **Remove cleanly with Claude** opens Claude with a prepared question about how to uninstall it properly. In the settings you can choose Claude Code, which can do the work on your PC, or ChatGPT instead, and change the question. WinAnalyzer only opens a link that contains the path and size. Claude shows you the question before you send it. ChatGPT may send it right away.

Before anything is deleted, WinAnalyzer reads the folder again and shows you the full path with the current size and number of files. If something is added, removed or renamed while the question is open, it stops. Changes within files that were already there do not stop it. You can switch off the question for the recycle bin in the settings. It still comes up if the number of files or their size has changed since the scan, if parts cannot be read, or if they belong to a program or to OneDrive.

Protected and never deleted: drives, the Windows folder, user profiles, the folders for programs and for program data themselves, and your own folders such as Documents and Downloads, wherever you have moved them. What is inside of your own folders can be deleted. Nothing can be deleted while a scan is running.

### Settings

Language (German, English or like Windows), the view at the start, animations, number of points, the question before recycling, and the AI assistant. They are stored in `%APPDATA%\WinAnalyzer`. `--lang en` or `--lang de` sets the language for one start.

## On the phone

[`mobile`](mobile) contains an app for iPhone (iOS 27) and Android (11 or newer) that shares the views with the desktop app. It shows photos, videos and files as points, and deletes the ones you mark. There is no ready-made download yet, so you have to build it. The [instructions](mobile/README.md) are in German.

An iPhone only lets an app see the photo library and folders that you pick. The storage of other apps stays hidden.

## Command line

```
winanalyzer C:
```

```
C:\  412.6 GiB in 1,204,881 files, 187,220 folders (12.3 s)

   205.1 GiB   49.7%  Users\
    96.4 GiB   23.4%  Games\
    61.0 GiB   14.8%  Program Files\
    50.1 GiB   12.1%  (17 more)

Not accounted for: 9.8 GiB (protected folders, shadow copies, file system data)
3 folders could not be read. Run as administrator to include more.
```

The numbers above are made up to show the format.

| Option | Meaning |
|---|---|
| `--top N` | Number of entries to list (default 20) |
| `--logical` | Show file sizes instead of the space occupied on disk |
| `--threads N` | Number of reader threads (default: one per core, at most 16) |

## Speed

Scanning `C:\` with 2.28 million files in 428,000 folders took 9.1 seconds without administrator rights (Core i5-12400F, NVMe SSD, Windows 11, folder data already cached by Windows, median of three runs of the command line program). The first scan after a restart takes longer.

## How it counts

- Sizes are the space a file occupies on disk. Cloud files that are only available online therefore count as almost nothing, and scanning does not download them.
- Symlinks and junctions are not followed, so nothing is counted twice through them.
- Files with several hard links are counted once per link. Folders like `C:\Windows` appear larger than they are.
- Scanning only reads. Files change only when you delete them in the app, and WinAnalyzer makes no network connections of its own.

## Building

You need [Rust](https://rustup.rs) 1.95 or newer on Windows 10 or 11.

```
cargo build --release
```

The programs are then at `target\release\winanalyzer-app.exe` and `target\release\winanalyzer.exe`.

`pwsh scripts/package.ps1` builds the zip file for a release.

## Project layout

- `crates/core`: scanner and size tree, independent of any user interface
- `crates/app`: the desktop app, drawn with [egui](https://github.com/emilk/egui) and [wgpu](https://wgpu.rs)
- `crates/cli`: the command line program
- `crates/mobile` and `mobile`: the phone app, drawn with [Flutter](https://flutter.dev)
- `prototype`: throwaway browser prototype of the views, with made-up data
- `docs`: design, plans and measurements, in German

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
