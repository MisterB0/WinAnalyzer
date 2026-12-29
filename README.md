# WinAnalyzer

See what takes up space on a Windows drive.

WinAnalyzer is in early development. Today it is a fast command line scanner. The goal is a desktop app that shows your files as points in several 2D and 3D views, which you can explore by zooming in.

## Usage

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

## How it counts

- Sizes are the space a file occupies on disk. Cloud files that are only available online therefore count as almost nothing, and scanning does not download them.
- Symlinks and junctions are not followed, so nothing is counted twice through them.
- Files with several hard links are counted once per link. Folders like `C:\Windows` appear larger than they are.
- WinAnalyzer only reads. It changes nothing on your drive and makes no network connections of its own.

## Building

You need [Rust](https://rustup.rs) 1.95 or newer on Windows 10 or 11.

```
cargo build --release
```

The program is then at `target\release\winanalyzer.exe`.

## Project layout

- `crates/core`: scanner and size tree, independent of any user interface
- `crates/cli`: the command line program
- `prototype`: throwaway browser prototype of the planned views, with made-up data

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
