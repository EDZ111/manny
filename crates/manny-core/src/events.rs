//! Appends allow/block events as JSON lines to ~/.manny/events.jsonl (or $MANNY_HOME/events.jsonl).

use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;

pub fn manny_home() -> Option<PathBuf> {
    std::env::var_os("MANNY_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".manny")))
}

/// Best effort: a full disk or read-only home must never block or break an agent's tool call.
pub fn log(mut event: Value) {
    let Some(dir) = manny_home() else { return };
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    event["ts"] = ts.into();
    let _ = std::fs::create_dir_all(&dir).and_then(|_| {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("events.jsonl"))?;
        // One write per line, so concurrent hooks appending to the log don't interleave.
        f.write_all(format!("{event}\n").as_bytes())
    });
}

/// The newest `limit` events for one project, newest first. Unreadable lines are skipped.
// shortcut: reads the whole log each time; rotate or index it once logs reach many MB.
pub fn read(project: &std::path::Path, limit: usize) -> Vec<Value> {
    let Some(text) =
        manny_home().and_then(|d| std::fs::read_to_string(d.join("events.jsonl")).ok())
    else {
        return vec![];
    };
    let project = project
        .canonicalize()
        .unwrap_or_else(|_| project.to_path_buf());
    let project = Value::from(project.to_string_lossy().into_owned());
    text.lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["project"] == project)
        .take(limit)
        .collect()
}

/// Distinct projects that agents have run in, newest first.
// shortcut: reads the whole log each call, like `read`; index it if the log gets large.
pub fn projects() -> Vec<std::path::PathBuf> {
    let Some(text) =
        manny_home().and_then(|d| std::fs::read_to_string(d.join("events.jsonl")).ok())
    else {
        return vec![];
    };
    let mut out: Vec<std::path::PathBuf> = vec![];
    for e in text
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        if let Some(p) = e["project"].as_str().map(std::path::PathBuf::from) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}
