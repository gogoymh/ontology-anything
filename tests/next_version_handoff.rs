//! Runs `scripts/next_version.sh` through bash with Unix file modes, so it only builds on Unix.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("git command failed to spawn");
    assert!(
        out.status.success(),
        "git {:?} failed in {}:\nstdout: {}\nstderr: {}",
        args,
        dir.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn init_protected_repo() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();

    run_git(root, &["init", "-b", "preconquer-gogoymh"]);
    run_git(root, &["config", "user.name", "Test Agent"]);
    run_git(root, &["config", "user.email", "test@example.com"]);

    fs::create_dir_all(root.join("scripts")).unwrap();
    fs::create_dir_all(root.join("src/pipeline")).unwrap();

    let real_script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/next_version.sh");
    let dest_script = root.join("scripts/next_version.sh");
    fs::copy(&real_script, &dest_script).expect("copy next_version.sh");
    fs::set_permissions(&dest_script, fs::Permissions::from_mode(0o755)).unwrap();

    fs::write(
        root.join("src/pipeline/mod.rs"),
        "pub const DEFAULT_STRATEGY: &str = \"grounded_v13\";\n",
    )
    .unwrap();
    fs::write(root.join(".gitignore"), "/.worktrees\n").unwrap();

    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", "initial commit"]);
    let initial_head = run_git(root, &["rev-parse", "HEAD"]);

    // Simulate Preconquer's reference-transaction hook that forbids moving preconquer-gogoymh.
    let hook_path = root.join(".git/hooks/reference-transaction");
    let hook = r#"#!/usr/bin/env bash
if [[ "${1:-}" == "prepared" ]]; then
  while read -r _old _new ref; do
    if [[ "$ref" == "refs/heads/preconquer-gogoymh" ]]; then
      echo "Preconquer refused moving 'preconquer-gogoymh'" >&2
      exit 1
    fi
  done
fi
exit 0
"#;
    fs::write(&hook_path, hook).unwrap();
    fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o755)).unwrap();

    (dir, initial_head)
}

fn prepare_verified_candidate(root: &Path) -> (String, String) {
    let start_out = Command::new("bash")
        .current_dir(root)
        .args(["scripts/next_version.sh", "start"])
        .output()
        .expect("start failed to spawn");
    assert!(
        start_out.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&start_out.stderr)
    );

    let wt = root.join(".worktrees/next-version");
    let branch = run_git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]);

    fs::write(
        wt.join("src/pipeline/mod.rs"),
        "pub const DEFAULT_STRATEGY: &str = \"grounded_v14\";\n",
    )
    .unwrap();

    // Stub verify inside the candidate worktree so the parent's real `handoff`
    // exercises the verify invocation without needing cargo/cassettes in tempdir.
    let stub = r#"#!/usr/bin/env bash
set -euo pipefail
[[ "${1:-}" == "verify" ]] || exit 2
[[ "${2:-}" == "grounded_v13" ]] || exit 3
exit 0
"#;
    let wt_script = wt.join("scripts/next_version.sh");
    fs::write(&wt_script, stub).unwrap();
    fs::set_permissions(&wt_script, fs::Permissions::from_mode(0o755)).unwrap();

    run_git(&wt, &["add", "."]);
    run_git(&wt, &["commit", "-m", "Promote grounded_v14"]);
    let cand_head = run_git(&wt, &["rev-parse", "HEAD"]);

    (branch, cand_head)
}

#[test]
fn handoff_succeeds_without_moving_protected_branch() {
    let (dir, initial_head) = init_protected_repo();
    let root = dir.path();
    let (branch, cand_head) = prepare_verified_candidate(root);

    let out = Command::new("bash")
        .current_dir(root)
        .args(["scripts/next_version.sh", "handoff"])
        .output()
        .expect("handoff failed to spawn");

    assert!(
        out.status.success(),
        "handoff should succeed even when preconquer-gogoymh is hook-protected\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    assert_eq!(run_git(root, &["rev-parse", "HEAD"]), initial_head);
    assert!(!root.join(".worktrees/next-version").exists());
    assert!(!root.join(".worktrees/next-version.base").exists());

    let handoff_file = root.join(".worktrees/next-version.handoff");
    assert!(handoff_file.exists(), "handoff manifest must be written");
    let content = fs::read_to_string(&handoff_file).unwrap();
    assert!(content.contains(&format!("branch={branch}\n")), "{content}");
    assert!(
        content.contains(&format!("commit={cand_head}\n")),
        "{content}"
    );
    assert!(
        content.contains(&format!("base={initial_head}\n")),
        "{content}"
    );
    assert!(content.contains("before=grounded_v13\n"), "{content}");
    assert!(content.contains("after=grounded_v14\n"), "{content}");

    assert_eq!(
        run_git(root, &["rev-parse", &format!("refs/heads/{branch}")]),
        cand_head
    );
}

#[test]
fn finish_with_handoff_flag_matches_handoff() {
    let (dir, initial_head) = init_protected_repo();
    let root = dir.path();
    let (branch, cand_head) = prepare_verified_candidate(root);

    let out = Command::new("bash")
        .current_dir(root)
        .args(["scripts/next_version.sh", "finish", "--handoff"])
        .output()
        .expect("finish --handoff failed to spawn");

    assert!(
        out.status.success(),
        "finish --handoff failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(run_git(root, &["rev-parse", "HEAD"]), initial_head);
    assert_eq!(
        run_git(root, &["rev-parse", &format!("refs/heads/{branch}")]),
        cand_head
    );
    assert!(root.join(".worktrees/next-version.handoff").exists());
}

#[test]
fn handoff_rejects_unpromoted_attempt_and_cleans_up() {
    let (dir, initial_head) = init_protected_repo();
    let root = dir.path();

    let start_out = Command::new("bash")
        .current_dir(root)
        .args(["scripts/next_version.sh", "start"])
        .output()
        .expect("start failed to spawn");
    assert!(start_out.status.success());

    let wt = root.join(".worktrees/next-version");
    let branch = run_git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]);

    let out = Command::new("bash")
        .current_dir(root)
        .args(["scripts/next_version.sh", "handoff"])
        .output()
        .expect("handoff failed to spawn");

    assert!(!out.status.success(), "unpromoted attempt must be rejected");
    assert_eq!(run_git(root, &["rev-parse", "HEAD"]), initial_head);
    assert!(!wt.exists());
    assert!(!root.join(".worktrees/next-version.base").exists());
    assert!(!root.join(".worktrees/next-version.handoff").exists());

    let branch_check = Command::new("git")
        .current_dir(root)
        .args([
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ])
        .status()
        .expect("git show-ref");
    assert!(!branch_check.success(), "rejected branch must be deleted");
}
