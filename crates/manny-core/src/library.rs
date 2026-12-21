//! The user's template library (~/.manny/templates/<name>.toml) and one-click project creation.

use crate::config::{self, Config, GlobalImport};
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

pub const BRIEF: &str = "docs/PROJECT.md";

const BRIEF_STUB: &str = "# Project brief

<!-- Agents read this first (AGENTS.md points here). Write it yourself, import an existing
     document, or let `Brainstorm` help. Plain language beats detail. -->

## What are we building?

## Who is it for?

## Goals

## Non-goals

## Constraints

Tech stack, hosting, budget, deadlines, compliance.
";

/// The files a manny project needs. Never touches an existing file, except to add the secret-file
/// lines to .gitignore. A README is only added to an empty folder.
fn scaffold(root: &Path, was_empty: bool, name: &str, brief_rel: &str) -> Result<()> {
    let brief = root.join(brief_rel);
    if !brief.exists() {
        std::fs::create_dir_all(brief.parent().expect("a file path has a folder"))?;
        std::fs::write(&brief, BRIEF_STUB)?;
    }
    let gitignore = root.join(".gitignore");
    let current = std::fs::read_to_string(&gitignore).unwrap_or_default();
    let missing: Vec<&str> = [".env", ".env.*", "!.env.example"]
        .into_iter()
        .filter(|l| !current.lines().any(|c| c.trim() == *l))
        .collect();
    if !missing.is_empty() {
        let sep = if current.is_empty() || current.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        let block = format!("{sep}# Secrets (added by manny)\n{}\n", missing.join("\n"));
        std::fs::write(&gitignore, current + &block)?;
    }
    if was_empty {
        std::fs::write(
            root.join("README.md"),
            format!("# {name}\n\nSee [docs/PROJECT.md]({BRIEF}).\n"),
        )?;
    }
    Ok(())
}

fn is_empty_dir(dir: &Path) -> Result<bool> {
    // A fresh `git init` (or only dotfiles like .DS_Store) still counts as empty.
    Ok(std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .all(|e| e.file_name().to_string_lossy().starts_with('.')))
}

/// Creates a manny project from a template, scaffolds what it needs, records which global
/// settings it imports (None: all), syncs every agent file and adds it to the explorer.
/// Returns the project root.
pub fn create_project(
    target: Target,
    template: &str,
    import: Option<&GlobalImport>,
) -> Result<PathBuf> {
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
            match config::find_root(&dir) {
                // Already a manny project: just open it.
                Some(found) if found == dir && dir.join(crate::sync::LOCK_FILE).exists() => {
                    return crate::dashboard::add_project(&dir);
                }
                // manny.toml but never synced (e.g. an earlier setup stopped): finish the setup.
                Some(found) if found == dir => {}
                Some(found) => bail!(
                    "{} is inside the manny project {}; open that one instead",
                    dir.display(),
                    found.display()
                ),
                None => {}
            }
            dir
        }
    };
    let was_empty = is_empty_dir(&root)?;
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let toml_path = root.join(config::FILE);
    let fresh = !toml_path.exists();
    if fresh {
        let mut doc: toml_edit::DocumentMut = crate::sync::template(&root, template)?.parse()?;
        if doc.get("project").and_then(|p| p.get("brief")).is_none() {
            // Many projects keep their brief at the root; use it rather than a blank template.
            let brief = if !root.join(BRIEF).exists() && root.join("PROJECT.md").is_file() {
                "PROJECT.md"
            } else {
                BRIEF
            };
            doc["project"]["brief"] = toml_edit::value(brief);
        }
        if let Some(pick) = import {
            let table: toml_edit::DocumentMut =
                toml::to_string(&std::collections::BTreeMap::from([("global", pick)]))?.parse()?;
            doc["global"] = table["global"].clone();
        }
        std::fs::write(&toml_path, doc.to_string())?;
    }
    // Checked before anything else is written, so a refusal leaves the folder as it was.
    if let Err(e) = adopt_instructions(&root) {
        if fresh {
            let _ = std::fs::remove_file(&toml_path);
        }
        return Err(e);
    }
    let brief = read_brief(&root)?.0;
    scaffold(&root, was_empty, &name, &brief)?;
    crate::sync::sync(&root, false)?;
    crate::dashboard::add_project(&root)
}

