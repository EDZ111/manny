use manny_core::brainstorm::{digest, has_code, save_review, Issue, Review, CURRENT_FILE};
use std::fs;

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("manny-arch-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn digest_reads_key_files_and_never_secrets() {
    let d = tmp("digest");
    assert!(!has_code(&d));
    fs::write(d.join("manny.toml"), "").unwrap();
    fs::create_dir_all(d.join("docs")).unwrap();
    fs::write(d.join("docs/PROJECT.md"), "brief").unwrap();
    assert!(!has_code(&d), "manny's own files are not code");

    fs::write(
        d.join("composer.json"),
        r#"{"require":{"laravel/framework":"^12"}}"#,
    )
    .unwrap();
    fs::create_dir_all(d.join("routes")).unwrap();
    fs::write(
        d.join("routes/web.php"),
        "Route::get('/login');\n$k = 'sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789';\n",
    )
    .unwrap();
    fs::write(d.join(".env"), "DB_PASSWORD=hunter2\n").unwrap();
    fs::write(d.join(".env.example"), "DB_PASSWORD=\nAPP_KEY=\n").unwrap();
    fs::write(d.join("server.pem"), "-----BEGIN PRIVATE KEY-----").unwrap();
    fs::create_dir_all(d.join("node_modules/x")).unwrap();
    fs::write(d.join("node_modules/x/index.js"), "noise").unwrap();
    assert!(has_code(&d));

    let s = digest(&d);
    assert!(s.contains("laravel/framework"));
    assert!(s.contains("Route::get('/login')"));
    assert!(s.contains("DB_PASSWORD, APP_KEY"), "env names only: {s}");
    assert!(!s.contains("hunter2"));
    assert!(!s.contains("sk-ant-api03"));
    assert!(!s.contains("BEGIN PRIVATE KEY"));
    assert!(!s.contains("node_modules"));
}

#[test]
fn saved_review_lists_issues() {
    let d = tmp("save");
    let r = Review {
        summary: "## Overview\n\nA monolith.".into(),
        issues: vec![Issue {
            severity: "high".into(),
            title: "No rate limit".into(),
            detail: "Add throttle.".into(),
            files: vec!["routes/web.php".into()],
        }],
        database: "erDiagram\n  USER ||--o{ ORDER : places".into(),
        ..Default::default()
    };
    let wrote = save_review(&d, &r).unwrap();
    assert_eq!(wrote, [CURRENT_FILE, "docs/diagrams/current-database.mmd"]);
    let md = fs::read_to_string(d.join(CURRENT_FILE)).unwrap();
    assert!(md.contains("- **[high] No rate limit**: Add throttle. (routes/web.php)"));
    assert!(save_review(&d, &Review::default()).is_err());
}
