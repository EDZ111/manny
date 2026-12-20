//! One test per binary: it sets MANNY_HOME for the whole process.
use manny_core::config::{self, Global, McpServer};
use manny_core::library::{self, Target};
use manny_core::{check, sync};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("manny-library-{}", std::process::id()))
        .join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

fn json(p: PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn templates_globals_mcp_plugins_and_one_click_projects() {
    std::env::set_var("MANNY_HOME", dir("home"));
    let work = dir("work");

    // A user template: a built-in copy plus an MCP server and a plugin.
    let mut cfg = library::templates()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "default")
        .unwrap()
        .config;
    assert!(library::save_template("default", &cfg)
        .unwrap_err()
        .to_string()
        .contains("built-in"));
    cfg.mcp.insert(
        "github".into(),
        McpServer {
            command: "npx".into(),
            args: vec!["-y".into(), "gh-mcp".into()],
            env: vec!["GITHUB_TOKEN".into()],
            ..Default::default()
        },
    );
    cfg.plugins.claude.push("fmt@team".into());
    cfg.plugins
        .marketplaces
        .insert("team".into(), "acme/claude-plugins".into());
    library::save_template("web", &cfg).unwrap();

    // Secrets can't be stored: env holds names only.
    let mut bad = cfg.clone();
    bad.mcp.get_mut("github").unwrap().env = vec!["GITHUB_TOKEN=ghp_123".into()];
    assert!(library::save_template("bad", &bad)
        .unwrap_err()
        .to_string()
        .contains("never values"));
    let mut bad = cfg.clone();
    bad.mcp.insert(
        "both".into(),
        McpServer {
            command: "x".into(),
            url: "https://x".into(),
            ..Default::default()
        },
    );
    assert!(library::save_template("bad", &bad).is_err());

    let names: Vec<String> = library::templates()
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["default", "rust-cli", "web"]);

    // Global rules and a remote MCP server reach every project, live.
    config::save_global(&Global {
        rules: config::Rules {
            advisory: vec!["Answer in English.".into()],
        },
        mcp: [(
            "docs".into(),
            McpServer {
                url: "https://docs.example/mcp".into(),
                bearer_token_env: "DOCS_TOKEN".into(),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    })
    .unwrap();

    // One click: new folder from the user template.
    let root = library::create_project(
        Target::New {
            parent: &work,
            name: "shop",
        },
        "web",
        None,
    )
    .unwrap();
    assert_eq!(root, work.join("shop"));
    assert!(root.join(".git").is_dir(), "git init ran");
    assert!(fs::read_to_string(root.join("manny.toml"))
        .unwrap()
        .contains("name = \"shop\""));
    assert!(fs::read_to_string(root.join("AGENTS.md"))
        .unwrap()
        .contains("Answer in English."));

    let mcp = json(root.join(".mcp.json"));
    assert_eq!(
        mcp["mcpServers"]["github"]["env"]["GITHUB_TOKEN"],
        "${GITHUB_TOKEN}"
    );
    assert_eq!(mcp["mcpServers"]["docs"]["type"], "http");
    assert_eq!(
        mcp["mcpServers"]["docs"]["headers"]["Authorization"],
        "Bearer ${DOCS_TOKEN}"
    );
    let claude = json(root.join(".claude/settings.json"));
    assert_eq!(claude["enabledPlugins"]["fmt@team"], true);
    assert_eq!(
        claude["extraKnownMarketplaces"]["team"]["source"]["repo"],
        "acme/claude-plugins"
    );
    let gemini = json(root.join(".gemini/settings.json"));
    assert_eq!(
        gemini["mcpServers"]["docs"]["httpUrl"],
        "https://docs.example/mcp"
    );
    let codex: toml::Table =
        toml::from_str(&fs::read_to_string(root.join(".codex/config.toml")).unwrap()).unwrap();
    assert_eq!(
        codex["mcp_servers"]["github"]["env_vars"][0].as_str(),
        Some("GITHUB_TOKEN")
    );
    assert_eq!(
        codex["mcp_servers"]["docs"]["bearer_token_env_var"].as_str(),
        Some("DOCS_TOKEN")
    );
    assert!(
        manny_core::dashboard::projects(&work).contains(&root),
        "added to the explorer"
    );

    // Editing the global file marks every project out of sync until it is synced.
    let ok = |r: &PathBuf| {
        check::check(r, true)
            .unwrap()
            .iter()
            .all(|f| f.message.find("changed since").is_none())
    };
    assert!(ok(&root));
    config::save_global(&Global::default()).unwrap();
    assert!(!ok(&root), "global edit needs a sync");
    sync::sync(&root, false).unwrap();
    assert!(ok(&root));
    assert!(
        json(root.join(".mcp.json"))["mcpServers"]
            .get("docs")
            .is_none(),
        "global server removed"
    );

    // Existing folder: allowed once; a folder inside a project or a taken name is refused.
    let existing = dir("existing");
    library::create_project(Target::Existing(&existing), "default", None).unwrap();
    assert!(
        library::create_project(Target::Existing(&root.join(".git")), "default", None).is_err()
    );
    assert!(library::create_project(
        Target::New {
            parent: &work,
            name: "shop"
        },
        "default",
        None
    )
    .is_err());
    assert!(library::create_project(
        Target::New {
            parent: &work,
            name: "../x"
        },
        "default",
        None
    )
    .is_err());

    library::delete_template("web").unwrap();
    assert!(library::delete_template("default").is_err());
}
