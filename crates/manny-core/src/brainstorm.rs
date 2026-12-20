//! Brainstorming a project with the user's own LLM, compiled into ARCHITECTURE.md plus rules
//! merged into manny.toml. `manny brainstorm` runs a fixed interview; the app runs a free chat
//! whose proposal also carries diagrams: a floorplan blueprint of the system and a Mermaid
//! diagram of the database.
//!
//! CLIs run through [`Llm`], in an empty folder: the agent sees only the prompt and writes
//! nothing. manny writes the files, and only what the user accepted.

use crate::config;
use crate::llm::Llm;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

pub const ARCHITECTURE_FILE: &str = "ARCHITECTURE.md";
/// floorplan blueprint sources (committed). floorplan's own output folder ignores itself in git.
pub const PLAN_FILE: &str = "docs/diagrams/plan.json";
pub const ARCH_JSON_FILE: &str = "docs/diagrams/architecture.json";
pub const DATABASE_FILE: &str = "docs/diagrams/database.mmd";
pub const MAP_FILE: &str = "floorplan/index.html";

const BLUEPRINT_DOC: &str = include_str!("../../../vendor/floorplan/references/blueprint.md");
const SCHEMA_DOC: &str = include_str!("../../../vendor/floorplan/references/schema.md");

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

/// What the LLM proposes. The app sends back only what the user accepted: empty lists, an empty
/// `database` and null `plan`/`architecture` are skipped by [`apply`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub architecture_md: String,
    pub advisory: Vec<String>,
    pub protected: Vec<String>,
    pub create_only: Vec<String>,
    pub blocked: Vec<String>,
    pub verify: Vec<String>,
    /// floorplan plan.json: planned files, endpoints and screens.
    pub plan: Value,
    /// floorplan architecture.json: parts and outside services.
    pub architecture: Value,
    /// Mermaid erDiagram of the saved data.
    pub database: String,
}

const RULE_FIELDS: &str = "  \"architecture_md\": \"Markdown with sections: Overview, Architecture, Data, Security, Non-goals, Open questions\",
  \"advisory\": [\"short, specific rules for agents, each with its reason\"],
  \"protected\": [\"glob paths agents must never edit, e.g. secrets or generated code\"],
  \"create_only\": [\"glob paths where agents may add files but not change existing ones, e.g. migrations/**\"],
  \"blocked\": [\"shell commands agents must never run, e.g. destructive database resets\"],
  \"verify\": [\"commands that must pass before a task is done\"]";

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
         Reply with only a JSON object, no prose:\n{{\n{RULE_FIELDS}\n}}\n\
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
    config::add_to_lists(root, &additions)?;
    std::fs::write(root.join(ARCHITECTURE_FILE), &plan.architecture_md)?;
    let mut wrote = vec![config::FILE.to_string(), ARCHITECTURE_FILE.to_string()];
    wrote.extend(write_diagrams(root, plan)?);
    Ok(wrote)
}

fn write_file(root: &Path, rel: &str, text: &str) -> Result<()> {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("a file under the root"))?;
    std::fs::write(&path, text).with_context(|| format!("cannot write {rel}"))
}

