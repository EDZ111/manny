use manny_core::brainstorm::{apply, preflight, Plan};
use manny_core::check::Level;
use manny_core::health::{deep_prompt, health, load_packs_from, Kind, Pack};
use manny_core::llm::parse_json;
use manny_core::sync::init;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

fn tempdir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "manny-p3-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    // Keep the user's real ~/.manny/packs out of these tests.
    std::env::set_var(
        "MANNY_HOME",
        std::env::temp_dir().join(format!("manny-p3-home-{}", std::process::id())),
    );
    d
}

fn git_project(template: &str) -> PathBuf {
    let d = tempdir();
    assert!(Command::new("git")
        .arg("-C")
        .arg(&d)
        .args(["init", "-q"])
        .status()
        .unwrap()
        .success());
    fs::write(d.join(".gitignore"), ".env\n").unwrap();
    init(&d, template).unwrap();
    d
}

fn failures(d: &Path) -> Vec<String> {
    health(d)
        .unwrap()
        .into_iter()
        .flat_map(|p| p.results)
        .filter(|r| r.level == Level::Error)
        .map(|r| r.id)
        .collect()
}

#[test]
fn builtin_packs_parse() {
    let packs = load_packs_from(None).unwrap();
    let names: Vec<_> = packs.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["anthropic", "codex", "gemini", "security"]);
    assert!(packs
        .iter()
        .all(|p| p.check.iter().all(|c| !matches!(c.kind, Kind::Unknown))));
}

#[test]
fn rust_cli_template_scores_100() {
    let d = git_project("rust-cli");
    let results = health(&d).unwrap();
    for p in &results {
        assert_eq!(p.score(), 100, "{p:?}");
    }
}

#[test]
fn health_flags_shouting_missing_verify_and_secrets() {
    let d = git_project("default");
    let cfg = fs::read_to_string(d.join("manny.toml"))
        .unwrap()
        .replace("\"Keep changes small", "\"YOU MUST keep changes small")
        .replace(
            "description = \"\"",
            &format!("description = \"key {}{}\"", "AKIA", "ABCDEFGHIJKLMNOP"),
        );
    fs::write(d.join("manny.toml"), cfg).unwrap();
    manny_core::sync::sync(&d, false).unwrap();
    let f = failures(&d);
    for id in [
        "anthropic.no-shouting",
        "codex.verify-commands",
        "security.no-secrets-in-instructions",
    ] {
        assert!(f.iter().any(|x| x == id), "{id} missing from {f:?}");
    }
}

#[test]
fn disabled_agents_skip_their_packs() {
    let d = git_project("rust-cli");
    let cfg = fs::read_to_string(d.join("manny.toml"))
        .unwrap()
        .replace("codex = true", "codex = false");
    fs::write(d.join("manny.toml"), cfg).unwrap();
    let packs: Vec<_> = health(&d).unwrap().into_iter().map(|p| p.pack).collect();
    assert_eq!(packs, ["anthropic", "gemini", "security"]);
}

#[test]
fn newer_downloaded_pack_wins_and_unknown_kinds_are_skipped() {
    let dir = tempdir();
    let newer = "name = \"codex\"\nagent = \"codex\"\nversion = \"2099-01-01\"\n\n[[check]]\nid = \"codex.future\"\nkind = \"some_future_kind\"\nmessage = \"m\"\nsource = \"s\"\n";
    fs::write(dir.join("codex.toml"), newer).unwrap();
    fs::write(
        dir.join("gemini.toml"),
        "name = \"gemini\"\nversion = \"2000-01-01\"\n",
    )
    .unwrap();
    let packs = load_packs_from(Some(&dir)).unwrap();
    let codex = packs.iter().find(|p| p.name == "codex").unwrap();
    assert_eq!(codex.version, "2099-01-01");
    assert!(matches!(codex.check[0].kind, Kind::Unknown));
    assert_ne!(
        packs.iter().find(|p| p.name == "gemini").unwrap().version,
        "2000-01-01",
        "older pack ignored"
    );
}

#[test]
fn llm_json_is_found_inside_prose_and_fences() {
    #[derive(serde::Deserialize)]
    struct R {
        findings: Vec<serde_json::Value>,
    }
    let r: R = parse_json("Sure! Here it is:\n```json\n{\"findings\": [{\"a\": 1}]}\n```").unwrap();
    assert_eq!(r.findings.len(), 1);
    assert!(parse_json::<R>("no json here").is_err());
    assert!(parse_json::<R>("{\"other\": 1}").is_err());
}

#[test]
fn deep_prompt_carries_file_and_guidance() {
    let packs: Vec<Pack> = load_packs_from(None).unwrap();
    let p = deep_prompt("# my rules", &packs);
    assert!(p.contains("# my rules"));
    assert!(p.contains("(anthropic) Use plain, calm language"));
}

#[test]
fn brainstorm_merges_without_losing_comments_or_duplicating() {
    let d = git_project("rust-cli");
    let plan = Plan {
        architecture_md: "# Arch\n".into(),
        advisory: vec!["Keep handlers thin; logic lives in core/.".into()],
        protected: vec![".env".into(), "src/generated/**".into()],
        create_only: vec!["migrations/**".into()],
        blocked: vec!["dropdb".into()],
        verify: vec!["cargo test".into()],
        ..Default::default()
    };
    preflight(&d, false).unwrap();
    apply(&d, &plan).unwrap();
    let toml = fs::read_to_string(d.join("manny.toml")).unwrap();
    assert!(
        toml.contains("# Edit this file, then run `manny sync`."),
        "comments kept"
    );
    assert_eq!(toml.matches("\"cargo test\"").count(), 1, "no duplicates");
    assert_eq!(toml.matches("\".env\"").count(), 1);
    for s in [
        "src/generated/**",
        "migrations/**",
        "dropdb",
        "ARCHITECTURE.md",
        "Read ARCHITECTURE.md",
    ] {
        assert!(toml.contains(s), "{s} missing");
    }
    assert_eq!(
        fs::read_to_string(d.join("ARCHITECTURE.md")).unwrap(),
        "# Arch\n"
    );
    assert!(
        preflight(&d, false).is_err(),
        "won't overwrite ARCHITECTURE.md"
    );
    manny_core::sync::sync(&d, false).unwrap();
}

#[test]
fn brainstorm_creates_manny_toml_and_rejects_bad_globs() {
    let d = tempdir();
    let bad = Plan {
        architecture_md: "x".into(),
        protected: vec!["src/[".into()],
        ..Default::default()
    };
    assert!(apply(&d, &bad).is_err());
    assert!(
        !d.join("manny.toml").exists(),
        "nothing written on a bad plan"
    );
    let good = Plan {
        architecture_md: "x".into(),
        ..Default::default()
    };
    apply(&d, &good).unwrap();
    assert!(d.join("manny.toml").exists());
}
