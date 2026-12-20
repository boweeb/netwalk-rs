//! Runs the real executable, because the exit codes and streams are the contract.

// The helpers below are not `#[test]` functions, so the lint exemption for
// tests does not reach them. A panic in a helper is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn netwalk(args: &[&std::ffi::OsStr], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_netwalk"))
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("the executable should start")
}

fn run(script: &Path, cwd: &Path) -> (i32, String, String) {
    let output = netwalk(&["run".as_ref(), script.as_os_str()], cwd);
    (
        output
            .status
            .code()
            .expect("the process should exit normally"),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// A directory that is not near any fixture, to prove that nothing depends on it.
fn elsewhere() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

#[test]
fn the_prd_replay_passes_from_any_directory() {
    // The snapshot is named relative to the script, not to the working directory.
    let (code, stdout, stderr) = run(&fixture("prd.replay"), &elsewhere());
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.starts_with("ok: "), "{stdout}");
    assert!(
        stdout.contains("6 steps, won, 2 moves, 0:03.000"),
        "{stdout}"
    );
    assert_eq!(stderr, "");
}

#[test]
fn a_snapshot_in_another_directory_is_found_relative_to_the_script() {
    let (code, stdout, stderr) = run(&fixture("nested/up.replay"), &elsewhere());
    assert_eq!((code, stderr.as_str()), (0, ""), "{stdout}");
}

#[test]
fn a_relative_script_path_works_too() {
    let dir = fixture("");
    let (code, _, stderr) = run(Path::new("nested/up.replay"), &dir);
    assert_eq!((code, stderr.as_str()), (0, ""));
}

#[test]
fn a_failed_expectation_exits_1_with_its_line_and_a_snapshot_on_stdout() {
    let (code, stdout, stderr) = run(&fixture("failing-expectation.replay"), &elsewhere());
    assert_eq!(code, 1);
    assert_eq!(stderr, "", "results belong on standard output");
    assert!(stdout.starts_with("FAIL: "), "{stdout}");
    assert!(
        stdout.contains("line 5: expected the game to be won, but it is not"),
        "{stdout}"
    );
    assert!(stdout.contains("snapshot 1\n"), "{stdout}");
    assert!(stdout.contains("moves 1"), "{stdout}");
}

#[test]
fn an_unexpected_refusal_exits_1() {
    let (code, stdout, _) = run(&fixture("unexpected-refusal.replay"), &elsewhere());
    assert_eq!(code, 1);
    assert!(
        stdout.contains("line 3: the action was turned down"),
        "{stdout}"
    );
    assert!(stdout.contains("snapshot 1\n"), "{stdout}");
}

#[test]
fn invalid_input_exits_2_with_the_reason_on_stderr() {
    // Each case names the file that is at fault, which is not always the script.
    for (name, expected, file) in [
        (
            "bad-line.replay",
            "line 3: expected `rotate COLUMN,ROW left|right`",
            "bad-line.replay",
        ),
        ("missing-snapshot.replay", "cannot read", "no-such-file.txt"),
        (
            "does-not-exist.replay",
            "cannot read",
            "does-not-exist.replay",
        ),
    ] {
        let (code, stdout, stderr) = run(&fixture(name), &elsewhere());
        assert_eq!(code, 2, "{name}: {stderr}");
        assert_eq!(stdout, "", "{name}");
        assert!(stderr.starts_with("error: "), "{name}: {stderr}");
        assert!(stderr.contains(expected), "{name}: {stderr}");
        assert!(stderr.contains(file), "{name}: {stderr}");
    }
}

#[test]
fn a_script_with_a_bad_snapshot_names_the_snapshot_file() {
    let dir = elsewhere().join("bad-snapshot");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("broken.txt"), "snapshot 1\nwrap maybe\n").unwrap();
    std::fs::write(
        dir.join("s.replay"),
        "replay 1\nstart snapshot broken.txt\n",
    )
    .unwrap();
    let (code, _, stderr) = run(&dir.join("s.replay"), &elsewhere());
    assert_eq!(code, 2);
    assert!(stderr.contains("broken.txt: line 2:"), "{stderr}");
}

