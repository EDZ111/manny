//! What the dashboard (manny-app) and the static `manny ui --export` report show.

use crate::check::{self, Finding, Level};
use crate::health::{self, PackResult};
use crate::{config, events, sync};
use anyhow::Result;
use base64::Engine;
use serde_json::Value;
use std::fmt::Write;
use std::path::Path;

#[derive(serde::Serialize)]
pub struct AgentMap {
    pub name: &'static str,
    pub enabled: bool,
    /// Files the agent reads, in load order, and whether each exists.
    pub files: Vec<(String, bool)>,
    pub issues: Vec<Finding>,
}

#[derive(serde::Serialize)]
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

pub const CSS: &str = include_str!("../../../assets/dashboard.css");
const MASCOT: &[u8] = include_bytes!("../../../assets/mascot-128.png");

pub fn mascot_data_url() -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(MASCOT)
    )
}

pub fn level_class(level: Level) -> &'static str {
    match level {
        Level::Ok => "ok",
        Level::Warn => "warn",
        Level::Error => "error",
    }
}

pub fn status_text(level: Level) -> &'static str {
    match level {
        Level::Ok => "All clear",
        Level::Warn => "Needs attention",
        Level::Error => "Out of alignment",
    }
}

pub fn score_class(score: u32) -> &'static str {
    match score {
        100 => "ok",
        60..100 => "warn",
        _ => "error",
    }
}

