//! The app's brainstorm proposal: an Excalidraw system diagram and a Mermaid database diagram written
//! next to ARCHITECTURE.md, apart from the imported current-system diagrams.
use manny_core::brainstorm::{self, Plan, Review};
use manny_core::excalidraw::{Edge, Graph, Node};
use std::fs;
use std::path::PathBuf;

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-diagrams-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("manny.toml"), "[project]\nname = \"bakery\"\n").unwrap();
    d
}

fn graph(nodes: &[(&str, &str)]) -> Graph {
    Graph {
        nodes: nodes
            .iter()
            .map(|&(id, kind)| Node {
                id: id.into(),
                label: id.into(),
                kind: kind.into(),
                tech: String::new(),
                ..Default::default()
            })
            .collect(),
        edges: nodes
            .windows(2)
            .map(|w| Edge {
                from: w[0].0.into(),
                to: w[1].0.into(),
                label: String::new(),
            })
            .collect(),
    }
}

fn proposal() -> Plan {
    Plan {
        architecture_md: "# Bakery\n".into(),
        advisory: vec!["All database access goes through api/src/db.ts.".into()],
        system: graph(&[
            ("customer", "user"),
            ("web", "client"),
            ("api", "service"),
            ("db", "database"),
        ]),
        database: "erDiagram\n  CAKE ||--o{ ORDER_LINE : \"sold in\"\n".into(),
        ..Default::default()
    }
}

#[test]
fn proposal_writes_diagrams() {
    let root = project("ok");
    let wrote = brainstorm::apply(&root, &proposal()).unwrap();
    for f in [brainstorm::SYSTEM_FILE, brainstorm::DATABASE_FILE] {
        assert!(wrote.contains(&f.to_string()), "{f} in {wrote:?}");
    }
    let file = fs::read_to_string(root.join(brainstorm::SYSTEM_FILE)).unwrap();
    assert!(manny_core::excalidraw::is_file(&file), "{file}");
    assert!(fs::read_to_string(root.join(brainstorm::DATABASE_FILE))
        .unwrap()
        .starts_with("erDiagram"));

    // Without diagrams, none are written.
    let bare = project("bare");
    let p = Plan {
        system: Graph::default(),
        database: String::new(),
        ..proposal()
    };
    let wrote = brainstorm::apply(&bare, &p).unwrap();
    assert!(
        !wrote.iter().any(|f| f.starts_with("docs/diagrams")),
        "{wrote:?}"
    );
}

#[test]
fn applying_keeps_the_imported_current_system() {
    let root = project("keep");
    let review = Review {
        summary: "A monolith.".into(),
        system: graph(&[("app", "service"), ("mysql", "database")]),
        database: "erDiagram\n  USER ||--o{ ORDER : places\n".into(),
        ..Default::default()
    };
    let saved = brainstorm::save_review(&root, &review).unwrap();
    assert!(
        saved.contains(&brainstorm::CURRENT_SYSTEM_FILE.to_string()),
        "{saved:?}"
    );
    assert!(
        saved.contains(&brainstorm::CURRENT_DATABASE_FILE.to_string()),
        "{saved:?}"
    );
    let current = fs::read_to_string(root.join(brainstorm::CURRENT_SYSTEM_FILE)).unwrap();

    brainstorm::apply(&root, &proposal()).unwrap();
    assert_eq!(
        fs::read_to_string(root.join(brainstorm::CURRENT_SYSTEM_FILE)).unwrap(),
        current
    );
    assert!(
        fs::read_to_string(root.join(brainstorm::CURRENT_DATABASE_FILE))
            .unwrap()
            .contains("USER")
    );
}
