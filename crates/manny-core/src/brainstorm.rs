//! `manny brainstorm`: a fixed architecture, database and security interview. The user's LLM
//! compiles the answers into ARCHITECTURE.md plus rules that are merged into manny.toml.

use crate::config;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::path::Path;

pub const ARCHITECTURE_FILE: &str = "ARCHITECTURE.md";

/// (section, question)
pub const QUESTIONS: &[(&str, &str)] = &[
    ("System", "What are you building, and who uses it?"),
    ("System", "Shape: monolith, modular monolith, or services? Where are the module boundaries?"),
    ("System", "Communication: synchronous REST/RPC, events/queues, or both? Where does state live?"),
    ("System", "What is explicitly out of scope (non-goals)?"),
    ("Database", "Main data and access patterns? Relational, document, event-sourced, or local-first, and why?"),
    ("Database", "Multi-tenancy, and how are migrations written and applied? Which directory holds them?"),
    ("Security", "Auth and session model? Where do secrets live?"),
    ("Security", "Where is input validated? Which files or directories must agents never touch?"),
    ("Workflow", "Which commands build, lint and test the project?"),
];

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub architecture_md: String,
    pub advisory: Vec<String>,
    pub protected: Vec<String>,
    pub create_only: Vec<String>,
    pub blocked: Vec<String>,
    pub verify: Vec<String>,
}

pub fn prompt(answers: &[String]) -> String {
    let qa: String = QUESTIONS
        .iter()
        .zip(answers)
        .map(|((section, q), a)| {
            format!(
                "[{section}] {q}\n> {}\n\n",
                if a.trim().is_empty() {
                    "(no answer)"
                } else {
                    a.trim()
                }
            )
        })
        .collect();
    format!(
        "You are a software architect helping set up a new project that AI coding agents will build.\n\
         Turn the interview below into decisions. Where an answer is missing or weak, pick a sensible default \
         and say so in ARCHITECTURE.md under \"Open questions\".\n\n{qa}\
         Reply with only a JSON object, no prose:\n\
         {{\n\
           \"architecture_md\": \"Markdown with sections: Overview, Architecture, Data, Security, Non-goals, Open questions\",\n\
           \"advisory\": [\"short, specific rules for agents, each with its reason\"],\n\
           \"protected\": [\"glob paths agents must never edit, e.g. secrets or generated code\"],\n\
           \"create_only\": [\"glob paths where agents may add files but not change existing ones, e.g. migrations/**\"],\n\
           \"blocked\": [\"shell commands agents must never run, e.g. destructive database resets\"],\n\
           \"verify\": [\"commands that must pass before a task is done\"]\n\
         }}\n\
         Use plain language, no CRITICAL/MUST emphasis. Use only paths and commands that fit the answers.\n"
    )
}

/// Refuses early, before any tokens are spent, if ARCHITECTURE.md already exists.
pub fn preflight(root: &Path, force: bool) -> Result<()> {
    if !force && root.join(ARCHITECTURE_FILE).exists() {
        bail!("{ARCHITECTURE_FILE} already exists; rerun with --force to replace it");
    }
    Ok(())
}

/// Writes ARCHITECTURE.md and adds the plan's rules to manny.toml (created from the default
/// template if missing). Only adds entries, so existing rules, comments and formatting stay.
pub fn apply(root: &Path, plan: &Plan) -> Result<Vec<String>> {
    for g in plan.protected.iter().chain(&plan.create_only) {
        globset::Glob::new(g)
            .with_context(|| format!("the LLM proposed an invalid path glob: {g}"))?;
    }
    if plan.architecture_md.trim().is_empty() {
        bail!("the LLM returned an empty architecture document");
    }
    let cfg_path = root.join(config::FILE);
    if !cfg_path.exists() {
        std::fs::write(&cfg_path, crate::sync::template(root, "default")?)?;
    }
    let mut doc: toml_edit::DocumentMut = std::fs::read_to_string(&cfg_path)?
        .parse()
        .context("invalid manny.toml")?;
    let advisory: Vec<String> = std::iter::once(format!(
        "Read {ARCHITECTURE_FILE} before changing structure, data models or security boundaries."
    ))
    .chain(plan.advisory.iter().cloned())
    .collect();
    let protected: Vec<String> = std::iter::once(ARCHITECTURE_FILE.to_string())
        .chain(plan.protected.iter().cloned())
        .collect();
    let additions: [(&str, &str, &[String]); 5] = [
        ("rules", "advisory", &advisory),
        ("paths", "protected", &protected),
        ("paths", "create_only", &plan.create_only),
        ("commands", "blocked", &plan.blocked),
        ("commands", "verify", &plan.verify),
    ];
    for (table, key, values) in additions {
        let item = &mut doc[table][key];
        if item.is_none() {
            *item = toml_edit::value(toml_edit::Array::new());
        }
        let arr = item
            .as_array_mut()
            .with_context(|| format!("[{table}] {key} in manny.toml is not a list"))?;
        for v in values {
            if !arr.iter().any(|x| x.as_str() == Some(v.as_str())) {
                arr.push(v.as_str());
            }
        }
    }
    std::fs::write(&cfg_path, doc.to_string())?;
    // Fail now, not at the next sync, if the merge produced something manny can't load.
    config::load(root)?;
    std::fs::write(root.join(ARCHITECTURE_FILE), &plan.architecture_md)?;
    Ok(vec![
        config::FILE.to_string(),
        ARCHITECTURE_FILE.to_string(),
    ])
}
