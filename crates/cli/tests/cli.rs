use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use tempfile::tempdir;

fn command(path: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_winanalyzer"));
    command.arg(path).args(args);
    command
}

fn run(path: &Path, args: &[&str]) -> (Output, String) {
    let output = command(path, args).output().unwrap();
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    (output, stdout)
}

#[test]
fn lists_largest_first() {
    let tmp = tempdir().unwrap();
    for (name, size) in [("small", 1024), ("big", 1024 * 1024)] {
        fs::create_dir(tmp.path().join(name)).unwrap();
        fs::write(tmp.path().join(name).join("f"), vec![1; size]).unwrap();
    }
    let (output, stdout) = run(tmp.path(), &["--logical"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("1.0 MiB in 2 files, 2 folders"), "{stdout}");
    assert!(stdout.find(r"big\").unwrap() < stdout.find(r"small\").unwrap());
    assert!(!stdout.contains(r"\\?\"), "{stdout}");
    assert!(!stdout.contains("Not accounted for"), "{stdout}");
}

#[test]
fn top_groups_the_rest() {
    let tmp = tempdir().unwrap();
    for i in 0..5 {
        fs::write(tmp.path().join(format!("f{i}")), "x").unwrap();
    }
    let (_, stdout) = run(tmp.path(), &["--top", "2"]);
    assert!(stdout.contains("(3 more)"), "{stdout}");
}

#[test]
fn missing_path() {
    let tmp = tempdir().unwrap();
    let (output, stdout) = run(&tmp.path().join("nowhere"), &[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout, "");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(stderr.contains("nowhere"), "{stderr}");
}

#[test]
fn bad_usage() {
    let (output, stdout) = run(Path::new("--nope"), &[]);
    assert_eq!((output.status.code(), stdout.as_str()), (Some(2), ""));
}

#[test]
fn closed_pipe() {
    let tmp = tempdir().unwrap();
    fs::write(tmp.path().join("f"), "x").unwrap();
    let mut child = command(tmp.path(), &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(output.status.code(), Some(0));
}

/// Runs with a stack size per thread that exhausts the 128 TiB address space.
fn run_with_stack(stack: &str) -> (Option<i32>, String) {
    let tmp = tempdir().unwrap();
    let mut child = command(tmp.path(), &["--threads", "8"])
        .env("RUST_MIN_STACK", stack)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("still running after 10 s");
        }
        sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.code(), stderr)
}

#[test]
fn continues_when_only_some_threads_start() {
    let (code, stderr) = run_with_stack("40000000000000");
    assert_eq!(code, Some(0), "{stderr}");
}

#[test]
fn reports_when_no_thread_starts() {
    let (code, stderr) = run_with_stack("200000000000000");
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("cannot start reader threads"), "{stderr}");
}

#[test]
fn absurd_thread_count_is_capped() {
    let tmp = tempdir().unwrap();
    let (output, _) = run(tmp.path(), &["--threads", "4611686018427387903"]);
    assert_eq!(output.status.code(), Some(0));
}
