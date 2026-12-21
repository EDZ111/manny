//! `manny sync` registers the `manny mcp` server with every agent and tells agents about the model.
use manny_core::config::Config;
use manny_core::sync::render;
use serde_json::{json, Value};

fn config(extra: &str) -> Config {
    toml::from_str(&format!(
        "[project]\nname = \"shop\"\n[agents]\nclaude = true\ncodex = true\ngemini = true\n{extra}"
    ))
    .unwrap()
}

#[test]
fn every_agent_gets_the_manny_server() {
    let files = render(&config(""));
    let claude: Value = serde_json::from_str(&files[".mcp.json"]).unwrap();
    assert_eq!(
        claude["mcpServers"]["manny"],
        json!({ "type": "stdio", "command": "manny", "args": ["mcp"], "env": {} })
    );
    let gemini: Value = serde_json::from_str(&files[".gemini/settings.json"]).unwrap();
    assert_eq!(
        gemini["mcpServers"]["manny"],
        json!({ "command": "manny", "args": ["mcp"], "env": {} })
    );
    let codex: toml::Table = toml::from_str(&files[".codex/config.toml"]).unwrap();
    assert_eq!(
        codex["mcp_servers"]["manny"]["command"].as_str(),
        Some("manny")
    );
    assert_eq!(
        codex["mcp_servers"]["manny"]["args"][0].as_str(),
        Some("mcp")
    );

    let agents = &files["AGENTS.md"];
    assert!(agents.contains("docs/architecture/model.json"), "{agents}");
    for tool in [
        "architecture_get",
        "architecture_update",
        "architecture_check",
    ] {
        assert!(agents.contains(tool), "{tool} in {agents}");
    }
}

#[test]
fn a_server_the_user_named_manny_wins() {
    let files = render(&config(
        "[mcp.manny]\ncommand = \"my-manny\"\n[mcp.docs]\nurl = \"https://docs.example/mcp\"\n",
    ));
    let claude: Value = serde_json::from_str(&files[".mcp.json"]).unwrap();
    assert_eq!(claude["mcpServers"]["manny"]["command"], "my-manny");
    assert_eq!(claude["mcpServers"]["docs"]["type"], "http");
    assert_eq!(claude["mcpServers"].as_object().unwrap().len(), 2);
}
