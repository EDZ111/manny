//! Where the architecture model and the code part ways, and how `manny health` reports it.
use manny_core::architecture::{self, MODEL_FILE};
use manny_core::check::Level;
use std::fs;
use std::path::{Path, PathBuf};

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-drift-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    for dir in [
        "crates/api/src",
        "crates/worker",
        "crates/.cache",
        "src/billing",
        "docs/architecture",
    ] {
        fs::create_dir_all(d.join(dir)).unwrap();
    }
    fs::write(d.join("src/main.rs"), "").unwrap();
    fs::write(d.join("manny.toml"), "[project]\nname = \"shop\"\n").unwrap();
    d
}

fn model(root: &Path, json: &str) {
    fs::write(root.join(MODEL_FILE), json).unwrap();
}

#[test]
fn reports_missing_paths_unclaimed_units_and_unknown_parts() {
    let root = project("findings");
    assert!(
        architecture::check(&root).is_none(),
        "no model, no findings"
    );
    model(
        &root,
        r#"{"nodes":[
            {"id":"api","code":["crates/api/src/","crates/gone","../elsewhere"]},
            {"id":"billing","code":["./src"]}],
          "edges":[{"from":"api","to":"billing"},{"from":"api","to":"ghost"}]}"#,
    );
    let drift = architecture::check(&root).unwrap();
    let has = |s: &str| drift.iter().any(|d| d.contains(s));
    assert!(has("`crates/gone` does not exist"), "{drift:?}");
    assert!(
        has("`../elsewhere` is not a path inside the project"),
        "{drift:?}"
    );
    assert!(has("no part has the id `ghost`"), "{drift:?}");
    assert!(has("`crates/worker` is claimed by no part"), "{drift:?}");
    // crates/api is claimed by a path inside it, src/billing by its parent; hidden folders don't count.
    assert_eq!(drift.len(), 4, "{drift:?}");
}

#[test]
fn health_lists_drift() {
    let root = project("health");
    let architecture = |root: &Path| {
        manny_core::health::health(root)
            .unwrap()
            .into_iter()
            .find(|p| p.pack == manny_core::health::ARCHITECTURE)
    };
    assert!(architecture(&root).is_none(), "no model, no section");

    model(&root, r#"{"nodes":[{"id":"all","code":["crates","src"]}]}"#);
    let ok = architecture(&root).unwrap();
    assert_eq!(ok.score(), 100);
    assert_eq!(ok.results[0].level, Level::Ok);

    model(
        &root,
        r#"{"nodes":[{"id":"api","code":["crates/api"]},{"id":"app","code":["src"]}]}"#,
    );
    let bad = architecture(&root).unwrap();
    assert_eq!(bad.results.len(), 1);
    assert_eq!(bad.results[0].level, Level::Error);
    assert!(bad.results[0].message.contains("crates/worker"));

    // A model that doesn't parse is a finding, not a crash.
    model(&root, "{ not json");
    assert!(architecture(&root).unwrap().results[0]
        .message
        .contains(MODEL_FILE));
}
