//! Versioned best-practice packs and `manny health`: Tier 1 deterministic checks, Tier 2 via the user's LLM.

use crate::check::{gitignored, Level};
use crate::config::{self, Config};
use crate::events::manny_home;
use crate::llm::Llm;
use crate::policy::Policy;
use crate::verify::find_secret;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub name: String,
    /// The agent this pack is about; packs without one apply to every project.
    pub agent: Option<String>,
    /// A date (YYYY-MM-DD), so newer packs sort later.
    pub version: String,
    #[serde(default)]
    pub guidance: Vec<String>,
    #[serde(default)]
    pub check: Vec<PackCheck>,
}

#[derive(Debug, Deserialize)]
pub struct PackCheck {
    pub id: String,
    pub message: String,
    pub source: String,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    MaxBytes {
        file: String,
        max: u64,
    },
    MaxLines {
        file: String,
        max: usize,
    },
    /// Patterns that must not appear in a generated file.
    ForbidText {
        file: String,
        patterns: Vec<String>,
        #[serde(default)]
        case_sensitive: bool,
    },
    /// Patterns that must not appear in [rules] advisory.
    AdvisoryText {
        patterns: Vec<String>,
        #[serde(default)]
        case_sensitive: bool,
    },
    RequireVerify,
    RequireProtected {
        paths: Vec<String>,
    },
    RequireBlocked {
        commands: Vec<String>,
    },
    Gitignored {
        paths: Vec<String>,
    },
    NoSecrets {
        files: Vec<String>,
    },
    /// A check kind from a newer pack than this manny understands.
    #[serde(other)]
    Unknown,
}

/// The name the architecture model's drift findings are listed under in [`health`].
pub const ARCHITECTURE: &str = "architecture";

pub const PACK_NAMES: &[&str] = &["anthropic", "codex", "gemini", "security"];

const BUILTIN: &[&str] = &[
    include_str!("../../../packs/anthropic.toml"),
    include_str!("../../../packs/codex.toml"),
    include_str!("../../../packs/gemini.toml"),
    include_str!("../../../packs/security.toml"),
];

fn packs_dir() -> Option<PathBuf> {
    manny_home().map(|h| h.join("packs"))
}

/// Built-in packs, each replaced by a newer copy from `manny update` when one exists.
pub fn load_packs() -> Result<Vec<Pack>> {
    load_packs_from(packs_dir().as_deref())
}

pub fn load_packs_from(dir: Option<&Path>) -> Result<Vec<Pack>> {
    let mut packs = Vec::new();
    for raw in BUILTIN {
        let builtin: Pack = toml::from_str(raw).context("built-in pack is invalid")?;
        let updated = dir
            .and_then(|d| std::fs::read_to_string(d.join(format!("{}.toml", builtin.name))).ok())
            .and_then(|s| toml::from_str::<Pack>(&s).ok())
            .filter(|p| p.version > builtin.version);
        packs.push(updated.unwrap_or(builtin));
    }
    Ok(packs)
}

/// Downloads the latest packs and keeps each one that parses and is newer than what's installed.
/// Returns (name, version, whether it changed).
pub fn update(base_url: &str) -> Result<Vec<(String, String, bool)>> {
    if !base_url.starts_with("https://") {
        bail!("pack URL must use https: {base_url}");
    }
    let dir = packs_dir().context("cannot find the home directory")?;
    std::fs::create_dir_all(&dir)?;
    let current = load_packs()?;
    let mut out = Vec::new();
    for name in PACK_NAMES {
        let url = format!("{}/{name}.toml", base_url.trim_end_matches('/'));
        let body = ureq::get(&url)
            .call()
            .with_context(|| format!("cannot fetch {url}"))?
            .body_mut()
            .read_to_string()?;
        // Packs are data only: parsing is the whole validation, and nothing in them runs.
        let pack: Pack =
            toml::from_str(&body).with_context(|| format!("{url} is not a valid pack"))?;
        if pack.name != *name {
            bail!("{url} contains pack `{}`, expected `{name}`", pack.name);
        }
        let installed = current
            .iter()
            .find(|p| p.name == *name)
            .map(|p| p.version.clone())
            .unwrap_or_default();
        let newer = pack.version > installed;
        if newer {
            std::fs::write(dir.join(format!("{name}.toml")), &body)?;
        }
        out.push((
            name.to_string(),
            if newer { pack.version } else { installed },
            newer,
        ));
    }
    Ok(out)
}

