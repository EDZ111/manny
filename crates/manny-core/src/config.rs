use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::Path;

pub const FILE: &str = "manny.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub project: Project,
    #[serde(default)]
    pub agents: Agents,
    #[serde(default)]
    pub rules: Rules,
    #[serde(default)]
    pub paths: Paths,
    #[serde(default)]
    pub commands: Commands,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Agents {
    pub claude: bool,
    pub codex: bool,
    pub gemini: bool,
}

impl Default for Agents {
    fn default() -> Self {
        Agents {
            claude: true,
            codex: true,
            gemini: true,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    pub advisory: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paths {
    pub protected: Vec<String>,
    pub create_only: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Commands {
    pub blocked: Vec<String>,
    pub verify: Vec<String>,
}

/// Returns the parsed config and its raw text (the lock hashes the raw text).
pub fn load(root: &Path) -> Result<(Config, String)> {
    let path = root.join(FILE);
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}; run `manny init` first", path.display()))?;
    let cfg = toml::from_str(&raw).with_context(|| format!("invalid {}", path.display()))?;
    Ok((cfg, raw))
}

/// The nearest directory at or above `start` that holds a manny.toml.
pub fn find_root(start: &Path) -> Option<std::path::PathBuf> {
    start
        .ancestors()
        .find(|d| d.join(FILE).is_file())
        .map(Path::to_path_buf)
}
