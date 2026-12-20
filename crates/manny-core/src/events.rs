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