#[derive(Debug, serde::Serialize)]
pub struct CheckResult {
    pub id: String,
    pub level: Level,
    pub message: String,
    pub source: String,
}

#[derive(Debug, serde::Serialize)]
pub struct PackResult {
    pub pack: String,
    pub version: String,
    pub results: Vec<CheckResult>,
}

impl PackResult {
    /// Percentage of checks that passed; skipped checks (Warn) don't count.
    pub fn score(&self) -> u32 {
        let scored: Vec<_> = self
            .results
            .iter()
            .filter(|r| r.level != Level::Warn)
            .collect();
        let passed = scored.iter().filter(|r| r.level == Level::Ok).count();
        if scored.is_empty() {
            100
        } else {
            (passed * 100 / scored.len()) as u32
        }
    }
}

fn contains(haystack: &str, needle: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        haystack.contains(needle)
    } else {
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }
}

/// Returns a failure detail, or `None` when the check passes.
fn run_check(root: &Path, cfg: &Config, policy: &Policy, kind: &Kind) -> Option<String> {
    let read = |f: &str| std::fs::read_to_string(root.join(f)).ok();
    match kind {
        Kind::MaxBytes { file, max } => {
            let len = std::fs::metadata(root.join(file)).ok()?.len();
            (len > *max).then(|| format!("{file} is {len} bytes (max {max})"))
        }
        Kind::MaxLines { file, max } => {
            let n = read(file)?.lines().count();
            (n > *max).then(|| format!("{file} has {n} lines (max {max})"))
        }
        Kind::ForbidText {
            file,
            patterns,
            case_sensitive,
        } => {
            let text = read(file)?;
            let hits: Vec<_> = patterns
                .iter()
                .filter(|p| contains(&text, p, *case_sensitive))
                .collect();
            (!hits.is_empty()).then(|| format!("{file} contains {hits:?}"))
        }
        Kind::AdvisoryText {
            patterns,
            case_sensitive,
        } => {
            let hits: Vec<_> = cfg
                .rules
                .advisory
                .iter()
                .filter(|r| patterns.iter().any(|p| contains(r, p, *case_sensitive)))
                .collect();
            (!hits.is_empty()).then(|| format!("rules: {hits:?}"))
        }
        Kind::RequireVerify => cfg
            .commands
            .verify
            .is_empty()
            .then(|| "[commands] verify is empty".into()),
        Kind::RequireProtected { paths } => {
            let missing: Vec<_> = paths
                .iter()
                .filter(|p| policy.check_edit(p, true).is_none())
                .collect();
            (!missing.is_empty()).then(|| format!("not protected: {missing:?}"))
        }
        Kind::RequireBlocked { commands } => {
            let missing: Vec<_> = commands
                .iter()
                .filter(|c| policy.check_shell(c).is_none())
                .collect();
            (!missing.is_empty()).then(|| format!("not blocked: {missing:?}"))
        }
        Kind::Gitignored { paths } => {
            let missing: Vec<_> = paths
                .iter()
                .filter(|p| gitignored(root, p) != Some(true))
                .collect();
            (!missing.is_empty()).then(|| format!("not gitignored: {missing:?}"))
        }
        Kind::NoSecrets { files } => {
            let hits: Vec<_> = files
                .iter()
                .filter_map(|f| {
                    let text = read(f)?;
                    text.lines()
                        .enumerate()
                        .find_map(|(n, l)| find_secret(l).map(|k| format!("{k} in {f}:{}", n + 1)))
                })
                .collect();
            (!hits.is_empty()).then(|| hits.join(", "))
        }
        Kind::Unknown => None,
    }
}