/// Instruction files a project already has; their content is kept when manny takes them over.
const INSTRUCTION_FILES: &[&str] = &["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
const ADOPTED_DIR: &str = "docs/agents";

/// Moves the project's own AGENTS.md / CLAUDE.md / GEMINI.md into docs/agents/ and adds a rule
/// that imports them (`@path` is Claude's import syntax; other agents read it as a pointer), so
/// manny can generate those files without losing any instruction. Refuses, changing nothing,
/// if other agent config files (e.g. .claude/settings.json) exist, since merging those is not
/// automatic.
fn adopt_instructions(root: &Path) -> Result<()> {
    let (md, other): (Vec<String>, Vec<String>) = crate::sync::unmanaged(root)?
        .into_iter()
        .partition(|p| INSTRUCTION_FILES.contains(&p.as_str()));
    if !other.is_empty() {
        bail!(
            "{} already exist and manny would replace them. Move them aside (keep what you need), then try again.",
            other.join(", ")
        );
    }
    let mut kept: Vec<String> = Vec::new();
    let mut rules = Vec::new();
    for f in &md {
        let src = root.join(f);
        let text = std::fs::read_to_string(&src).with_context(|| format!("cannot read {f}"))?;
        let dest = format!("{ADOPTED_DIR}/{f}");
        // Skip empty files, pure `@AGENTS.md` pointers and copies of one already kept.
        let trivial = text.trim().is_empty() || text.trim() == "@AGENTS.md";
        if !trivial && !kept.contains(&text) {
            if root.join(&dest).exists() {
                bail!("{dest} already exists; move it, then try again");
            }
            std::fs::create_dir_all(root.join(ADOPTED_DIR))?;
            std::fs::write(root.join(&dest), &text)?;
            rules.push(format!(
                "Follow this project's earlier agent instructions: @{dest}"
            ));
            kept.push(text);
        }
        std::fs::remove_file(&src)?;
    }
    if !rules.is_empty() {
        config::add_to_lists(root, &[("rules", "advisory", &rules)])?;
    }
    Ok(())
}

/// The project's brief: its path relative to the root (from [project] brief, else docs/PROJECT.md)
/// and its text ("" if missing).
pub fn read_brief(root: &Path) -> Result<(String, String)> {
    let (cfg, _) = config::load(root)?;
    let rel = if cfg.project.brief.is_empty() {
        BRIEF.to_string()
    } else {
        cfg.project.brief
    };
    let text = std::fs::read_to_string(root.join(&rel)).unwrap_or_default();
    Ok((rel, text))
}

/// Writes the brief. If manny.toml doesn't name one yet, records docs/PROJECT.md and syncs so
/// AGENTS.md points agents to it.
pub fn save_brief(root: &Path, text: &str) -> Result<String> {
    let (cfg, _) = config::load(root)?;
    let rel = if cfg.project.brief.is_empty() {
        BRIEF.to_string()
    } else {
        cfg.project.brief.clone()
    };
    // The path comes from manny.toml; keep it inside the project.
    if Path::new(&rel).is_absolute() || rel.split(['/', '\\']).any(|c| c == "..") {
        bail!("[project] brief must be a path inside the project");
    }
    let path = root.join(&rel);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, text)?;
    if cfg.project.brief.is_empty() {
        let toml_path = root.join(config::FILE);
        let mut doc: toml_edit::DocumentMut = std::fs::read_to_string(&toml_path)?.parse()?;
        doc["project"]["brief"] = toml_edit::value(BRIEF);
        std::fs::write(&toml_path, doc.to_string())?;
        crate::sync::sync(root, false)?;
    }
    Ok(rel)
}
