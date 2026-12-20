//! Project setup: scaffolding, the brief, and picking which global settings a project imports.
//! One test per binary: it sets MANNY_HOME for the whole process.
use manny_core::config::{self, Global, GlobalImport, McpServer, Plugins};
use manny_core::library::{self, Target};
use std::fs;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("manny-setup-{}", std::process::id()))
        .join(name);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

#[test]
fn scaffold_brief_and_global_picks() {
    std::env::set_var("MANNY_HOME", dir("home"));
    let server = |url: &str| McpServer {
        url: url.into(),
        ..Default::default()
    };
    config::save_global(&Global {
        rules: config::Rules {
            advisory: vec!["Answer in English.".into()],
        },
        commands: config::Commands {
            blocked: vec!["terraform destroy".into()],
            verify: vec![],
        },
        mcp: [
            ("docs".into(), server("https://docs.example/mcp")),
            ("jira".into(), server("https://jira.example/mcp")),
        ]
        .into(),
        plugins: Plugins {
            claude: vec!["review@team".into(), "lint@other".into()],
            marketplaces: [
                ("team".into(), "acme/team".into()),
                ("other".into(), "acme/other".into()),
            ]
            .into(),
            gemini: vec![],
        },
        ..Default::default()
    })
    .unwrap();

    // Empty folder: everything is scaffolded, and only the picked global items come in.
    let pick = GlobalImport {
        rules: true,
        paths: true,
        commands: false,
        mcp: vec!["docs".into()],
        plugins: vec!["review@team".into()],
    };
    let work = dir("work");
    let root = library::create_project(
        Target::New {
            parent: &work,
            name: "app",
        },
        "default",
        Some(&pick),
    )
    .unwrap();
    assert!(
        root.join("README.md").is_file(),
        "empty folder gets a README"
    );
    let gitignore = fs::read_to_string(root.join(".gitignore")).unwrap();
    assert!(gitignore.contains(".env\n") && gitignore.contains("!.env.example"));
    let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    assert!(agents.contains("Read `docs/PROJECT.md` first"));
    assert!(agents.contains("Answer in English."), "rules imported");
    assert!(
        !agents.contains("terraform destroy"),
        "commands not imported"
    );
    let mcp = fs::read_to_string(root.join(".mcp.json")).unwrap();
    assert!(
        mcp.contains("docs") && !mcp.contains("jira"),
        "only the picked MCP server: {mcp}"
    );
    let claude = fs::read_to_string(root.join(".claude/settings.json")).unwrap();
    assert!(claude.contains("review@team") && !claude.contains("lint@other"));
    assert!(
        claude.contains("acme/team") && !claude.contains("acme/other"),
        "marketplace follows its plugin"
    );
    assert_eq!(
        config::load(&root).unwrap().0.global,
        Some(pick),
        "picks saved in manny.toml"
    );

    // The brief: stub on create, edited from the app.
    let (path, text) = library::read_brief(&root).unwrap();
    assert_eq!(path, "docs/PROJECT.md");
    assert!(text.contains("## What are we building?"));
    library::save_brief(&root, "# Shop\n\nA bakery shop.\n").unwrap();
    assert_eq!(
        library::read_brief(&root).unwrap().1,
        "# Shop\n\nA bakery shop.\n"
    );

    // Existing folder with code: nothing of theirs is overwritten, no README, .gitignore extended.
    let existing = dir("existing");
    fs::write(existing.join("main.py"), "print(1)\n").unwrap();
    fs::write(existing.join(".gitignore"), "node_modules").unwrap();
    library::create_project(Target::Existing(&existing), "default", None).unwrap();
    assert!(!existing.join("README.md").exists());
    assert_eq!(
        fs::read_to_string(existing.join("main.py")).unwrap(),
        "print(1)\n"
    );
    let gi = fs::read_to_string(existing.join(".gitignore")).unwrap();
    assert!(
        gi.starts_with("node_modules\n# Secrets") && gi.contains(".env.*"),
        "{gi}"
    );
    // No [global] table: everything global is imported.
    let agents = fs::read_to_string(existing.join("AGENTS.md")).unwrap();
    assert!(agents.contains("terraform destroy"));

    // A brief path in manny.toml can't escape the project.
    let toml = existing.join("manny.toml");
    let text = fs::read_to_string(&toml)
        .unwrap()
        .replace("brief = \"docs/PROJECT.md\"", "brief = \"../outside.md\"");
    fs::write(&toml, text).unwrap();
    assert!(library::save_brief(&existing, "x").is_err());
}
