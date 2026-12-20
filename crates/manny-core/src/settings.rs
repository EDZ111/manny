//! Global defaults for every project, in ~/.manny/config.toml (or $MANNY_HOME/config.toml).
//! Command-line flags and environment variables override them. API keys are never stored here.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

pub const FILE: &str = "config.toml";
pub const DEFAULT_PACKS_URL: &str = "https://raw.githubusercontent.com/EDZ111/manny/main/packs";

/// Empty string means "not set".
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// claude, codex, gemini or http.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub llm: String,
    /// Model for the http backend.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub llm_model: String,
    /// OpenAI-compatible base URL for the http backend.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub llm_url: String,
    /// Where `manny update` downloads best-practice packs.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub packs_url: String,
}

fn path() -> Option<std::path::PathBuf> {
    crate::events::manny_home().map(|h| h.join(FILE))
}

pub fn load() -> Result<Settings> {
    let Some(path) = path() else {
        return Ok(Settings::default());
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            toml::from_str(&text).with_context(|| format!("{} is not valid", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Validates, trims and writes the settings.
pub fn save(s: &Settings) -> Result<Settings> {
    let s = Settings {
        llm: s.llm.trim().to_lowercase(),
        llm_model: s.llm_model.trim().into(),
        llm_url: s.llm_url.trim().trim_end_matches('/').into(),
        packs_url: s.packs_url.trim().trim_end_matches('/').into(),
    };
    if !s.llm.is_empty() && !crate::llm::NAMES.contains(&s.llm.as_str()) {
        bail!(
            "unknown LLM `{}`; use one of: {}",
            s.llm,
            crate::llm::NAMES.join(", ")
        );
    }
    for (name, url) in [("LLM URL", &s.llm_url), ("packs URL", &s.packs_url)] {
        if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
            bail!("{name} must start with http:// or https://");
        }
    }
    let path = path().context("cannot find the home directory")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, toml::to_string(&s)?)?;
    Ok(s)
}

/// The first non-empty value: environment variable, then the settings file.
pub fn env_or(var: &str, setting: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| (!setting.is_empty()).then(|| setting.to_string()))
}
