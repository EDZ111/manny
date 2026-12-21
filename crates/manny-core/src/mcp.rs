//! `manny mcp`: a small MCP server over stdio (JSON-RPC 2.0, one message per line), so coding
//! agents read and change the architecture model through [`crate::architecture`], the same
//! code the CLI and the app use. Only tools are served.

use crate::architecture::{self, Update, MODEL_FILE};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::Path;

/// Sent back when the client names no protocol version; the tool calls served here are the
/// same in every version so far.
const PROTOCOL: &str = "2025-06-18";
const MAX_LINE: usize = 1 << 20;

fn tools() -> Value {
    let text = |d: &str| json!({ "type": "string", "description": d });
    let edge = |d: &str, label: bool| {
        let mut props = json!({ "from": text("Id of the calling part."), "to": text("Id of the part it calls.") });
        if label {
            props["label"] = text("1 to 3 words, e.g. REST, SQL, enqueue.");
        }
        json!({ "type": "array", "description": d, "items": {
            "type": "object", "properties": props, "required": ["from", "to"], "additionalProperties": false,
        }})
    };
    json!([
        {
            "name": "architecture_get",
            "description": format!("Read this project's architecture model ({MODEL_FILE}): its parts, the code paths that implement each, and the connections between them, plus where the model and the code differ. Read it before changing the project's structure."),
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        },
        {
            "name": "architecture_update",
            "description": "Change the architecture model when you add, remove or move a part of the system, so the model matches the code. Removals run first, then upserts. Nothing is written unless the result is valid. Redraws docs/diagrams/system.excalidraw from the model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "upsert_nodes": {
                        "type": "array",
                        "description": "Parts to add or change, by id. For a part that exists, only the fields you give change.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": text("Short stable id, e.g. api."),
                                "label": text("Name, up to 3 words."),
                                "kind": { "type": "string", "enum": ["user", "client", "service", "database", "queue", "storage", "external"] },
                                "tech": text("The technology, e.g. PostgreSQL 16."),
                                "group": text("Parts that work together share a group, e.g. Backend."),
                                "boundary": text("Where it runs, e.g. AWS Cloud. Empty for users and outside services."),
                                "description": text("What the part does, in a sentence."),
                                "code": { "type": "array", "items": { "type": "string" }, "description": "Files or directories that implement the part, relative to the project root, e.g. crates/api." },
                            },
                            "required": ["id"],
                            "additionalProperties": false,
                        },
                    },
                    "remove_nodes": { "type": "array", "items": { "type": "string" }, "description": "Ids of parts to remove; their connections go too." },
                    "upsert_edges": edge("Connections to add or relabel, from the caller to what it calls. Both parts must exist.", true),
                    "remove_edges": edge("Connections to remove.", false),
                },
                "additionalProperties": false,
            },
        },
        {
            "name": "architecture_check",
            "description": "List where the architecture model and the code differ: code paths that don't exist, source folders no part claims, connections to unknown parts.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
        },
    ])
}

fn call(root: &Path, name: &str, args: Value) -> Result<Value> {
    let drift = || architecture::check(root).unwrap_or_default();
    Ok(match name {
        "architecture_get" => match architecture::load(root)? {
            Some(model) => json!({ "file": MODEL_FILE, "model": model, "drift": drift() }),
            None => json!({
                "file": MODEL_FILE, "model": null, "drift": [],
                "note": "This project has no architecture model yet; architecture_update creates it.",
            }),
        },
        "architecture_check" => match architecture::check(root) {
            Some(drift) => json!({ "file": MODEL_FILE, "drift": drift }),
            None => bail!("this project has no architecture model yet ({MODEL_FILE}); architecture_update creates it"),
        },
        "architecture_update" => {
            let args = if args.is_null() { json!({}) } else { args };
            let update: Update = serde_json::from_value(args)?;
            let model = architecture::update(root, update)?;
            json!({ "file": MODEL_FILE, "model": model, "drift": drift() })
        }
        _ => bail!("unknown tool `{name}`"),
    })
}

/// Answers one line from the client. `None` for notifications and blank lines, which get no reply.
pub fn handle(root: &Path, line: &str) -> Option<String> {
    if line.trim().is_empty() {
        return None;
    }
    let error = |id: Value, code: i32, message: &str| {
        Some(
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
                .to_string(),
        )
    };
    if line.len() > MAX_LINE {
        return error(Value::Null, -32600, "message too large");
    }
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return error(Value::Null, -32700, "not JSON");
    };
    let method = msg["method"].as_str()?; // a response to something we never asked
    let id = msg.get("id").filter(|id| !id.is_null())?.clone(); // a notification
    let result = match method {
        "initialize" => json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "manny", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let params = &msg["params"];
            let name = params["name"].as_str().unwrap_or_default();
            // A failed or panicking tool is an answer the agent can read, never a dead server.
            let outcome =
                std::panic::catch_unwind(|| call(root, name, params["arguments"].clone()))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("manny hit a bug running this tool")));
            let (text, is_error) = match outcome {
                Ok(v) => (
                    serde_json::to_string_pretty(&v).unwrap_or_else(|e| e.to_string()),
                    false,
                ),
                Err(e) => (format!("{e:#}"), true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
        }
        _ => return error(id, -32601, "method not found"),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}
