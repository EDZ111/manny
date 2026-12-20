use manny_core::check::Level;
use manny_core::config;
use manny_core::policy::{actions, evaluate, patch_paths, relative, Action, Policy};
use manny_core::sync::init;
use manny_core::verify::{find_secret, new_violations, verify};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

fn tempdir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "manny-p2-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// A synced project whose policy protects manny files and makes migrations/ create-only.
fn project() -> PathBuf {
    let d = tempdir();
    init(&d, "default").unwrap();
    let cfg = fs::read_to_string(d.join("manny.toml"))
        .unwrap()
        .replace("create_only = []", "create_only = [\"migrations/**\"]");
    fs::write(d.join("manny.toml"), cfg).unwrap();
    manny_core::sync::sync(&d, false).unwrap();
    d
}

fn policy(d: &Path) -> Policy {
    Policy::new(&config::load(d).unwrap().0).unwrap()
}

#[test]
fn edits_to_protected_and_create_only_paths_are_blocked() {
    let d = project();
    let p = policy(&d);
    assert!(p.check_edit("manny.toml", true).is_some());
    assert!(p.check_edit(".claude/settings.json", true).is_some());
    assert!(p.check_edit("src/main.rs", true).is_none());
    assert!(
        p.check_edit("migrations/002.sql", false).is_none(),
        "new migration is fine"
    );
    assert!(
        p.check_edit("migrations/001.sql", true).is_some(),
        "changing one is not"
    );
}

#[test]
fn blocked_commands_match_words_in_order_per_segment() {
    let d = project();
    let p = policy(&d);
    assert!(p.check_shell("git push --force").is_some());
    assert!(p
        .check_shell("cargo test && git push origin main --force")
        .is_some());
    assert!(p.check_shell("git push origin main").is_none());
    assert!(p.check_shell("rm -rf /tmp/build").is_none());
    assert!(
        p.check_shell("git push && echo --force").is_none(),
        "words split across segments"
    );
}

#[test]
fn paths_resolve_relative_to_root_without_dot_dot_escapes() {
    let d = project();
    assert_eq!(
        relative(&d, &d, "src/../manny.toml").as_deref(),
        Some("manny.toml")
    );
    assert_eq!(
        relative(&d, &d.join("src"), "../manny.toml").as_deref(),
        Some("manny.toml")
    );
    assert_eq!(
        relative(&d, &d, "new/dir/x.rs").as_deref(),
        Some("new/dir/x.rs")
    );
    assert_eq!(relative(&d, &d, "/etc/passwd"), None);
}

#[test]
fn payloads_from_each_agent_map_to_actions() {
    let claude = json!({"tool_name": "Edit", "tool_input": {"file_path": "/x/a.rs"}});
    assert_eq!(actions(&claude), vec![Action::Edit("/x/a.rs".into())]);
    let gemini = json!({"tool_name": "run_shell_command", "tool_input": {"command": "ls"}});
    assert_eq!(actions(&gemini), vec![Action::Shell("ls".into())]);
    let codex_argv =
        json!({"tool_name": "shell", "tool_input": {"command": ["bash", "-lc", "ls"]}});
    assert_eq!(
        actions(&codex_argv),
        vec![Action::Shell("bash -lc ls".into())]
    );
    assert!(
        actions(&json!({"tool_name": "Read", "tool_input": {"file_path": "manny.toml"}}))
            .is_empty()
    );
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-x\n+y\n*** Add File: b.rs\n+z\n*** End Patch\n";
    assert_eq!(patch_paths(patch), vec!["src/a.rs", "b.rs"]);
}

