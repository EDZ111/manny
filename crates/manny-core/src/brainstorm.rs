//! Brainstorming a project with the user's own LLM, compiled into ARCHITECTURE.md plus rules
//! merged into manny.toml. `manny brainstorm` runs a fixed interview; the app runs a free chat
//! whose proposal also carries diagrams: an Excalidraw diagram of the system and a Mermaid diagram
//! of the database.
//!
//! CLIs run through [`Llm`], in an empty folder: the agent sees only the prompt and writes
//! nothing. manny writes the files, and only what the user accepted.

use crate::architecture;
use crate::config;
use crate::excalidraw::{self, Graph};
use crate::llm::Llm;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

pub const ARCHITECTURE_FILE: &str = "ARCHITECTURE.md";
/// The planned system (from an applied proposal) and the current one (from an import) are kept
/// apart, so applying a proposal never replaces the map of what exists. The planned system's
/// drawing is rendered from the architecture model ([`architecture::MODEL_FILE`]).
pub const SYSTEM_FILE: &str = "docs/diagrams/system.excalidraw";
pub const DATABASE_FILE: &str = "docs/diagrams/database.mmd";
pub const CURRENT_SYSTEM_FILE: &str = "docs/diagrams/current.excalidraw";
pub const CURRENT_DATABASE_FILE: &str = "docs/diagrams/current-database.mmd";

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
    /// The parts of the system and how they talk, drawn into an Excalidraw file.
    pub system: Graph,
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
    // The planned system becomes the architecture model; its drawing is rendered from it.
    if !plan.system.is_empty() {
        wrote.extend(architecture::replace(root, &plan.system)?);
    }
    wrote.extend(write_database(root, &plan.database, DATABASE_FILE)?);
    Ok(wrote)
}

pub(crate) fn write_file(root: &Path, rel: &str, text: &str) -> Result<()> {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("a file under the root"))?;
    std::fs::write(&path, text).with_context(|| format!("cannot write {rel}"))
}

