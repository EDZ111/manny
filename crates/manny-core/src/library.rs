//! The user's template library (~/.manny/templates/<name>.toml) and one-click project creation.

use crate::config::{self, Config};
use crate::sync::BUILTIN_TEMPLATES;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

const DIR: &str = "templates";

#[derive(Debug, Serialize)]
pub struct Template {
    pub name: String,
    /// Built-ins ship with manny and are read-only; duplicate one to change it.
    pub builtin: bool,
    pub config: Config,
}

fn dir() -> Option<PathBuf> {
    crate::events::manny_home().map(|h| h.join(DIR))
}

fn is_builtin(name: &str) -> bool {
    BUILTIN_TEMPLATES.iter().any(|(n, _)| *n == name)
}

/// The raw text of a template, built-in first.
pub fn template_text(name: &str) -> Result<Option<String>> {
    if let Some((_, body)) = BUILTIN_TEMPLATES.iter().find(|(n, _)| *n == name) {
        return Ok(Some(body.to_string()));
    }
    if !valid_name(name) {
        return Ok(None);
    }
    let Some(path) = dir().map(|d| d.join(format!("{name}.toml"))) else {
        return Ok(None);
    };
    match std::fs::read_to_string(&path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn parse(name: &str, body: &str) -> Result<Config> {
    let cfg: Config = toml::from_str(&body.replace("{{name}}", "\"\""))
        .with_context(|| format!("template `{name}` is not valid"))?;
    cfg.validate()?;
    Ok(cfg)
}

/// Built-ins, then the user's templates sorted by name. A broken user file is an error, not skipped.
pub fn templates() -> Result<Vec<Template>> {
    let mut out: Vec<Template> = BUILTIN_TEMPLATES
        .iter()
        .map(|(name, body)| {
            Ok(Template {
                name: name.to_string(),
                builtin: true,
                config: parse(name, body)?,
            })
        })
        .collect::<Result<_>>()?;
    let Some(dir) = dir().filter(|d| d.is_dir()) else {
        return Ok(out);
    };
    let mut user = vec![];
    for entry in std::fs::read_dir(&dir)? {
        let path = entry?.path();
        let Some(name) = path
            .file_stem()
            .and_then(|n| n.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if path.extension().and_then(|e| e.to_str()) != Some("toml")
            || !valid_name(&name)
            || is_builtin(&name)
        {
            continue;
        }
        let config = parse(&name, &std::fs::read_to_string(&path)?)?;
        user.push(Template {
            name,
            builtin: false,
            config,
        });
    }
    user.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(user);
    Ok(out)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Saves a user template. The project name is left empty: each new project fills in its own.
pub fn save_template(name: &str, cfg: &Config) -> Result<()> {
    if !valid_name(name) {
        bail!("template names may only use letters, digits, '-' and '_'");
    }
    if is_builtin(name) {
        bail!("`{name}` is a built-in template; save your copy under another name");
    }
    cfg.validate()?;
    crate::policy::Policy::new(cfg).context("a path pattern is not a valid glob")?;
    let mut cfg = cfg.clone();
    cfg.project.name = String::new();
    let dir = dir().context("cannot find the home directory")?;
    std::fs::create_dir_all(&dir)?;
    let text = format!(
        "# manny template `{name}`. New projects get a copy of this as their manny.toml.\n\n{}",
        toml::to_string(&cfg)?
    );
    std::fs::write(dir.join(format!("{name}.toml")), text)?;
    Ok(())
}

pub fn delete_template(name: &str) -> Result<()> {
    if is_builtin(name) {
        bail!("built-in templates cannot be deleted");
    }
    if !valid_name(name) {
        bail!("no template named `{name}`");
    }
    let path = dir()
        .context("cannot find the home directory")?
        .join(format!("{name}.toml"));
    std::fs::remove_file(&path).with_context(|| format!("no template named `{name}`"))
}

/// Where a new project goes: a fresh folder (created, with `git init`) or an existing one.
pub enum Target<'a> {
    New { parent: &'a Path, name: &'a str },
    Existing(&'a Path),
}

/// Creates a manny project from a template, syncs every agent file and adds it to the explorer.
/// Returns the project root.
pub fn create_project(target: Target, template: &str) -> Result<PathBuf> {
    if crate::sync::template_names().iter().all(|t| t != template) {
        bail!("unknown template `{template}`");
    }
    let root = match target {
        Target::New { parent, name } => {
            let name = name.trim();
            if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
                bail!("the project name must be a plain folder name");
            }
            let root = parent
                .canonicalize()
                .with_context(|| format!("{} does not exist", parent.display()))?
                .join(name);
            if root.exists() {
                bail!(
                    "{} already exists; choose another name or pick it as an existing folder",
                    root.display()
                );
            }
            std::fs::create_dir(&root)
                .with_context(|| format!("cannot create {}", root.display()))?;
            // shortcut: no git means no `manny verify` diffing; the project still works, so don't fail.
            let _ = std::process::Command::new("git")
                .arg("init")
                .arg("-q")
                .current_dir(&root)
                .status();
            root
        }
        Target::Existing(dir) => {
            let dir = dir
                .canonicalize()
                .with_context(|| format!("{} does not exist", dir.display()))?;
            if let Some(found) = config::find_root(&dir) {
                bail!(
                    "{} is already inside the manny project {}",
                    dir.display(),
                    found.display()
                );
            }
            dir
        }
    };
    crate::sync::init(&root, template)?;
    crate::dashboard::add_project(&root)
}
