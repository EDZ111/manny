//! `manny mcp`: JSON-RPC lines in, replies out.
use manny_core::architecture::MODEL_FILE;
use manny_core::mcp::handle;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-mcp-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("crates/api")).unwrap();
    fs::write(d.join("manny.toml"), "[project]\nname = \"shop\"\n").unwrap();
    d
}

fn ask(root: &Path, msg: Value) -> Value {
    serde_json::from_str(&handle(root, &msg.to_string()).expect("a reply")).unwrap()
}

/// Calls a tool; returns (the text it answered, whether it is an error).
fn call(root: &Path, name: &str, args: Value) -> (String, bool) {
    let r = ask(
        root,
        json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": name, "arguments": args } }),
    );
    assert_eq!(r["id"], 7);
    assert!(
        r.get("error").is_none(),
        "tool failures are tool results: {r}"
    );
    let result = &r["result"];
    assert_eq!(result["content"][0]["type"], "text");
    (
        result["content"][0]["text"].as_str().unwrap().to_string(),
        result["isError"].as_bool().unwrap(),
    )
}

#[test]
fn handshake_and_tool_list() {
    let root = project("handshake");
    let init = ask(
        &root,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26", "capabilities": {} } }),
    );
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["serverInfo"]["name"], "manny");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    // Notifications and blank lines get no reply.
    assert!(handle(
        &root,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
    )
    .is_none());
    assert!(handle(&root, "  ").is_none());

    let list = ask(
        &root,
        json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/list" }),
    );
    assert_eq!(list["id"], "a");
    let names: Vec<_> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            assert_eq!(t["inputSchema"]["type"], "object", "{t}");
            t["name"].as_str().unwrap()
        })
        .collect();
    assert_eq!(
        names,
        [
            "architecture_get",
            "architecture_update",
            "architecture_check"
        ]
    );

    assert_eq!(
        ask(
            &root,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" })
        )["result"],
        json!({})
    );
    assert_eq!(
        ask(
            &root,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" })
        )["error"]["code"],
        -32601
    );
    let garbage: Value = serde_json::from_str(&handle(&root, "{ not json").unwrap()).unwrap();
    assert_eq!(garbage["error"]["code"], -32700);
    assert!(garbage["id"].is_null());
}

#[test]
fn tools_read_change_and_check_the_model() {
    let root = project("tools");
    let (text, is_error) = call(&root, "architecture_get", json!({}));
    assert!(
        !is_error && text.contains("no architecture model yet"),
        "{text}"
    );
    assert!(
        call(&root, "architecture_check", json!({})).1,
        "nothing to check yet"
    );

    let (text, is_error) = call(
        &root,
        "architecture_update",
        json!({
            "upsert_nodes": [
                { "id": "api", "label": "API", "kind": "service", "code": ["crates/api"] },
                { "id": "db", "label": "DB", "kind": "database", "code": ["crates/db"] },
            ],
            "upsert_edges": [{ "from": "api", "to": "db", "label": "SQL" }],
        }),
    );
    assert!(!is_error, "{text}");
    assert!(root.join(MODEL_FILE).is_file());
    assert!(root.join("docs/diagrams/system.excalidraw").is_file());
    let reply: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(reply["model"]["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(
        reply["drift"],
        json!(["part `db`: code path `crates/db` does not exist"])
    );

    let (text, _) = call(&root, "architecture_get", json!({}));
    let got: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(got["model"]["edges"][0]["label"], "SQL");
    let (text, is_error) = call(&root, "architecture_check", json!({}));
    assert!(!is_error && text.contains("crates/db"), "{text}");

    // Bad calls come back as tool errors and leave the model as it was.
    let before = fs::read_to_string(root.join(MODEL_FILE)).unwrap();
    for (name, args) in [
        (
            "architecture_update",
            json!({ "upsert_edges": [{ "from": "api", "to": "ghost" }] }),
        ),
        (
            "architecture_update",
            json!({ "upsert_nodes": [{ "id": "" }] }),
        ),
        ("architecture_update", json!({ "upsert_nodes": "api" })),
        ("architecture_update", json!({ "nodes": [] })),
        ("architecture_delete", json!({})),
    ] {
        let (text, is_error) = call(&root, name, args.clone());
        assert!(is_error, "{name} {args}: {text}");
    }
    assert_eq!(fs::read_to_string(root.join(MODEL_FILE)).unwrap(), before);
}