/// Writes the database diagram, if there is one.
fn write_database(root: &Path, database: &str, db_file: &str) -> Result<Option<String>> {
    if database.trim().is_empty() {
        return Ok(None);
    }
    write_file(root, db_file, &(database.trim().to_string() + "\n"))?;
    Ok(Some(db_file.to_string()))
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
    let mut s = format!("## Project brief\n\n{}\n\n", brief.trim());
    if let Ok(current) = std::fs::read_to_string(root.join(CURRENT_FILE)) {
        let _ = write!(
            s,
            "## Current architecture (imported from the existing code)\n\n{}\n\n",
            current.trim()
        );
    }
    s.push_str("## Brainstorm so far\n");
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
pub fn propose(root: &Path, llm: &Llm, history: &[Msg], choice: Option<&Choice>) -> Result<Plan> {
    let mut ctx = context(root, history);
    if let Some(c) = choice {
        let _ = write!(
            ctx,
            "\n## The option the user chose\n\nDesign this option in full; it wins over anything above.\n\n{}\n",
            serde_json::to_string_pretty(c)?
        );
    }
    // The search query is the brief plus the chat; long queries just add weak terms to BM25.
    let refs = crate::kb::references(&ctx.chars().take(4000).collect::<String>(), 6);
    let prompt = format!(
        "You are a software architect. Turn the project brief and brainstorm below into decisions. \
         Decisions made in the brainstorm win over the brief. Where something is open, pick a sensible default \
         and say so under \"Open questions\".\n\n{}\n\n\
         Reply with only a JSON object, no prose:\n{{\n{RULE_FIELDS},\n\
         \x20 \"system\": the planned system's parts and how they talk, as {SYSTEM_HINT},\n\
         \x20 \"database\": \"a Mermaid erDiagram of the saved data, starting with 'erDiagram'; empty if nothing is saved\"\n}}\n\
         Use plain language, no CRITICAL/MUST emphasis.\n\n\
         {refs}",
        ctx
    );
    llm.ask_json(&prompt)
}

/// How the LLM describes a system diagram ([`Graph`]).
const SYSTEM_HINT: &str = concat!(
    "{\"nodes\": [{\"id\": \"api\", \"label\": \"Orders API\", \"kind\": \"user|client|service|database|queue|storage|external\", \"tech\": \"e.g. Laravel 12\", \"group\": \"e.g. Backend\", \"boundary\": \"e.g. AWS Cloud\", \"description\": \"what it does, one sentence\", \"code\": [\"repo paths that implement it; empty if not built yet\"]}], ",
    "\"edges\": [{\"from\": \"web\", \"to\": \"api\", \"label\": \"REST\"}]}. ",
    "Between 3 and 12 nodes: who uses it, the apps, the services, data stores, queues and outside services. ",
    "Parts that work together share a group (Frontend, Backend, Data, Analytics); a group holds 1 to 6 parts. ",
    "boundary is where a part runs (AWS Cloud, On-premises, User's device); leave group and boundary empty for users and outside services. ",
    "Labels up to 3 words, tech up to 4 words, edge labels 1 to 3 words (REST, SQL, enqueue, webhook); ",
    "edges point from the caller to what it calls"
);

/// The imported description of the existing system and its issues.
pub const CURRENT_FILE: &str = "docs/architecture/current.md";
const DIGEST_CHARS: usize = 80_000;
const FILE_CHARS: usize = 6_000;
const TREE_PATHS: usize = 800;

/// Files manny writes itself; a folder with only these has no code of its own yet.
fn is_manny_file(p: &str) -> bool {
    matches!(
        p,
        "manny.toml"
            | "manny.lock"
            | "AGENTS.md"
            | "CLAUDE.md"
            | "GEMINI.md"
            | ".gitignore"
            | ".mcp.json"
            | "README.md"
            | "ARCHITECTURE.md"
    ) || [".claude/", ".codex/", ".gemini/", "docs/", "floorplan/"]
        .iter()
        .any(|d| p.starts_with(d))
}

fn is_noise(p: &str) -> bool {
    const DIRS: &[&str] = &[
        "node_modules/",
        "vendor/",
        "dist/",
        "build/",
        "target/",
        ".git/",
        ".next/",
        "coverage/",
        "storage/framework/",
    ];
    const EXT: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".svg", ".woff", ".woff2", ".ttf",
        ".otf", ".mp4", ".mp3", ".pdf", ".zip", ".gz", ".lock", ".map", ".min.js", ".jar",
        ".class", ".so", ".dylib", ".exe",
    ];
    DIRS.iter()
        .any(|d| p.starts_with(d) || p.contains(&format!("/{d}")))
        || EXT.iter().any(|e| p.ends_with(e))
        || p.ends_with("package-lock.json")
        || p.ends_with(".phpunit.result.cache")
}

/// Never read: files that typically hold secrets.
fn is_secret_file(p: &str) -> bool {
    let name = p.rsplit('/').next().unwrap_or(p);
    (name.starts_with(".env") && name != ".env.example")
        || [".pem", ".key", ".p12", ".pfx", ".keystore"]
            .iter()
            .any(|e| name.ends_with(e))
        || name.starts_with("id_rsa")
        || name.contains("service-account")
}

/// Files that say the most about the architecture, read in full (capped).
fn is_key_file(p: &str) -> bool {
    let name = p.rsplit('/').next().unwrap_or(p);
    let top = !p.contains('/');
    (top && matches!(
        name,
        "README.md"
            | "package.json"
            | "composer.json"
            | "Cargo.toml"
            | "go.mod"
            | "pyproject.toml"
            | "requirements.txt"
            | "Gemfile"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "docker-compose.yml"
            | "docker-compose.yaml"
            | "compose.yaml"
            | "Dockerfile"
            | "serverless.yml"
            | "template.yaml"
            | "vite.config.ts"
            | "next.config.js"
            | "next.config.ts"
            | "fly.toml"
            | "vercel.json"
            | "netlify.toml"
            | "app.json"
            | "Procfile"
    )) || p.starts_with("routes/")
        || p.starts_with("docs/agents/")
        || name == "schema.prisma"
        || name == "schema.rb"
        || name == "schema.sql"
        || (p.starts_with("config/")
            && matches!(
                name,
                "database.php" | "auth.php" | "queue.php" | "services.php"
            ))
        || (name.ends_with(".tf") && p.matches('/').count() <= 1)
        || p.starts_with(".github/workflows/")
}