/// Writes the blueprint (only when both halves are there) and the database diagram.
fn write_diagrams(root: &Path, plan: &Plan) -> Result<Vec<String>> {
    let mut wrote = vec![];
    if plan.plan.is_object() && plan.architecture.is_object() {
        write_file(
            root,
            PLAN_FILE,
            &(serde_json::to_string_pretty(&plan.plan)? + "\n"),
        )?;
        let arch = serde_json::to_string_pretty(&plan.architecture)? + "\n";
        write_file(root, ARCH_JSON_FILE, &arch)?;
        wrote.extend([PLAN_FILE.to_string(), ARCH_JSON_FILE.to_string()]);
    }
    if !plan.database.trim().is_empty() {
        write_file(
            root,
            DATABASE_FILE,
            &(plan.database.trim().to_string() + "\n"),
        )?;
        wrote.push(DATABASE_FILE.to_string());
    }
    Ok(wrote)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Msg {
    /// "user" or "assistant".
    pub role: String,
    pub text: String,
}

fn context(root: &Path, history: &[Msg]) -> String {
    let brief = crate::library::read_brief(root)
        .map(|(_, t)| t)
        .unwrap_or_default();
    let mut s = format!(
        "## Project brief\n\n{}\n\n## Brainstorm so far\n",
        brief.trim()
    );
    for m in history {
        let who = if m.role == "user" { "User" } else { "You" };
        let _ = write!(s, "\n### {who}\n\n{}\n", m.text.trim());
    }
    s
}

/// The LLM's next reply in the app's brainstorm chat.
// shortcut: the whole transcript is resent each turn (stateless, works with every LLM); move to
// CLI session resume if brainstorms grow past a few dozen turns.
pub fn chat(root: &Path, llm: &Llm, history: &[Msg]) -> Result<String> {
    if history.last().map(|m| m.role.as_str()) != Some("user") {
        bail!("the last message must be the user's");
    }
    let prompt = format!(
        "You are a software architect helping a solo builder plan a project that AI coding agents will build. \
         Ask sharp questions, point out risks and simpler options, and cover the system, the data and security. \
         Keep replies under 250 words, in plain language, without code.\n\n{}\n\n\
         Reply to the user's last message.",
        context(root, history)
    );
    Ok(llm.ask(&prompt)?.trim().to_string())
}

/// Turns the brief and the chat into a proposal, diagrams included.
pub fn propose(root: &Path, llm: &Llm, history: &[Msg]) -> Result<Plan> {
    let ctx = context(root, history);
    // The search query is the brief plus the chat; long queries just add weak terms to BM25.
    let refs = crate::kb::references(&ctx.chars().take(4000).collect::<String>(), 6);
    let prompt = format!(
        "You are a software architect. Turn the project brief and brainstorm below into decisions. \
         Decisions made in the brainstorm win over the brief. Where something is open, pick a sensible default \
         and say so under \"Open questions\" and in plan.assumptions.\n\n{}\n\n\
         Reply with only a JSON object, no prose:\n{{\n{RULE_FIELDS},\n\
         \x20 \"plan\": {{ a floorplan blueprint plan.json with \"source\": \"docs/PROJECT.md\" (reference below) }},\n\
         \x20 \"architecture\": {{ the matching floorplan architecture.json (reference below) }},\n\
         \x20 \"database\": \"a Mermaid erDiagram of the saved data, starting with 'erDiagram'; empty if nothing is saved\"\n}}\n\
         Use plain language, no CRITICAL/MUST emphasis.\n\n\
         {refs}\n\n# floorplan blueprint reference\n\n{BLUEPRINT_DOC}\n\n# floorplan architecture.json reference\n\n{SCHEMA_DOC}",
        ctx
    );
    llm.ask_json(&prompt)
}

/// Draws the blueprint into floorplan/index.html with the floorplan engine in `engine` (its
/// scripts/ and assets/). Needs Node 18+. On failure the error carries floorplan's report.
pub fn draw(root: &Path, engine: &Path) -> Result<()> {
    if !root.join(PLAN_FILE).is_file() || !root.join(ARCH_JSON_FILE).is_file() {
        bail!("no blueprint yet: brainstorm, then accept a proposal with diagrams");
    }
    let run = |script: &str, args: &[&str]| -> Result<()> {
        let out = Command::new("node")
            .arg(engine.join("scripts").join(script))
            .arg(root)
            .args(args)
            .current_dir(root)
            .output()
            .context("cannot run `node`: install Node.js 18 or newer to draw diagrams")?;
        if !out.status.success() {
            bail!(
                "floorplan's {script} rejected the blueprint:\n{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Ok(())
    };
    run("plan.mjs", &["--plan", PLAN_FILE])?;
    run("build.mjs", &["--arch", ARCH_JSON_FILE])
}

/// Sends floorplan's report back to the LLM, writes its corrected blueprint and draws again.
pub fn repair(root: &Path, engine: &Path, llm: &Llm, report: &str) -> Result<()> {
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap_or_default();
    let prompt = format!(
        "floorplan rejected this blueprint. Fix every problem in its report and change nothing else. \
         Reply with only a JSON object, no prose: {{\"plan\": {{...}}, \"architecture\": {{...}}}}\n\n\
         # floorplan's report\n\n{report}\n\n# plan.json\n\n{}\n\n# architecture.json\n\n{}\n\n\
         # floorplan blueprint reference\n\n{BLUEPRINT_DOC}\n\n# floorplan architecture.json reference\n\n{SCHEMA_DOC}",
        read(PLAN_FILE),
        read(ARCH_JSON_FILE)
    );
    let fix: Plan = llm.ask_json(&prompt)?;
    if !fix.plan.is_object() || !fix.architecture.is_object() {
        bail!("the LLM's fix has no plan or architecture");
    }
    write_diagrams(root, &fix)?;
    draw(root, engine)
}
