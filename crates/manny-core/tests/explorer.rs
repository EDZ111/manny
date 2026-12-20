//! One test per binary: it sets MANNY_HOME for the whole process.
use manny_core::dashboard::{add_project, projects, remove_project};
use manny_core::{events, sync};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("manny-explorer-{}", std::process::id()))
        .join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

#[test]
fn explorer_lists_added_logged_and_current_projects() {
    std::env::set_var("MANNY_HOME", dir("home"));
    let (beta, alpha, gone, plain) = (dir("beta"), dir("Alpha"), dir("gone"), dir("plain"));
    for d in [&beta, &alpha, &gone] {
        sync::init(d, "default").unwrap();
    }
    fs::create_dir_all(beta.join("src")).unwrap();

    // Adding a subfolder adds its project root; a folder without manny.toml is refused.
    assert_eq!(add_project(&beta.join("src")).unwrap(), beta);
    add_project(&beta).unwrap();
    assert!(add_project(&plain)
        .unwrap_err()
        .to_string()
        .contains("manny init"));

    // Projects from the event log count too, unless their manny.toml is gone.
    events::log(json!({ "kind": "hook", "project": alpha }));
    events::log(json!({ "kind": "hook", "project": gone }));
    fs::remove_file(gone.join("manny.toml")).unwrap();

    assert_eq!(
        projects(&beta),
        [alpha.clone(), beta.clone()],
        "deduped, sorted by name, case-insensitive"
    );

    // Removing hides a project even though it is in the event log; the current one always shows.
    remove_project(&alpha).unwrap();
    remove_project(&beta).unwrap();
    assert_eq!(projects(&gone), Vec::<PathBuf>::new());
    assert_eq!(projects(&beta), std::slice::from_ref(&beta));
    // Adding it again brings it back.
    add_project(&alpha).unwrap();
    assert_eq!(projects(&gone), [alpha]);
}
