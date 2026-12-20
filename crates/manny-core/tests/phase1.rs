use manny_core::check::{check, Level};
use manny_core::sync::{init, sync};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

fn tempdir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "manny-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn errors(root: &std::path::Path) -> Vec<String> {
    check(root, false)
        .unwrap()
        .into_iter()
        .filter(|f| f.level == Level::Error)
        .map(|f| f.message)
        .collect()
}

#[test]
fn init_generates_clean_project() {
    let d = tempdir();
    let written = init(&d, "rust-cli").unwrap();
    for f in [
        "manny.toml",
        "AGENTS.md",
        "CLAUDE.md",
        ".claude/settings.json",
        ".gemini/settings.json",
    ] {
        assert!(written.iter().any(|w| w == f), "{f} not written");
    }
    assert!(fs::read_to_string(d.join("AGENTS.md"))
        .unwrap()
        .contains("`cargo test`"));
    assert!(fs::read_to_string(d.join(".claude/settings.json"))
        .unwrap()
        .contains("Edit(/manny.toml)"));
    assert!(errors(&d).is_empty(), "{:?}", errors(&d));
    let warns: Vec<_> = check(&d, false)
        .unwrap()
        .into_iter()
        .filter(|f| f.level == Level::Warn)
        .collect();
    assert!(warns.is_empty(), "{warns:?}");
}

#[test]
fn hand_edit_is_drift_and_sync_refuses() {
    let d = tempdir();
    init(&d, "default").unwrap();
    fs::write(d.join("AGENTS.md"), "hand edit\n").unwrap();
    assert!(errors(&d)
        .iter()
        .any(|e| e.contains("AGENTS.md was edited by hand")));
    assert!(sync(&d, false).is_err());
    assert_eq!(
        fs::read_to_string(d.join("AGENTS.md")).unwrap(),
        "hand edit\n"
    );
    sync(&d, true).unwrap();
    assert!(errors(&d).is_empty());
}

#[test]
fn sync_refuses_unmanaged_file() {
    let d = tempdir();
    fs::write(d.join("CLAUDE.md"), "mine\n").unwrap();
    assert!(init(&d, "default").is_err());
    assert_eq!(fs::read_to_string(d.join("CLAUDE.md")).unwrap(), "mine\n");
}

#[test]
fn config_change_needs_sync_and_disabled_agent_files_are_removed() {
    let d = tempdir();
    init(&d, "default").unwrap();
    let cfg = fs::read_to_string(d.join("manny.toml"))
        .unwrap()
        .replace("gemini = true", "gemini = false");
    fs::write(d.join("manny.toml"), cfg).unwrap();
    assert!(errors(&d).iter().any(|e| e.contains("manny.toml changed")));
    sync(&d, false).unwrap();
    assert!(!d.join(".gemini/settings.json").exists());
    assert!(errors(&d).is_empty());
}

#[test]
fn simulation_flags_shadowing_and_codex_limit() {
    let d = tempdir();
    init(&d, "default").unwrap();
    fs::write(d.join("CLAUDE.local.md"), "local notes\n").unwrap();
    fs::write(d.join("CLAUDE.md"), "no import\n").unwrap();
    let big = "x".repeat(40 * 1024);
    fs::write(d.join("AGENTS.md"), big).unwrap();
    let warns: Vec<_> = check(&d, false)
        .unwrap()
        .into_iter()
        .filter(|f| f.level == Level::Warn)
        .map(|f| f.message)
        .collect();
    assert!(
        warns.iter().any(|w| w.contains("shadows AGENTS.md")),
        "{warns:?}"
    );
    assert!(
        warns.iter().any(|w| w.contains("Codex stops reading")),
        "{warns:?}"
    );
}

#[test]
fn setup_gate() {
    let d = tempdir();
    init(&d, "default").unwrap();
    let setup_errors = |d: &std::path::Path| -> Vec<String> {
        check(d, true)
            .unwrap()
            .into_iter()
            .filter(|f| f.level == Level::Error && !f.message.contains("PATH"))
            .map(|f| f.message)
            .collect()
    };
    let e = setup_errors(&d);
    assert!(e.iter().any(|m| m.contains("no verify commands")), "{e:?}");
    assert!(e.iter().any(|m| m.contains(".gitignore")), "{e:?}");

    let cfg = fs::read_to_string(d.join("manny.toml"))
        .unwrap()
        .replace("verify = []", "verify = [\"true\"]");
    fs::write(d.join("manny.toml"), cfg).unwrap();
    sync(&d, false).unwrap();
    assert!(std::process::Command::new("git")
        .arg("-C")
        .arg(&d)
        .args(["init", "-q"])
        .status()
        .unwrap()
        .success());
    fs::write(d.join(".gitignore"), ".env\n").unwrap();
    assert!(setup_errors(&d).is_empty(), "{:?}", setup_errors(&d));
}
