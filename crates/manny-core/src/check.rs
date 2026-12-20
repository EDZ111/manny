use crate::config::{self, Config};
use crate::sync::{read_lock, render, sha256, LOCK_FILE};
use anyhow::Result;
use globset::{Glob, GlobSetBuilder};
use std::path::Path;
use std::process::Command;

/// Codex stops reading project docs past this many bytes unless project_doc_max_bytes is raised.
pub const CODEX_DEFAULT_MAX_BYTES: u64 = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Finding {
    pub level: Level,
    pub message: String,
}

fn f(level: Level, message: impl Into<String>) -> Finding {
    Finding {
        level,
        message: message.into(),
    }
}

pub fn check(root: &Path, setup: bool) -> Result<Vec<Finding>> {
    let (cfg, raw) = config::load(root)?;
    let mut out = Vec::new();
    check_lock(root, &cfg, &raw, &mut out)?;
    simulate(root, &cfg, &mut out);
    if setup {
        check_setup(root, &cfg, &mut out)?;
    }
    Ok(out)
}

fn check_lock(root: &Path, cfg: &Config, raw: &str, out: &mut Vec<Finding>) -> Result<()> {
    let Some(lock) = read_lock(root)? else {
        out.push(f(Level::Error, format!("no {LOCK_FILE}; run `manny sync`")));
        return Ok(());
    };
    if lock.config_sha256 != sha256(raw.as_bytes()) {
        out.push(f(
            Level::Error,
            "manny.toml changed since the last sync; run `manny sync`",
        ));
    }
    for path in render(cfg).keys().filter(|p| !lock.files.contains_key(*p)) {
        out.push(f(
            Level::Error,
            format!("{path} is not generated yet; run `manny sync`"),
        ));
    }
    for (path, hash) in &lock.files {
        match std::fs::read(root.join(path)) {
            Err(_) => out.push(f(
                Level::Error,
                format!("{path} is missing; run `manny sync`"),
            )),
            Ok(bytes) if sha256(&bytes) != *hash => out.push(f(
                Level::Error,
                format!("{path} was edited by hand (drift); move the change into manny.toml"),
            )),
            Ok(_) => out.push(f(Level::Ok, format!("{path} matches manny.lock"))),
        }
    }
    Ok(())
}

/// Simulates how each agent finds its instructions in the project root.
// shortcut: checks the project root only, not parent or nested directories; walk them once monorepos need it.
fn simulate(root: &Path, cfg: &Config, out: &mut Vec<Finding>) {
    let agents_md = root.join("AGENTS.md");
    if !agents_md.exists() {
        return; // already reported by the lock check
    }

    if cfg.agents.claude {
        let claude_files: Vec<_> = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"]
            .into_iter()
            .filter(|p| root.join(p).exists())
            .collect();
        let imports = claude_files.iter().any(|p| {
            std::fs::read_to_string(root.join(p)).is_ok_and(|s| {
                s.lines()
                    .any(|l| matches!(l.trim(), "@AGENTS.md" | "@./AGENTS.md"))
            })
        });
        if claude_files.is_empty() || imports {
            out.push(f(Level::Ok, "Claude Code loads AGENTS.md"));
        } else {
            out.push(f(
                Level::Warn,
                format!(
                    "{} shadows AGENTS.md for Claude Code; add a line `@AGENTS.md`",
                    claude_files.join(", ")
                ),
            ));
        }
    }

    if cfg.agents.codex {
        if root.join("AGENTS.override.md").exists() {
            out.push(f(
                Level::Warn,
                "AGENTS.override.md replaces AGENTS.md for Codex",
            ));
        }
        let size = std::fs::metadata(&agents_md).map(|m| m.len()).unwrap_or(0);
        if size > CODEX_DEFAULT_MAX_BYTES {
            out.push(f(
                Level::Warn,
                format!("AGENTS.md is {size} bytes; Codex stops reading at {CODEX_DEFAULT_MAX_BYTES} (project_doc_max_bytes)"),
            ));
        } else {
            out.push(f(
                Level::Ok,
                format!("Codex loads AGENTS.md ({size} of {CODEX_DEFAULT_MAX_BYTES} bytes)"),
            ));
        }
    }

    if cfg.agents.gemini {
        let names = std::fs::read_to_string(root.join(".gemini/settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .map(|v| match &v["context"]["fileName"] {
                serde_json::Value::String(s) => vec![s.clone()],
                serde_json::Value::Array(a) => a
                    .iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect(),
                _ => vec![],
            })
            .unwrap_or_default();
        if names.iter().any(|n| n == "AGENTS.md") {
            out.push(f(Level::Ok, "Gemini CLI loads AGENTS.md"));
        } else {
            out.push(f(
                Level::Warn,
                "Gemini CLI ignores AGENTS.md: .gemini/settings.json does not list it in context.fileName",
            ));
        }
    }
}

fn check_setup(root: &Path, cfg: &Config, out: &mut Vec<Finding>) -> Result<()> {
    if cfg.commands.verify.is_empty() {
        out.push(f(
            Level::Error,
            "no verify commands in [commands] verify; `manny verify` would have nothing to run",
        ));
    } else {
        out.push(f(
            Level::Ok,
            format!("{} verify command(s) defined", cfg.commands.verify.len()),
        ));
    }

    let mut b = GlobSetBuilder::new();
    for p in &cfg.paths.protected {
        b.add(Glob::new(p)?);
    }
    let protected = b.build()?;
    let mut required = vec!["manny.toml", LOCK_FILE, "AGENTS.md", ".env"];
    if cfg.agents.claude {
        required.extend(["CLAUDE.md", ".claude/settings.json"]);
    }
    if cfg.agents.codex {
        required.push(".codex/config.toml");
    }
    if cfg.agents.gemini {
        required.push(".gemini/settings.json");
    }
    for path in required {
        if protected.is_match(path) {
            out.push(f(Level::Ok, format!("{path} is protected")));
        } else {
            out.push(f(
                Level::Error,
                format!("{path} is not in [paths] protected; agents could change it"),
            ));
        }
    }

    // The generated hooks call `manny` by name; if it isn't on PATH every hook fails open.
    match Command::new("manny").arg("--version").output() {
        Ok(o) if o.status.success() => {
            out.push(f(Level::Ok, "manny is on PATH, so agent hooks can run"))
        }
        _ => out.push(f(
            Level::Error,
            "manny is not on PATH; agent hooks will fail and allow everything",
        )),
    }

    match gitignored(root, ".env") {
        Some(true) => out.push(f(Level::Ok, ".env is gitignored")),
        Some(false) => out.push(f(
            Level::Error,
            ".env is not gitignored; add it to .gitignore",
        )),
        None => out.push(f(
            Level::Error,
            "cannot check .gitignore: not a git repository, or git is not installed",
        )),
    }
    Ok(())
}

/// Whether git ignores `path`; `None` outside a git repository or without git.
/// Asks git itself, so every .gitignore rule and the global excludes file count.
pub fn gitignored(root: &Path, path: &str) -> Option<bool> {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["check-ignore", "-q", path])
        .status()
        .ok()?;
    match status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}