/// Every file in the project: git's list when it's a repo, else a walk.
fn files(root: &Path) -> Vec<String> {
    let git = Command::new("git")
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .output();
    let mut out: Vec<String> = match git {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(String::from)
            .collect(),
        _ => {
            let mut v = vec![];
            let mut stack = vec![root.to_path_buf()];
            while let Some(dir) = stack.pop() {
                for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let path = e.path();
                    let Ok(rel) = path.strip_prefix(root) else {
                        continue;
                    };
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    if path.is_dir() {
                        if !rel.starts_with('.') && !is_noise(&format!("{rel}/")) {
                            stack.push(path);
                        }
                    } else {
                        v.push(rel);
                    }
                    if v.len() > 20_000 {
                        break;
                    }
                }
            }
            v
        }
    };
    out.retain(|p| !is_noise(p));
    out.sort();
    out
}

/// Whether the folder has code of its own (beyond what manny wrote).
pub fn has_code(root: &Path) -> bool {
    files(root).iter().any(|p| !is_manny_file(p))
}

/// A bounded snapshot of the codebase for the LLM, which still runs in an empty folder: the
/// file list plus manifests, routes, schemas and CI. Secret files are never read, and lines
/// that look like a secret are blanked.
pub fn digest(root: &Path) -> String {
    let all = files(root);
    let mut s = format!("## Files ({} total)\n\n", all.len());
    for p in all.iter().take(TREE_PATHS) {
        s.push_str(p);
        s.push('\n');
    }
    if all.len() > TREE_PATHS {
        let _ = writeln!(s, "... and {} more", all.len() - TREE_PATHS);
    }
    for p in all.iter().filter(|p| is_key_file(p) && !is_secret_file(p)) {
        if s.len() > DIGEST_CHARS {
            s.push_str("\n(more files left out: size limit)\n");
            break;
        }
        let Ok(text) = std::fs::read_to_string(root.join(p)) else {
            continue;
        };
        let clean: String = text
            .lines()
            .map(|l| {
                if crate::verify::find_secret(l).is_some() {
                    "[line removed: looks like a secret]"
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let cut: String = clean.chars().take(FILE_CHARS).collect();
        let _ = write!(s, "\n## {p}\n\n```\n{cut}\n```\n");
    }
    // Variable names only, never values.
    if let Ok(env) = std::fs::read_to_string(root.join(".env.example")) {
        let keys: Vec<&str> = env
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim()))
            .filter(|k| !k.starts_with('#'))
            .collect();
        let _ = write!(s, "\n## .env.example (names only)\n\n{}\n", keys.join(", "));
    }
    s
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Issue {
    /// "high", "medium" or "low".
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub files: Vec<String>,
}

/// The existing system as it is: description, issues and diagrams.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub summary: String,
    pub issues: Vec<Issue>,
    pub system: Graph,
    pub database: String,
}

/// Maps the existing code as it is and flags its issues. Describes; proposes nothing.
pub fn review(root: &Path, llm: &Llm) -> Result<Review> {
    if !has_code(root) {
        bail!(
            "this project has no code yet: describe it in the brief, then propose an architecture"
        );
    }
    let brief = crate::library::read_brief(root)
        .map(|(_, t)| t)
        .unwrap_or_default();
    let code = digest(root);
    let refs = crate::kb::references(&code.chars().take(4000).collect::<String>(), 4);
    let prompt = format!(
        "You are a senior software architect reviewing an existing codebase. Describe the system exactly as it is \
         built today (not as it should be), then flag every architecture issue you can support from the files: \
         security, data and migrations, structure and boundaries, scalability, reliability, testing, deployment and \
         operations. Be specific and cite files. Don't invent parts you can't see; say what is unknown.\n\n\
         # Project brief\n\n{}\n\n# The codebase\n\n{code}\n\n\
         Reply with only a JSON object, no prose:\n{{\n\
         \x20 \"summary\": \"Markdown: Overview, Components, Data, External services, Deployment, Unknowns\",\n\
         \x20 \"issues\": [{{\"severity\": \"high|medium|low\", \"title\": \"short\", \"detail\": \"why it matters and what to do\", \"files\": [\"paths\"]}}],\n\
         \x20 \"system\": the CURRENT system's parts and how they talk, as {SYSTEM_HINT},\n\
         \x20 \"database\": \"a Mermaid erDiagram of the current data, starting with 'erDiagram'; empty if none\"\n}}\n\
         Most serious issues first. Plain language, no CRITICAL/MUST emphasis.\n\n\
         {refs}",
        brief.trim()
    );
    llm.ask_json(&prompt)
}

/// Writes docs/architecture/current.md and the current system's diagrams.
pub fn save_review(root: &Path, r: &Review) -> Result<Vec<String>> {
    if r.summary.trim().is_empty() {
        bail!("the review has no description");
    }
    let mut md = format!(
        "# Current architecture\n\n<!-- Imported by manny from the code as it was on import. Proposals start from it. -->\n\n{}\n",
        r.summary.trim()
    );
    if !r.issues.is_empty() {
        md.push_str("\n## Issues\n\n");
        for i in &r.issues {
            let files = if i.files.is_empty() {
                String::new()
            } else {
                format!(" ({})", i.files.join(", "))
            };
            let _ = writeln!(
                md,
                "- **[{}] {}**: {}{files}",
                i.severity, i.title, i.detail
            );
        }
    }
    write_file(root, CURRENT_FILE, &md)?;
    let mut wrote = vec![CURRENT_FILE.to_string()];
    if !r.system.is_empty() {
        write_file(root, CURRENT_SYSTEM_FILE, &excalidraw::to_json(&r.system))?;
        wrote.push(CURRENT_SYSTEM_FILE.to_string());
        // The same parts as a model, which the app's Diagrams tab shows.
        let model = serde_json::to_string_pretty(&r.system)? + "\n";
        write_file(root, architecture::CURRENT_MODEL_FILE, &model)?;
        wrote.push(architecture::CURRENT_MODEL_FILE.to_string());
        // A project with no plan yet starts its architecture model from the code as it is;
        // applying a proposal later replaces it.
        if !root.join(architecture::MODEL_FILE).exists() && !root.join(SYSTEM_FILE).exists() {
            wrote.extend(architecture::save(root, &r.system)?);
        }
    }
    wrote.extend(write_database(root, &r.database, CURRENT_DATABASE_FILE)?);
    Ok(wrote)
}

/// One of the architecture options the user picks from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub name: String,
    pub summary: String,
    pub components: Vec<String>,
    pub pros: Vec<String>,
    pub cons: Vec<String>,
    /// e.g. "small", "medium", "large", with what drives it.
    pub effort: String,
    /// Which imported issues this option fixes.
    pub fixes: Vec<String>,
    /// Mermaid flowchart of the main parts.
    pub diagram: String,
    /// Knowledge-base URLs it builds on.
    pub references: Vec<String>,
}