#[test]
fn an_embedded_snapshot_needs_no_other_file() {
    let dir = elsewhere().join("embedded");
    std::fs::create_dir_all(&dir).unwrap();
    let snapshot = std::fs::read_to_string(fixture("example.txt")).unwrap();
    let script = format!(
        "replay 1\nstart snapshot\n{snapshot}end snapshot\n1:00 rotate 0,0 left\n1:01 rotate 1,0 left\nexpect won\n"
    );
    std::fs::write(dir.join("embedded.replay"), script).unwrap();
    let (code, stdout, stderr) = run(&dir.join("embedded.replay"), &elsewhere());
    assert_eq!(code, 0, "{stdout}{stderr}");
}

#[test]
fn control_characters_in_a_script_path_are_not_echoed_raw() {
    let (code, _, stderr) = run(Path::new("no\u{1b}[2J\nsuch.replay"), &elsewhere());
    assert_eq!(code, 2);
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
}

#[test]
fn a_missing_script_argument_exits_2() {
    let output = netwalk(&["run".as_ref()], &elsewhere());
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, Vec::<u8>::new());
}

fn generate(args: &[&str]) -> (i32, String, String) {
    let args: Vec<&std::ffi::OsStr> = std::iter::once("generate")
        .chain(args.iter().copied())
        .map(std::ffi::OsStr::new)
        .collect();
    let output = netwalk(&args, &elsewhere());
    (
        output
            .status
            .code()
            .expect("the process should exit normally"),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn generate_prints_a_reproducible_snapshot_for_every_built_in_level() {
    for level in ["newbie", "normal", "nerd"] {
        let (code, stdout, stderr) = generate(&[level, "--seed", "42"]);
        assert_eq!((code, stderr.as_str()), (0, ""), "{level}");
        assert!(stdout.starts_with("snapshot 1\n"), "{stdout}");
        assert!(stdout.contains("\npar "), "{stdout}");
        assert!(stdout.contains("\npuzzle "), "{stdout}");

        let again = generate(&[level, "--seed", "42"]);
        assert_eq!(again.1, stdout, "{level} is not reproducible");
    }
}

#[test]
fn generate_from_a_code_matches_the_level_and_seed_it_came_from() {
    let (_, from_level, _) = generate(&["nerd", "--seed", "9"]);
    let code = from_level
        .lines()
        .find_map(|line| line.strip_prefix("puzzle "))
        .unwrap();

    let (status, from_code, stderr) = generate(&["--code", code]);

    assert_eq!((status, stderr.as_str()), (0, ""));
    assert_eq!(from_code, from_level);
}

#[test]
fn generate_without_a_seed_gives_a_different_puzzle_each_time() {
    let (_, a, _) = generate(&["normal"]);
    let (_, b, _) = generate(&["normal"]);

    assert_ne!(a, b);
}

#[test]
fn generate_rejects_bad_input_with_exit_code_2() {
    for args in [
        &["hard"][..],
        &["--code", "not-a-code"],
        &["newbie", "--code", "x"],
        &[],
        &["--seed", "1"],
    ] {
        let (code, stdout, stderr) = generate(args);
        assert_eq!(code, 2, "{args:?}: {stderr}");
        assert_eq!(stdout, "", "{args:?}");
        assert!(!stderr.is_empty(), "{args:?}");
    }
}

#[test]
fn a_script_can_start_from_the_code_that_generate_printed() {
    let (_, printed, _) = generate(&["newbie", "--seed", "5"]);
    let code = printed
        .lines()
        .find_map(|line| line.strip_prefix("puzzle "))
        .unwrap();
    let dir = elsewhere().join("from-code");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("c.replay"),
        format!("replay 1\nstart puzzle {code}\nexpect not won\nexpect moves 0\n"),
    )
    .unwrap();

    let (status, stdout, stderr) = run(&dir.join("c.replay"), &elsewhere());

    assert_eq!((status, stderr.as_str()), (0, ""), "{stdout}");
}