/// Tier 1: runs every pack that applies to the project's enabled agents. Zero tokens.
pub fn health(root: &Path) -> Result<Vec<PackResult>> {
    let (cfg, _) = config::load(root)?;
    let policy = Policy::new(&cfg)?;
    let enabled = |agent: &str| match agent {
        "claude" => cfg.agents.claude,
        "codex" => cfg.agents.codex,
        "gemini" => cfg.agents.gemini,
        _ => true,
    };
    let mut out = Vec::new();
    for pack in load_packs()? {
        if !pack.agent.as_deref().is_none_or(enabled) {
            continue;
        }
        let results = pack
            .check
            .iter()
            .map(|c| {
                let (level, message) = match (&c.kind, run_check(root, &cfg, &policy, &c.kind)) {
                    (Kind::Unknown, _) => (Level::Warn, "skipped: needs a newer manny".to_string()),
                    (_, Some(detail)) => (Level::Error, format!("{} ({detail})", c.message)),
                    (_, None) => (Level::Ok, c.message.clone()),
                };
                CheckResult {
                    id: c.id.clone(),
                    level,
                    message,
                    source: c.source.clone(),
                }
            })
            .collect();
        out.push(PackResult {
            pack: pack.name,
            version: pack.version,
            results,
        });
    }
    // Not a pack: the project's own architecture model against its code.
    if let Some(drift) = crate::architecture::check(root) {
        let result = |level, message: String| CheckResult {
            id: "drift".into(),
            level,
            message,
            source: crate::architecture::MODEL_FILE.into(),
        };
        out.push(PackResult {
            pack: ARCHITECTURE.into(),
            version: "model.json".into(),
            results: if drift.is_empty() {
                vec![result(
                    Level::Ok,
                    "the architecture model matches the code".into(),
                )]
            } else {
                drift.into_iter().map(|d| result(Level::Error, d)).collect()
            },
        });
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
pub struct DeepFinding {
    pub severity: String,
    pub kind: String,
    pub rule: String,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct DeepReply {
    findings: Vec<DeepFinding>,
}

pub fn deep_prompt(agents_md: &str, packs: &[Pack]) -> String {
    let guidance: String = packs
        .iter()
        .flat_map(|p| {
            p.guidance
                .iter()
                .map(move |g| format!("- ({}) {g}\n", p.name))
        })
        .collect();
    format!(
        "You are auditing AGENTS.md, the instruction file that AI coding agents read in this project.\n\n\
         Provider guidance:\n{guidance}\n\
         Report only real problems of these kinds:\n\
         - contradiction: two rules that cannot both be followed\n\
         - vague: a rule too vague to act on\n\
         - brittle: a rule so narrow or absolute it will misfire\n\
         - missing_example: an easy-to-misread convention with no concrete example\n\n\
         Reply with only a JSON object, no prose:\n\
         {{\"findings\": [{{\"severity\": \"error\" or \"warn\", \"kind\": \"contradiction\" | \"vague\" | \"brittle\" | \"missing_example\", \
         \"rule\": \"the rule text\", \"message\": \"one sentence: what to change\"}}]}}\n\
         Reply {{\"findings\": []}} if there are no problems.\n\n\
         AGENTS.md:\n<<<\n{agents_md}\n>>>\n"
    )
}

/// Tier 2: sends AGENTS.md and the packs' guidance to the user's LLM.
pub fn deep(root: &Path, llm: &Llm) -> Result<Vec<DeepFinding>> {
    let agents_md = std::fs::read_to_string(root.join("AGENTS.md"))
        .context("no AGENTS.md; run `manny sync`")?;
    let reply: DeepReply = llm.ask_json(&deep_prompt(&agents_md, &load_packs()?))?;
    Ok(reply.findings)
}
