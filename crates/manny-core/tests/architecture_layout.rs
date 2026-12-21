//! The editor's positions file (docs/architecture/layout.json): cleaned on the way in and out,
//! written with the model by the editor's save, and left alone by agents' model updates.
use manny_core::architecture::{self, Pos, Update, CURRENT_MODEL_FILE, LAYOUT_FILE, MODEL_FILE};
use manny_core::brainstorm::{self, Review};
use manny_core::excalidraw::{Graph, Node};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-layout-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn graph(ids: &[&str]) -> Graph {
    Graph {
        nodes: ids
            .iter()
            .map(|id| Node {
                id: id.to_string(),
                label: id.to_string(),
                ..Default::default()
            })
            .collect(),
        edges: vec![],
    }
}

#[test]
fn layout_keeps_only_usable_positions_of_known_parts() {
    let g = graph(&["web", "api", "db", "queue", "mail"]);
    let layout = architecture::clean_layout(
        &g,
        &json!({
            "web": { "x": 10.5, "y": -20, "extra": "ignored" },
            "api": { "x": 1e9, "y": 0 },
            "db": { "x": "12", "y": 0 },
            "queue": { "x": 5 },
            "mail": [1, 2],
            "gone": { "x": 1, "y": 2 },
        }),
    );
    assert_eq!(layout.len(), 1, "{layout:?}");
    assert_eq!(layout["web"], Pos { x: 10.5, y: -20.0 });
    // Not an object at all: no positions, not an error.
    assert!(architecture::clean_layout(&g, &json!([1, 2, 3])).is_empty());
    assert!(architecture::clean_layout(&g, &json!("x")).is_empty());
}

#[test]
fn editor_save_writes_model_and_layout_and_updates_keep_the_layout() {
    let root = project("save");
    let g = graph(&["web", "api"]);
    let wrote = architecture::save_edited(
        &root,
        &g,
        &json!({ "web": { "x": 0, "y": 0 }, "api": { "x": 300, "y": 40 }, "gone": { "x": 1, "y": 1 } }),
    )
    .unwrap();
    assert!(wrote.contains(&MODEL_FILE.to_string()) && wrote.contains(&LAYOUT_FILE.to_string()));
    let on_disk = fs::read_to_string(root.join(LAYOUT_FILE)).unwrap();
    assert!(!on_disk.contains("gone"), "{on_disk}");
    assert_eq!(architecture::load_layout(&root, &g).len(), 2);

    // An agent's update through MCP changes the model and leaves the positions file as it is.
    let update: Update = serde_json::from_value(json!({
        "upsert_nodes": [{ "id": "db", "label": "DB" }],
        "remove_nodes": ["web"],
    }))
    .unwrap();
    let g = architecture::update(&root, update).unwrap();
    assert_eq!(fs::read_to_string(root.join(LAYOUT_FILE)).unwrap(), on_disk);
    // The removed part's position is ignored and the new part has none yet.
    let layout = architecture::load_layout(&root, &g);
    assert_eq!(layout.keys().collect::<Vec<_>>(), ["api"]);
}

#[test]
fn editor_save_writes_nothing_when_the_model_is_invalid() {
    let root = project("invalid");
    let mut g = graph(&["web", "web"]);
    let err = architecture::save_edited(&root, &g, &json!({})).unwrap_err();
    assert!(err.to_string().contains("share the id"), "{err}");
    g.nodes.truncate(1);
    g.nodes[0].code = vec!["../outside".into()];
    assert!(architecture::save_edited(&root, &g, &json!({})).is_err());
    assert!(!root.join(MODEL_FILE).exists() && !root.join(LAYOUT_FILE).exists());
}

#[test]
fn unreadable_layout_file_means_no_positions() {
    let root = project("broken");
    let g = graph(&["web"]);
    assert!(architecture::load_layout(&root, &g).is_empty());
    fs::create_dir_all(root.join("docs/architecture")).unwrap();
    fs::write(root.join(LAYOUT_FILE), "{ not json").unwrap();
    assert!(architecture::load_layout(&root, &g).is_empty());
}

#[test]
fn import_writes_the_current_system_as_a_model() {
    let root = project("current");
    assert!(architecture::load_current(&root).unwrap().is_none());
    let review = Review {
        summary: "A monolith.".into(),
        system: graph(&["app", "db"]),
        ..Default::default()
    };
    let wrote = brainstorm::save_review(&root, &review).unwrap();
    assert!(wrote.contains(&CURRENT_MODEL_FILE.to_string()), "{wrote:?}");
    assert_eq!(
        architecture::load_current(&root).unwrap(),
        Some(review.system)
    );
}
