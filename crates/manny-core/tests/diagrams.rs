//! The app's brainstorm proposal: diagrams written next to ARCHITECTURE.md, drawn by the vendored
//! floorplan engine. Drawing is skipped (with a note) where Node isn't installed.
use manny_core::brainstorm::{self, Plan};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-diagrams-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("manny.toml"), "[project]\nname = \"bakery\"\n").unwrap();
    d
}

fn engine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/floorplan")
}

fn proposal() -> Plan {
    Plan {
        architecture_md: "# Bakery\n".into(),
        advisory: vec!["All database access goes through api/src/db.ts.".into()],
        plan: json!({
            "$schema": "floorplan/plan@1", "source": "docs/PROJECT.md", "stack": ["React", "Node", "Postgres"],
            "files": [
                {"path": "web/src/Shop.tsx", "name": "Shop page", "description": "Lists the cakes.", "screen": "/", "calls": ["GET /api/cakes"]},
                {"path": "api/src/cakes.ts", "name": "Cake routes", "description": "Answers cake requests.", "uses": ["api/src/db.ts"]},
                {"path": "api/src/db.ts", "name": "Database helper", "description": "Reads the database.", "data": ["db"]}
            ],
            "endpoints": [{"method": "GET", "path": "/api/cakes", "file": "api/src/cakes.ts", "name": "List cakes",
                           "description": "Returns the cakes.", "access": "public", "publicBecause": "read-only shop window"}]
        }),
        architecture: json!({
            "project": {"name": "Bakery", "summary": "An online bakery."},
            "nodes": [
                {"id": "web", "label": "Website", "kind": "ui", "summary": "What customers see.", "paths": ["web/**"]},
                {"id": "api", "label": "Server", "kind": "service", "summary": "Answers the website.", "paths": ["api/**"]},
                {"id": "db", "label": "Database", "kind": "external", "summary": "Postgres."}
            ]
        }),
        database: "erDiagram\n  CAKE ||--o{ ORDER_LINE : \"sold in\"\n".into(),
        ..Default::default()
    }
}

fn has_node() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn proposal_writes_diagrams_and_floorplan_draws_them() {
    let root = project("ok");
    let wrote = brainstorm::apply(&root, &proposal()).unwrap();
    for f in [
        brainstorm::PLAN_FILE,
        brainstorm::ARCH_JSON_FILE,
        brainstorm::DATABASE_FILE,
    ] {
        assert!(wrote.contains(&f.to_string()), "{f} in {wrote:?}");
    }
    assert!(fs::read_to_string(root.join(brainstorm::DATABASE_FILE))
        .unwrap()
        .starts_with("erDiagram"));

    // Without the other half, a blueprint is not written.
    let half = project("half");
    let p = Plan {
        architecture: serde_json::Value::Null,
        database: String::new(),
        ..proposal()
    };
    let wrote = brainstorm::apply(&half, &p).unwrap();
    assert!(
        !wrote.iter().any(|f| f.starts_with("docs/diagrams")),
        "{wrote:?}"
    );
    assert!(
        brainstorm::draw(&half, &engine()).is_err(),
        "nothing to draw"
    );

    if !has_node() {
        eprintln!("node not installed: skipping the floorplan drawing check");
        return;
    }
    brainstorm::draw(&root, &engine()).unwrap();
    let map = fs::read_to_string(root.join(brainstorm::MAP_FILE)).unwrap();
    assert!(
        map.contains("Cake routes"),
        "the map holds the planned files"
    );

    // floorplan's report comes back when it rejects a blueprint.
    let bad = project("bad");
    let mut p = proposal();
    p.plan["endpoints"][0]["file"] = json!("api/src/missing.ts");
    brainstorm::apply(&bad, &p).unwrap();
    let err = brainstorm::draw(&bad, &engine()).unwrap_err().to_string();
    assert!(
        err.contains("rejected") && err.contains("missing.ts"),
        "{err}"
    );
}
