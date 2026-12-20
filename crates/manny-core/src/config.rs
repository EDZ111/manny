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

/// Adds values to lists in manny.toml, e.g. `("paths", "protected", &[".env"])`. Skips values
/// already present and keeps comments and formatting. Restores the file if the result won't load.
pub fn add_to_lists(root: &Path, additions: &[(&str, &str, &[String])]) -> Result<()> {
    let path = root.join(FILE);
    let before = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let mut doc: toml_edit::DocumentMut = before.parse().context("invalid manny.toml")?;
    for (table, key, values) in additions {
        let item = &mut doc[table][key];
        if item.is_none() {
            *item = toml_edit::value(toml_edit::Array::new());
        }
        let arr = item
            .as_array_mut()
            .with_context(|| format!("[{table}] {key} in manny.toml is not a list"))?;
        for v in values.iter() {
            if !arr.iter().any(|x| x.as_str() == Some(v.as_str())) {
                arr.push(v.as_str());
            }
        }
    }
    std::fs::write(&path, doc.to_string())?;
    // Policy::new compiles the globs, so a bad pattern is caught here too.
    if let Err(e) = load(root).and_then(|(cfg, _)| crate::policy::Policy::new(&cfg).map(|_| ())) {
        std::fs::write(&path, before)?;
        return Err(e.context("manny.toml was left unchanged"));
    }
    Ok(())
}
