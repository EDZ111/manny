//! The architecture model file: written by Brainstorm, changed through `architecture::update`,
//! with the Excalidraw drawing rendered from it.
use manny_core::architecture::{self, Update, MODEL_FILE};
use manny_core::brainstorm::{self, Plan, Review, SYSTEM_FILE};
use manny_core::excalidraw::{Graph, Node};
use std::fs;
use std::path::PathBuf;

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-model-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("manny.toml"), "[project]\nname = \"bakery\"\n").unwrap();
    d
}

fn update(json: serde_json::Value) -> Update {
    serde_json::from_value(json).unwrap()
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
fn old_graphs_load_without_the_new_fields() {
    let g: Graph = serde_json::from_str(
        r#"{"nodes":[{"id":"api","label":"API","kind":"service","tech":"Rust"}],"edges":[]}"#,
    )
    .unwrap();
    assert!(g.nodes[0].code.is_empty() && g.nodes[0].description.is_empty());
}

#[test]
fn update_upserts_removes_and_redraws() {
    let root = project("update");
    assert!(architecture::load(&root).unwrap().is_none());
    architecture::update(
        &root,
        update(serde_json::json!({
            "upsert_nodes": [
                { "id": "web", "label": "Web", "kind": "client" },
                { "id": "api", "label": "API", "kind": "service", "code": ["crates/api"] },
                { "id": "db", "label": "DB", "kind": "database" },
            ],
            "upsert_edges": [{ "from": "web", "to": "api", "label": "REST" }, { "from": "api", "to": "db" }],
        })),
    )
    .unwrap();
    assert!(manny_core::excalidraw::is_file(
        &fs::read_to_string(root.join(SYSTEM_FILE)).unwrap()
    ));

    // A known id changes only the fields given; removing a part removes its connections.
    let g = architecture::update(
        &root,
        update(serde_json::json!({
            "upsert_nodes": [{ "id": "api", "tech": "Axum" }],
            "upsert_edges": [{ "from": "web", "to": "api", "label": "GraphQL" }],
            "remove_nodes": ["db"],
        })),
    )
    .unwrap();
    assert_eq!(architecture::load(&root).unwrap().unwrap(), g);
    let api = g.nodes.iter().find(|n| n.id == "api").unwrap();
    assert_eq!(
        (api.label.as_str(), api.tech.as_str(), api.code.as_slice()),
        ("API", "Axum", &["crates/api".to_string()][..])
    );
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edges[0].label, "GraphQL");
}

#[test]
fn invalid_updates_write_nothing() {
    let root = project("invalid");
    architecture::update(
        &root,
        update(serde_json::json!({ "upsert_nodes": [{ "id": "api" }] })),
    )
    .unwrap();
    let before = fs::read_to_string(root.join(MODEL_FILE)).unwrap();
    for bad in [
        serde_json::json!({ "upsert_nodes": [{ "id": "" }] }),
        serde_json::json!({ "upsert_nodes": [{ "label": "no id" }] }),
        serde_json::json!({ "upsert_nodes": [{ "id": "x".repeat(65) }] }),
        serde_json::json!({ "upsert_nodes": [{ "id": "w", "label": "x".repeat(500) }] }),
        serde_json::json!({ "upsert_nodes": [{ "id": "w", "code": ["../outside"] }] }),
        serde_json::json!({ "upsert_nodes": [{ "id": "w", "code": ["/etc/passwd"] }] }),
        serde_json::json!({ "upsert_nodes": [{ "id": "w", "code": "not a list" }] }),
        serde_json::json!({ "upsert_edges": [{ "from": "api", "to": "ghost" }] }),
    ] {
        assert!(
            architecture::update(&root, update(bad.clone())).is_err(),
            "{bad}"
        );
    }
    assert_eq!(fs::read_to_string(root.join(MODEL_FILE)).unwrap(), before);
    assert!(
        serde_json::from_value::<Update>(serde_json::json!({ "delete_everything": true })).is_err()
    );
}

#[test]
fn brainstorm_writes_the_model() {
    let root = project("brainstorm");
    // An import starts the model from the code as it is.
    let review = Review {
        summary: "A monolith.".into(),
        system: graph(&["app"]),
        ..Default::default()
    };
    let saved = brainstorm::save_review(&root, &review).unwrap();
    assert!(saved.contains(&MODEL_FILE.to_string()), "{saved:?}");
    architecture::update(
        &root,
        update(serde_json::json!({ "upsert_nodes": [{ "id": "app", "code": ["src"] }] })),
    )
    .unwrap();

    // An applied proposal replaces it; parts that stay keep their code paths.
    let plan = Plan {
        architecture_md: "# Bakery\n".into(),
        system: graph(&["app", "queue"]),
        ..Default::default()
    };
    let wrote = brainstorm::apply(&root, &plan).unwrap();
    assert!(wrote.contains(&MODEL_FILE.to_string()) && wrote.contains(&SYSTEM_FILE.to_string()));
    let g = architecture::load(&root).unwrap().unwrap();
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.nodes[0].code, ["src"]);

    // A second import leaves the model alone.
    let again = brainstorm::save_review(&root, &review).unwrap();
    assert!(!again.contains(&MODEL_FILE.to_string()), "{again:?}");
    assert_eq!(architecture::load(&root).unwrap().unwrap(), g);
}
