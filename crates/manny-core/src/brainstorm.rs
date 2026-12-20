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
    pub plan: Value,
    pub architecture: Value,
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
         \x20 \"plan\": {{ a floorplan blueprint plan.json of the CURRENT system, \"source\": \"docs/architecture/current.md\" }},\n\
         \x20 \"architecture\": {{ the matching floorplan architecture.json }},\n\
         \x20 \"database\": \"a Mermaid erDiagram of the current data, starting with 'erDiagram'; empty if none\"\n}}\n\
         Most serious issues first. Plain language, no CRITICAL/MUST emphasis.\n\n\
         {refs}\n\n# floorplan blueprint reference\n\n{BLUEPRINT_DOC}\n\n# floorplan architecture.json reference\n\n{SCHEMA_DOC}",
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
    wrote.extend(write_diagrams(
        root,
        &Plan {
            plan: r.plan.clone(),
            architecture: r.architecture.clone(),
            database: r.database.clone(),
            ..Default::default()
        },
    )?);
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
