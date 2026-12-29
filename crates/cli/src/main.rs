#![forbid(unsafe_code)]

mod args;
mod format;

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use args::{Args, Command};
use format::{count, display_path, plural, size, unaccounted};
use winanalyzer_core::{
    EntryKind, NodeId, ScanOptions, ScanResult, ScanStats, Tree, scan, volume_used,
};

fn main() -> ExitCode {
    let output = match args::parse(std::env::args_os().skip(1)) {
        Ok(Command::Help) => format!("{}\n", args::USAGE),
        Ok(Command::Version) => format!("winanalyzer {}\n", env!("CARGO_PKG_VERSION")),
        Ok(Command::Scan(args)) => match run(&args) {
            Ok(report) => report,
            Err(error) => {
                eprintln!("error: {error}");
                return ExitCode::from(1);
            }
        },
        Err(error) => {
            eprintln!("error: {error}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    match io::stdout().lock().write_all(output.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader has seen enough, as in `winanalyzer C: | Select-Object -First 5`.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: cannot write output: {error}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &Args) -> Result<String, winanalyzer_core::ScanError> {
    let mut options = ScanOptions::default();
    if let Some(threads) = args.threads {
        options.threads = threads;
    }
    let show_progress = io::stderr().is_terminal();
    let result = scan(
        &args.path,
        &options,
        &AtomicBool::new(false),
        &mut |tree, stats| {
            if show_progress {
                progress(tree, stats);
            }
            None
        },
    )?;
    Ok(report(&result, args))
}

/// Rewrites one line on stderr, and clears it when the scan is done.
fn progress(tree: &Tree, stats: &ScanStats) {
    let line = match tree.totals(Tree::ROOT) {
        Some(totals) if !stats.complete => {
            format!(
                "{} in {}",
                size(totals.allocated),
                plural(totals.files, "file")
            )
        }
        _ => String::new(),
    };
    // Progress is a courtesy, so a failed write does not matter.
    let _ = write!(io::stderr(), "\r{line:<60}\r");
}

fn report(result: &ScanResult, args: &Args) -> String {
    let tree = &result.tree;
    let stats = &result.stats;
    let bytes = |id: NodeId| {
        if args.logical {
            tree.logical(id)
        } else {
            tree.allocated(id)
        }
    };
    let total = bytes(Tree::ROOT);
    let (files, dirs) = tree
        .totals(Tree::ROOT)
        .map_or((0, 0), |t| (t.files, t.dirs));
    let root = tree.path(Tree::ROOT);

    let mut lines = vec![
        format!(
            "{}  {} in {}, {} ({:.1} s)",
            display_path(&root),
            size(total),
            plural(files, "file"),
            plural(dirs, "folder"),
            stats.elapsed.as_secs_f64()
        ),
        String::new(),
    ];

    let row = |bytes: u64, name: &str| {
        let percent = 100.0 * bytes as f64 / total.max(1) as f64;
        format!("{:>12}  {percent:>5.1}%  {name}", size(bytes))
    };
    let mut children: Vec<NodeId> = tree.children(Tree::ROOT).collect();
    children.sort_by_key(|&id| std::cmp::Reverse(bytes(id)));
    let (top, rest) = children.split_at(args.top.min(children.len()));
    for &id in top {
        let mut name = tree.name(id).to_string_lossy().into_owned();
        if tree.kind(id) == EntryKind::Dir {
            name.push('\\');
        }
        lines.push(row(bytes(id), &name));
    }
    if !rest.is_empty() {
        let sum = rest.iter().map(|&id| bytes(id)).sum();
        lines.push(row(sum, &format!("({} more)", count(rest.len() as u64))));
    }

    let mut notes = Vec::new();
    // Only a whole drive can be compared with what Windows reports for it.
    if !args.logical
        && root.parent().is_none()
        && let Ok(used) = volume_used(&root)
    {
        notes.push(unaccounted(used, total));
    }
    if stats.denied > 0 {
        notes.push(format!(
            "{} could not be read. Run as administrator to include more.",
            plural(stats.denied, "folder")
        ));
    }
    if stats.failed > 0 {
        notes.push(format!(
            "{} could not be read because of other errors.",
            plural(stats.failed, "folder")
        ));
    }
    if stats.vanished > 0 {
        notes.push(format!(
            "{} disappeared during the scan.",
            plural(stats.vanished, "folder")
        ));
    }
    if !notes.is_empty() {
        lines.push(String::new());
        lines.append(&mut notes);
    }
    lines.join("\n") + "\n"
}
