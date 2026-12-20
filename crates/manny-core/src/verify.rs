//! Post-turn "done" gate: changed-file boundaries, secret scan, drift, then the verify commands.

use crate::check::{self, Finding, Level};
use crate::config;
use crate::policy::Policy;
use anyhow::{bail, Result};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    Added,
    Modified,
    Deleted,
}

fn f(level: Level, message: impl Into<String>) -> Finding {
    Finding {
        level,
        message: message.into(),
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Uncommitted changes under `root` (staged, unstaged and untracked), relative to `root`.
fn changes(root: &Path) -> Result<Vec<(Change, String)>> {
    // Porcelain paths are relative to the repository top, so strip the project's prefix.
    let prefix = git(root, &["rev-parse", "--show-prefix"])?
        .trim()
        .to_string();
    let status = git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
    )?;
    let mut out = Vec::new();
    let mut entries = status.split('\0').filter(|e| !e.is_empty());
    while let Some(e) = entries.next() {
        if e.len() < 4 {
            continue;
        }
        let (xy, path) = (e.as_bytes(), &e[3..]);
        let change = match (xy[0], xy[1]) {
            (b'?', b'?') | (b'A', _) => Change::Added,
            (b'D', _) | (_, b'D') => Change::Deleted,
            (b'R', _) => {
                // A rename's next entry is the old path, which counts as deleted.
                if let Some(old) = entries.next() {
                    out.push((Change::Deleted, old.to_string()));
                }
                Change::Added
            }
            (b'C', _) => {
                entries.next();
                Change::Added
            }
            _ => Change::Modified,
        };
        out.push((change, path.to_string()));
    }
    Ok(out
        .into_iter()
        .filter_map(|(c, p)| p.strip_prefix(&prefix).map(|p| (c, p.to_string())))
        .collect())
}

/// (name, prefix, minimum length of the key-like run after the prefix)
const SECRETS: &[(&str, &str, usize)] = &[
    ("AWS access key", "AKIA", 16),
    ("GitHub token", "ghp_", 36),
    ("GitHub token", "gho_", 36),
    ("GitHub token", "github_pat_", 40),
    ("API key (sk-...)", "sk-", 32),
    ("Stripe live key", "sk_live_", 16),
    ("Slack token", "xoxb-", 10),
    ("Slack token", "xoxp-", 10),
    ("Google API key", "AIza", 35),
];

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Name of the first secret-looking token in `line`. Never returns the secret itself.
pub fn find_secret(line: &str) -> Option<&'static str> {
    if line.contains("PRIVATE KEY-----") {
        return Some("private key");
    }
    for &(name, prefix, min) in SECRETS {
        for (i, _) in line.match_indices(prefix) {
            // Must start a token, so `task-...` never matches `sk-`.
            let starts_token = !line[..i].chars().next_back().is_some_and(key_char);
            let run = line[i + prefix.len()..]
                .chars()
                .take_while(|&c| key_char(c))
                .count();
            if starts_token && run >= min {
                return Some(name);
            }
        }
    }
    None
}

/// Runs the gate. With `run_commands` false, skips [commands] verify (used by tests).
fn violations_in(policy: &Policy, changes: &[(Change, String)]) -> Vec<(String, String)> {
    changes
        .iter()
        .filter_map(|(change, path)| {
            Some((
                path.clone(),
                policy.check_edit(path, *change != Change::Added)?,
            ))
        })
        .collect()
}

/// Uncommitted changes that cross a protected or create-only boundary: (path, reason).
pub fn violations(root: &Path) -> Result<Vec<(String, String)>> {
    let (cfg, _) = config::load(root)?;
    Ok(violations_in(&Policy::new(&cfg)?, &changes(root)?))
}

/// For `manny watch`: violations not reported since they last appeared. `seen` carries state
/// between calls; a path drops out of it once fixed or committed, so a later change reports again.
pub fn new_violations(
    root: &Path,
    seen: &mut std::collections::HashSet<String>,
) -> Result<Vec<(String, String)>> {
    let now = violations(root)?;
    seen.retain(|p| now.iter().any(|(q, _)| q == p));
    Ok(now
        .into_iter()
        .filter(|(p, _)| seen.insert(p.clone()))
        .collect())
}

/// One `manny watch` pass: logs each new violation as a "violation" event and returns them.
pub fn watch_once(
    root: &Path,
    seen: &mut std::collections::HashSet<String>,
) -> Result<Vec<(String, String)>> {
    let found = new_violations(root, seen)?;
    for (path, reason) in &found {
        crate::events::log(
            serde_json::json!({ "kind": "watch", "project": root, "tool": "watch",
            "target": path, "decision": "violation", "reason": reason }),
        );
    }
    Ok(found)
}

pub fn verify(root: &Path, run_commands: bool) -> Result<Vec<Finding>> {
    let (cfg, _) = config::load(root)?;
    let policy = Policy::new(&cfg)?;
    let mut out: Vec<Finding> = check::check(root, false)?
        .into_iter()
        .filter(|f| f.level != Level::Ok)
        .collect();

    let changes = changes(root)?;
    for (path, reason) in violations_in(&policy, &changes) {
        out.push(f(
            Level::Error,
            format!("{path} changed: {reason}. If you made this change yourself, commit it."),
        ));
    }
    for (change, path) in &changes {
        if *change == Change::Deleted {
            continue;
        }
        let Ok(bytes) = std::fs::read(root.join(path)) else {
            continue;
        };
        // Skip binaries and very large files.
        if bytes.len() > 2 * 1024 * 1024 || bytes.iter().take(8192).any(|&b| b == 0) {
            continue;
        }
        for (n, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if let Some(kind) = find_secret(line) {
                out.push(f(
                    Level::Error,
                    format!("possible {kind} in {path}:{}", n + 1),
                ));
            }
        }
    }
    if changes.is_empty() {
        out.push(f(Level::Ok, "no uncommitted changes"));
    } else {
        out.push(f(
            Level::Ok,
            format!(
                "{} changed file(s) checked for boundaries and secrets",
                changes.len()
            ),
        ));
    }

    if run_commands {
        if cfg.commands.verify.is_empty() {
            out.push(f(
                Level::Warn,
                "no [commands] verify defined; nothing proves the change works",
            ));
        }
        for cmd in &cfg.commands.verify {
            eprintln!("manny verify: running `{cmd}`");
            let status = if cfg!(windows) {
                Command::new("cmd")
                    .args(["/C", cmd])
                    .current_dir(root)
                    .status()
            } else {
                Command::new("sh")
                    .args(["-c", cmd])
                    .current_dir(root)
                    .status()
            };
            match status {
                Ok(s) if s.success() => out.push(f(Level::Ok, format!("`{cmd}` passed"))),
                Ok(s) => out.push(f(Level::Error, format!("`{cmd}` failed ({s})"))),
                Err(e) => out.push(f(Level::Error, format!("`{cmd}` could not start: {e}"))),
            }
        }
    }
    Ok(out)
}