pub fn ago(ts: u64) -> String {
    let s = now().saturating_sub(ts);
    match s {
        0..60 => format!("{s}s ago"),
        60..3600 => format!("{}m ago", s / 60),
        3600..86400 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

/// "2026-12-20 09:28 UTC", for the static report where "5m ago" would go stale.
pub fn utc(ts: u64) -> String {
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let (days, secs) = ((ts / 86400) as i64 + 719_468, ts % 86400);
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60
    )
}

/// HTML-escapes text. Event targets come from agents, so everything shown goes through this.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// A self-contained HTML report (inline CSS and mascot, no scripts) of the same data as the app.
pub fn html(root: &Path, s: &Snapshot) -> String {
    let mut o = String::new();
    let li = |o: &mut String, level: Level, body: String| {
        let _ = write!(
            o,
            r#"<li class="{c}"><span class="dot"></span><span class="sr-only">{c}:</span><div>{body}</div></li>"#,
            c = level_class(level)
        );
    };
    let _ = write!(
        o,
        r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>manny report: {name}</title><style>{CSS}
body{{padding-bottom:24px}} section h2.section{{margin:0 0 8px}}</style></head><body>
<header><img class="mascot" src="{mascot}" alt="manny the chef manatee"><div class="title"><h1>{name}</h1><p class="path">{path} · report generated {ts}</p></div><span class="badge {cls}">{status}</span></header><main>"#,
        name = esc(&s.name),
        mascot = mascot_data_url(),
        path = esc(&root.display().to_string()),
        ts = utc(now()),
        cls = level_class(s.status),
        status = status_text(s.status),
    );

    o.push_str(r#"<h2 class="section">Health &amp; Readiness</h2><section class="grid">"#);
    for p in &s.health {
        let _ = write!(
            o,
            r#"<div class="card"><div class="card-head"><h2>{}</h2><span class="score {}">{}</span></div><p class="muted">pack {}</p><ul class="checks">"#,
            esc(&p.pack),
            score_class(p.score()),
            p.score(),
            esc(&p.version)
        );
        for r in &p.results {
            let source = if r.level == Level::Error {
                format!(r#"<div class="source">source: {}</div>"#, esc(&r.source))
            } else {
                String::new()
            };
            li(
                &mut o,
                r.level,
                format!(
                    r#"<div class="check-id">{}</div><div class="check-msg">{}</div>{source}"#,
                    esc(&r.id),
                    esc(&r.message)
                ),
            );
        }
        o.push_str("</ul></div>");
    }
    o.push_str(r#"</section><section class="card"><h2>Setup readiness</h2><ul class="checks">"#);
    for f in &s.setup {
        li(
            &mut o,
            f.level,
            format!(r#"<div class="check-msg">{}</div>"#, esc(&f.message)),
        );
    }

    o.push_str(
        r#"</ul></section><h2 class="section">Rule &amp; Config Map</h2><section class="grid">"#,
    );
    for a in &s.agents {
        let _ = write!(
            o,
            r#"<div class="card{}"><div class="card-head"><h2>{}</h2>{}</div><p class="muted">Loads, in order:</p><ol class="files">"#,
            if a.enabled { "" } else { " disabled" },
            a.name,
            if a.enabled {
                ""
            } else {
                r#"<span class="muted">disabled</span>"#
            }
        );
        for (file, exists) in &a.files {
            let _ = write!(
                o,
                r#"<li class="{}"><code>{}</code>{}</li>"#,
                if *exists { "ok" } else { "error" },
                esc(file),
                if *exists {
                    ""
                } else {
                    r#"<span class="muted"> missing</span>"#
                }
            );
        }
        o.push_str("</ol>");
        for f in &a.issues {
            let _ = write!(
                o,
                r#"<div class="issue {}">{}</div>"#,
                level_class(f.level),
                esc(&f.message)
            );
        }
        o.push_str("</div>");
    }
    o.push_str(
        r#"</section><section class="card"><h2>Rules</h2><h3>Advisory</h3><div class="chips">"#,
    );
    for r in &s.advisory {
        let _ = write!(o, r#"<span class="chip warn">{}</span>"#, esc(r));
    }
    o.push_str(r#"</div><h3>Enforced</h3><div class="chips">"#);
    for (kind, value) in &s.enforced {
        let _ = write!(
            o,
            r#"<span class="chip ok"><b>{kind}</b> {}</span>"#,
            esc(value)
        );
    }

    o.push_str(
        r#"</div></section><h2 class="section">Violation Timeline</h2><section class="card">"#,
    );
    if s.events.is_empty() {
        o.push_str(r#"<p class="muted">No events yet.</p>"#);
    } else {
        o.push_str(r#"<table class="timeline"><thead><tr><th>When</th><th>Agent</th><th>Tool</th><th>Target</th><th>Decision</th></tr></thead><tbody>"#);
        for e in &s.events {
            let f = |k: &str| esc(e[k].as_str().unwrap_or(""));
            let (kind, decision) = (f("kind"), f("decision"));
            let blocked = is_block(&decision);
            let _ = write!(
                o,
                r#"<tr class="{}"><td class="muted">{}</td><td>{}</td><td><code>{}</code></td><td><code>{}</code></td><td><span class="chip{}">{decision}</span></td></tr>"#,
                if blocked { "blocked" } else { "" },
                utc(e["ts"].as_u64().unwrap_or(0)),
                if kind == "hook" { f("agent") } else { kind },
                f("tool"),
                if e["kind"] == "verify" {
                    "end-of-turn gate".to_string()
                } else {
                    f("target")
                },
                if blocked { " error" } else { "" },
            );
        }
        o.push_str("</tbody></table>");
    }
    o.push_str("</section></main></body></html>\n");
    o
}

const PROJECTS_FILE: &str = "projects.json";

/// Explorer state: projects added by hand, and ones removed (so the event log doesn't bring them back).
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct SavedProjects {
    added: Vec<std::path::PathBuf>,
    hidden: Vec<std::path::PathBuf>,
}

fn saved_projects() -> SavedProjects {
    events::manny_home()
        .and_then(|d| std::fs::read_to_string(d.join(PROJECTS_FILE)).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_projects(saved: &SavedProjects) -> Result<()> {
    let home =
        events::manny_home().ok_or_else(|| anyhow::anyhow!("cannot find the home directory"))?;
    std::fs::create_dir_all(&home)?;
    std::fs::write(
        home.join(PROJECTS_FILE),
        serde_json::to_string_pretty(saved)?,
    )?;
    Ok(())
}

/// Adds the manny project containing `dir` to the explorer and returns its root.
pub fn add_project(dir: &Path) -> Result<std::path::PathBuf> {
    let dir = dir.canonicalize()?;
    let root = config::find_root(&dir).ok_or_else(|| {
        anyhow::anyhow!(
            "{} has no manny.toml (here or above). Run `manny init` there first.",
            dir.display()
        )
    })?;
    let mut saved = saved_projects();
    saved.hidden.retain(|p| p != &root);
    if !saved.added.contains(&root) {
        saved.added.push(root.clone());
    }
    save_projects(&saved)?;
    Ok(root)
}

/// Removes a project from the explorer (its files are untouched).
pub fn remove_project(root: &Path) -> Result<()> {
    let mut saved = saved_projects();
    saved.added.retain(|p| p != root);
    if !saved.hidden.iter().any(|p| p == root) {
        saved.hidden.push(root.to_path_buf());
    }
    save_projects(&saved)
}

/// Projects for the explorer: added in the app, seen in the event log (unless removed), and `current`.
/// Only folders that still hold a manny.toml, sorted by name.
pub fn projects(current: &Path) -> Vec<std::path::PathBuf> {
    let saved = saved_projects();
    let mut out: Vec<std::path::PathBuf> = vec![];
    for p in saved
        .added
        .into_iter()
        .chain(
            events::projects()
                .into_iter()
                .filter(|p| !saved.hidden.contains(p)),
        )
        .chain([current.to_path_buf()])
    {
        if p.join(config::FILE).is_file() && !out.contains(&p) {
            out.push(p);
        }
    }
    let name = |p: &std::path::PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    out.sort_by(|a, b| name(a).cmp(&name(b)).then(a.cmp(b)));
    out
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
        // Tests run in parallel, so each needs its own directory.
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("manny-dash-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        crate::sync::init(&d, "rust-cli").unwrap();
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
    fn utc_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(utc(1_797_755_330), "2026-12-20 08:28 UTC");
    }

    #[test]
    fn html_report_is_static_and_escapes_agent_input() {
        let d = project();
        let mut s = snapshot(&d).unwrap();
        s.events.push(json!({"kind": "hook", "agent": "claude", "tool": "Bash", "target": "<script>alert(1)</script>", "decision": "block", "ts": now()}));
        let h = html(&d, &s);
        assert!(h.starts_with("<!DOCTYPE html>"));
        assert!(!h.contains("<script"), "no scripts, agent text escaped");
        assert!(h.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(h.contains("data:image/png;base64,"));
        assert!(h.contains("git push --force") && h.contains("Health &amp; Readiness"));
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
