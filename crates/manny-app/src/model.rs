//! Everything the dashboard shows, computed from manny-core. No UI code here.

use anyhow::Result;
use manny_core::check::{self, Finding, Level};
use manny_core::health::{self, PackResult};
use manny_core::{config, events, sync};
use serde_json::Value;
use std::path::Path;

pub struct AgentMap {
    pub name: &'static str,
    pub enabled: bool,
    /// Files the agent reads, in load order, and whether each exists.
    pub files: Vec<(String, bool)>,
    pub issues: Vec<Finding>,
}

pub struct Snapshot {
    pub name: String,
    pub setup: Vec<Finding>,
    pub health: Vec<PackResult>,
    pub agents: Vec<AgentMap>,
    pub advisory: Vec<String>,
    /// (kind, value): kind is "protected", "create-only" or "blocked".
    pub enforced: Vec<(&'static str, String)>,
    pub events: Vec<Value>,
    pub status: Level,
}

/// Shell tools across the three agents; any other tool in an event edited a file.
pub fn is_shell_tool(tool: &str) -> bool {
    matches!(tool, "Bash" | "run_shell_command" | "shell")
}

/// A hook block, a failed verify, or a protected-path change seen by `manny watch`.
pub fn is_block(decision: &str) -> bool {
    matches!(decision, "block" | "violation")
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Red: drift or a failed setup check. Amber: warnings, failed best-practice checks, or a
/// block in the last 10 minutes. Green: everything else.
pub fn status(setup: &[Finding], health: &[PackResult], events: &[Value], now: u64) -> Level {
    if setup.iter().any(|f| f.level == Level::Error) {
        return Level::Error;
    }
    let recent_block = events.iter().any(|e| {
        is_block(e["decision"].as_str().unwrap_or("")) && e["ts"].as_u64().unwrap_or(0) + 600 > now
    });
    let failed_pack = health
        .iter()
        .flat_map(|p| &p.results)
        .any(|r| r.level == Level::Error);
    if recent_block || failed_pack || setup.iter().any(|f| f.level == Level::Warn) {
        Level::Warn
    } else {
        Level::Ok
    }
}

pub fn snapshot(root: &Path) -> Result<Snapshot> {
    let (cfg, _) = config::load(root)?;
    let setup = check::check(root, true)?;
    let health = health::health(root)?;
    let events = events::read(root, 200);
    let exists = |f: &str| (f.to_string(), root.join(f).exists());
    let optional = |f: &str| root.join(f).exists().then(|| exists(f));
    let agent = |name: &'static str, enabled: bool, files: Vec<(String, bool)>| AgentMap {
        name,
        enabled,
        files,
        // Check messages name the agent they are about.
        issues: setup
            .iter()
            .filter(|f| f.level != Level::Ok && f.message.contains(name))
            .cloned()
            .collect(),
    };
    let agents = vec![
        agent(
            "Claude",
            cfg.agents.claude,
            [
                Some(exists("CLAUDE.md")),
                optional("CLAUDE.local.md"),
                Some(exists("AGENTS.md")),
                Some(exists(".claude/settings.json")),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        agent(
            "Codex",
            cfg.agents.codex,
            [
                optional("AGENTS.override.md"),
                Some(exists("AGENTS.md")),
                Some(exists(".codex/config.toml")),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        agent(
            "Gemini",
            cfg.agents.gemini,
            [
                Some(exists(".gemini/settings.json")),
                Some(exists("AGENTS.md")),
                optional("GEMINI.md"),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
    ];
    let enforced = cfg
        .paths
        .protected
        .iter()
        .map(|p| ("protected", p.clone()))
        .chain(
            cfg.paths
                .create_only
                .iter()
                .map(|p| ("create-only", p.clone())),
        )
        .chain(cfg.commands.blocked.iter().map(|c| ("blocked", c.clone())))
        .collect();
    let status = status(&setup, &health, &events, now());
    Ok(Snapshot {
        name: cfg.project.name,
        setup,
        health,
        agents,
        advisory: cfg.rules.advisory,
        enforced,
        events,
        status,
    })
}

pub enum Promote {
    Protect(String),
    Block(String),
}

/// Turns something advisory into a hook-enforced rule: adds it to manny.toml, then syncs.
pub fn promote(root: &Path, p: &Promote) -> Result<String> {
    let (table, key, value) = match p {
        Promote::Protect(path) => ("paths", "protected", path),
        Promote::Block(cmd) => ("commands", "blocked", cmd),
    };
    let value = value.trim().to_string();
    anyhow::ensure!(!value.is_empty(), "nothing to promote");
    config::add_to_lists(root, &[(table, key, std::slice::from_ref(&value))])?;
    sync::sync(root, false)?;
    Ok(format!(
        "{value} is now enforced ({key}) and the agent files are synced"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn project() -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("manny-app-test-{}-{}", std::process::id(), now()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        manny_core::sync::init(&d, "rust-cli").unwrap();
        d
    }

    fn finding(level: Level) -> Finding {
        Finding {
            level,
            message: "m".into(),
        }
    }

    #[test]
    fn status_colors() {
        let t = 1_000_000;
        assert_eq!(status(&[finding(Level::Ok)], &[], &[], t), Level::Ok);
        assert_eq!(status(&[finding(Level::Warn)], &[], &[], t), Level::Warn);
        assert_eq!(
            status(&[finding(Level::Error), finding(Level::Warn)], &[], &[], t),
            Level::Error
        );
        let recent = json!({"decision": "block", "ts": t - 60});
        let old = json!({"decision": "block", "ts": t - 3600});
        assert_eq!(status(&[], &[], &[recent], t), Level::Warn);
        assert_eq!(status(&[], &[], &[old], t), Level::Ok);
        let watched = json!({"decision": "violation", "ts": t - 5});
        assert_eq!(status(&[], &[], &[watched], t), Level::Warn);
    }

    #[test]
    fn snapshot_maps_agents_and_rules() {
        let d = project();
        let s = snapshot(&d).unwrap();
        assert_eq!(
            s.agents.iter().map(|a| a.name).collect::<Vec<_>>(),
            ["Claude", "Codex", "Gemini"]
        );
        assert!(s
            .agents
            .iter()
            .all(|a| a.files.iter().all(|(_, exists)| *exists)));
        assert!(s
            .enforced
            .contains(&("blocked", "git push --force".to_string())));
        assert!(!s.advisory.is_empty());
    }

    #[test]
    fn promote_enforces_and_syncs() {
        let d = project();
        promote(&d, &Promote::Block("terraform destroy".into())).unwrap();
        promote(&d, &Promote::Protect("infra/**".into())).unwrap();
        let s = snapshot(&d).unwrap();
        assert!(s
            .enforced
            .contains(&("blocked", "terraform destroy".to_string())));
        assert!(std::fs::read_to_string(d.join("AGENTS.md"))
            .unwrap()
            .contains("`infra/**`"));
        assert!(!s
            .setup
            .iter()
            .any(|f| f.message.contains("changed since the last sync")));
        let before = std::fs::read_to_string(d.join("manny.toml")).unwrap();
        assert!(
            promote(&d, &Promote::Protect("src/[".into())).is_err(),
            "bad glob refused"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("manny.toml")).unwrap(),
            before,
            "file restored"
        );
    }
}