#[test]
fn evaluate_blocks_claude_edit_and_ignores_non_manny_dirs() {
    let d = project();
    let payload =
        json!({"cwd": d, "tool_name": "Write", "tool_input": {"file_path": d.join("AGENTS.md")}});
    let (root, v) = evaluate(&payload, &d).unwrap();
    assert!(root.is_some());
    assert_eq!(v.len(), 1);
    assert!(v[0].blocked.as_deref().unwrap().contains("protected"));

    let codex = json!({"cwd": d, "tool_name": "apply_patch", "tool_input": {"command": "*** Begin Patch\n*** Update File: manny.lock\n*** End Patch"}});
    assert!(evaluate(&codex, &d).unwrap().1[0].blocked.is_some());

    let elsewhere = tempdir();
    let payload =
        json!({"cwd": elsewhere, "tool_name": "Write", "tool_input": {"file_path": "AGENTS.md"}});
    assert!(evaluate(&payload, &elsewhere).unwrap().1.is_empty());
}

#[test]
fn secret_scanner_finds_keys_but_not_lookalikes() {
    // Built at runtime so this file doesn't trip the scanner itself.
    let aws = format!("key = \"{}{}\"", "AKIA", "ABCDEFGHIJKLMNOP");
    assert_eq!(find_secret(&aws), Some("AWS access key"));
    assert_eq!(
        find_secret(&format!("{} RSA PRIVATE KEY-----", "-----BEGIN")),
        Some("private key")
    );
    assert_eq!(
        find_secret("let task-abcdefghijklmnopqrstuvwxyz0123456789 = 1"),
        None
    );
    assert_eq!(find_secret("AKIA is the AWS prefix"), None);
}

#[test]
fn verify_flags_protected_changes_and_secrets() {
    let d = project();
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&d)
            .args(args)
            .status()
            .unwrap()
            .success())
    };
    git(&["init", "-q"]);
    git(&["-c", "user.email=t@t", "-c", "user.name=t", "add", "-A"]);
    git(&[
        "-c",
        "user.email=t@t",
        "-c",
        "user.name=t",
        "commit",
        "-qm",
        "init",
    ]);
    let errors = |d: &Path| -> Vec<String> {
        verify(d, false)
            .unwrap()
            .into_iter()
            .filter(|f| f.level == Level::Error)
            .map(|f| f.message)
            .collect()
    };
    assert!(errors(&d).is_empty(), "{:?}", errors(&d));

    fs::write(d.join("CLAUDE.md"), "tampered\n").unwrap();
    fs::write(
        d.join("config.py"),
        format!("TOKEN = '{}{}'\n", "ghp_", "a".repeat(36)),
    )
    .unwrap();
    let e = errors(&d);
    assert!(
        e.iter().any(|m| m.starts_with("CLAUDE.md changed")),
        "{e:?}"
    );
    assert!(
        e.iter()
            .any(|m| m == "possible GitHub token in config.py:1"),
        "{e:?}"
    );
}

#[test]
fn watch_reports_each_violation_once_until_it_is_committed() {
    let d = project();
    let git = |args: &[&str]| {
        let mut all = vec!["-c", "user.email=t@t", "-c", "user.name=t"];
        all.extend_from_slice(args);
        assert!(Command::new("git")
            .arg("-C")
            .arg(&d)
            .args(&all)
            .status()
            .unwrap()
            .success())
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "init"]);
    let mut seen = std::collections::HashSet::new();
    assert!(new_violations(&d, &mut seen).unwrap().is_empty());

    fs::write(d.join("AGENTS.md"), "tampered").unwrap();
    fs::write(d.join("notes.txt"), "fine").unwrap();
    let found = new_violations(&d, &mut seen).unwrap();
    assert_eq!(
        found.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
        ["AGENTS.md"]
    );
    assert!(
        new_violations(&d, &mut seen).unwrap().is_empty(),
        "not repeated"
    );

    git(&["add", "-A"]);
    git(&["commit", "-qm", "accept"]);
    assert!(new_violations(&d, &mut seen).unwrap().is_empty());
    fs::write(d.join("AGENTS.md"), "again").unwrap();
    assert_eq!(
        new_violations(&d, &mut seen).unwrap().len(),
        1,
        "reported again after commit"
    );
}