#[derive(Deserialize)]
struct Choices {
    options: Vec<Choice>,
}

/// Two distinct architectures for the brief (and the current system, if imported), built on the
/// knowledge base. The user picks one, then [`propose`] designs it in full.
pub fn options(root: &Path, llm: &Llm, history: &[Msg]) -> Result<Vec<Choice>> {
    let ctx = context(root, history);
    let refs = crate::kb::references(&ctx.chars().take(4000).collect::<String>(), 10);
    let prompt = format!(
        "You are a software architect. Propose exactly two genuinely different architectures that fit the brief \
         and the brainstorm below (for example a simpler one and a more scalable one), each the best fit you can \
         build from the reference architectures. If a current architecture was imported, each option must say \
         which of its issues it fixes and keep what already works unless there is a reason to change it.\n\n{ctx}\n\n\
         Reply with only a JSON object, no prose:\n{{\"options\": [{{\n\
         \x20 \"name\": \"short name\",\n\
         \x20 \"summary\": \"2-4 sentences: the shape and why it fits\",\n\
         \x20 \"components\": [\"each part with its technology\"],\n\
         \x20 \"pros\": [\"...\"], \"cons\": [\"...\"],\n\
         \x20 \"effort\": \"small|medium|large, and what drives it\",\n\
         \x20 \"fixes\": [\"titles of imported issues it fixes\"],\n\
         \x20 \"diagram\": \"a Mermaid flowchart (start with 'flowchart LR') of the main parts and how they talk\",\n\
         \x20 \"references\": [\"URLs of the reference architectures it builds on\"]\n}}, {{ ... }}]}}\n\
         Plain language, no CRITICAL/MUST emphasis.\n\n{refs}"
    );
    let c: Choices = llm.ask_json(&prompt)?;
    if c.options.len() < 2 {
        bail!(
            "the LLM returned {} option(s) instead of two; try again",
            c.options.len()
        );
    }
    Ok(c.options.into_iter().take(2).collect())
}
