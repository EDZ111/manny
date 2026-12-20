//! Deterministic policy engine: decides whether an agent's edit or shell command is allowed.

use crate::config::{self, Config};
use anyhow::Result;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Edit(String),
    Shell(String),
}

#[derive(Debug)]
pub struct Verdict {
    pub tool: String,
    pub target: String,
    /// `Some(reason)` when the action is blocked.
    pub blocked: Option<String>,
}

pub struct Policy {
    protected: GlobSet,
    create_only: GlobSet,
    blocked: Vec<(String, Vec<String>)>,
}

fn globset(patterns: &[String]) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        // macOS and Windows file systems ignore case, so `MANNY.TOML` is the same file as `manny.toml`.
        b.add(
            GlobBuilder::new(p)
                .case_insensitive(cfg!(any(target_os = "macos", windows)))
                .build()?,
        );
    }
    Ok(b.build()?)
}

fn tokens(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|t| t.trim_matches(|c| c == '"' || c == '\'').to_string())
        .collect()
}

impl Policy {
    pub fn new(cfg: &Config) -> Result<Self> {
        Ok(Policy {
            protected: globset(&cfg.paths.protected)?,
            create_only: globset(&cfg.paths.create_only)?,
            blocked: cfg
                .commands
                .blocked
                .iter()
                .map(|b| (b.clone(), tokens(b)))
                .collect(),
        })
    }

    /// `rel` is relative to the project root, with `/` separators.
    pub fn check_edit(&self, rel: &str, exists: bool) -> Option<String> {
        if self.protected.is_match(rel) {
            return Some(format!("{rel} is a protected path in manny.toml"));
        }
        if exists && self.create_only.is_match(rel) {
            return Some(format!(
                "{rel} is create-only in manny.toml: add a new file instead of changing this one"
            ));
        }
        None
    }

    /// Blocks a command when any of its segments (split on `;`, `&`, `|`, newlines) contains
    /// a blocked command's words in order, e.g. `git push origin main --force` for `git push --force`.
    // shortcut: word matching, not a shell parser; reordered flags (`rm -fr /`) or `eval` slip through. `manny verify` is the backstop.
    pub fn check_shell(&self, command: &str) -> Option<String> {
        for segment in command.split([';', '&', '|', '\n']) {
            let words = tokens(segment);
            for (raw, want) in &self.blocked {
                let mut it = words.iter();
                if !want.is_empty() && want.iter().all(|w| it.any(|x| x == w)) {
                    return Some(format!("`{raw}` is a blocked command in manny.toml"));
                }
            }
        }
        None
    }
}

/// The edits and shell commands in a pre-tool hook payload. Tools manny does not govern
/// (reads, searches, web) yield nothing. Tool names do not overlap between agents.
pub fn actions(payload: &Value) -> Vec<Action> {
    let input = &payload["tool_input"];
    let field = |k: &str| match &input[k] {
        Value::String(s) => Some(s.clone()),
        // Some Codex versions send the shell command as an argv array.
        Value::Array(a) => Some(
            a.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    };
    match payload["tool_name"].as_str().unwrap_or("") {
        // Claude Code: Edit, Write, MultiEdit. Gemini CLI: write_file, replace.
        "Edit" | "Write" | "MultiEdit" | "write_file" | "replace" => {
            field("file_path").map(Action::Edit).into_iter().collect()
        }
        "NotebookEdit" => field("notebook_path")
            .map(Action::Edit)
            .into_iter()
            .collect(),
        // Claude Code and Codex: Bash. Gemini CLI: run_shell_command. Older Codex: shell.
        "Bash" | "run_shell_command" | "shell" => {
            field("command").map(Action::Shell).into_iter().collect()
        }
        "apply_patch" => patch_paths(
            &field("command")
                .or_else(|| field("input"))
                .unwrap_or_default(),
        )
        .into_iter()
        .map(Action::Edit)
        .collect(),
        _ => vec![],
    }
}

/// File paths touched by a Codex apply_patch body.
pub fn patch_paths(patch: &str) -> Vec<String> {
    patch
        .lines()
        .filter_map(|l| {
            [
                "*** Add File: ",
                "*** Update File: ",
                "*** Delete File: ",
                "*** Move to: ",
            ]
            .iter()
            .find_map(|p| l.strip_prefix(p))
            .map(|p| p.trim().to_string())
        })
        .collect()
}

/// Resolves `..` without touching the disk, so `new/../manny.toml` can't dodge a glob.
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// Canonicalizes the deepest existing ancestor, so files that don't exist yet still resolve
/// symlinks like macOS's /tmp -> /private/tmp.
fn canonical(p: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut cur = p;
    loop {
        if let Ok(c) = cur.canonicalize() {
            return tail.iter().rev().fold(c, |acc, t| acc.join(t));
        }
        match (cur.file_name(), cur.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name.to_os_string());
                cur = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Path relative to `root` with `/` separators, or `None` if it is outside the project.
pub fn relative(root: &Path, cwd: &Path, path: &str) -> Option<String> {
    let abs = canonical(&normalize(&cwd.join(path)));
    let rel = abs.strip_prefix(canonical(root)).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// Evaluates a pre-tool hook payload. Returns no verdicts outside a manny project.
pub fn evaluate(payload: &Value, fallback_cwd: &Path) -> Result<(Option<PathBuf>, Vec<Verdict>)> {
    let cwd = payload["cwd"]
        .as_str()
        .map(PathBuf::from)
        .unwrap_or_else(|| fallback_cwd.to_path_buf());
    let Some(root) = config::find_root(&cwd) else {
        return Ok((None, vec![]));
    };
    let (cfg, _) = config::load(&root)?;
    let policy = Policy::new(&cfg)?;
    let tool = payload["tool_name"].as_str().unwrap_or("").to_string();
    let verdicts = actions(payload)
        .into_iter()
        .filter_map(|a| match a {
            Action::Edit(path) => {
                let rel = relative(&root, &cwd, &path)?;
                let blocked = policy.check_edit(&rel, root.join(&rel).exists());
                Some(Verdict {
                    tool: tool.clone(),
                    target: rel,
                    blocked,
                })
            }
            Action::Shell(cmd) => {
                let blocked = policy.check_shell(&cmd);
                Some(Verdict {
                    tool: tool.clone(),
                    target: cmd,
                    blocked,
                })
            }
        })
        .collect();
    Ok((Some(root), verdicts))
}
