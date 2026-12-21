use anyhow::Result;
use clap::{Parser, Subcommand};
use manny_core::check::{check, Finding, Level};
use manny_core::llm::Llm;
use manny_core::sync::{init, sync, template_names};
use manny_core::{brainstorm, events, health, policy, verify};
use serde_json::json;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

/// Calm, deterministic governance for AI coding agents.
#[derive(Parser)]
#[command(name = "manny", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum KbCmd {
    /// Download the sources (built-in plus ~/.manny/kb-sources.toml) into ~/.manny/kb.
    Update,
    /// Search the knowledge base.
    Search {
        #[arg(required = true)]
        query: Vec<String>,
    },
}

#[derive(Subcommand)]
enum Cmd {
    /// Create manny.toml from a template and generate aligned agent files.
    Init {
        /// Built-in template to start from.
        #[arg(long, default_value = "default")]
        template: String,
        /// List the built-in templates and exit.
        #[arg(long)]
        list: bool,
    },
    /// Compile manny.toml into agent files and update manny.lock.
    Sync {
        /// Overwrite files that were edited by hand or not created by manny.
        #[arg(long)]
        force: bool,
    },
    /// Check for drift, shadowing and truncation (zero tokens). Exits 1 on any error.
    Check {
        /// Project directory.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Also run the setup readiness gate.
        #[arg(long)]
        setup: bool,
    },
    /// Pre-tool hook: reads the agent's JSON payload on stdin, exits 2 to block.
    Hook {
        #[arg(long, value_parser = ["claude", "codex", "gemini"])]
        agent: String,
    },
    /// Post-turn gate: protected paths, secrets, drift, then [commands] verify. Exits 1 on any error.
    Verify,
    /// Score the project against provider and security best-practice packs.
    Health {
        /// Also ask your LLM to find contradictions, vague rules and missing examples (spends tokens).
        #[arg(long)]
        deep: bool,
        #[command(flatten)]
        llm: LlmArg,
    },
    /// MCP server on stdio: agents read, change and check the architecture model (docs/architecture/model.json).
    Mcp,
    /// The architecture knowledge base that brainstorm proposals draw on.
    Kb {
        #[command(subcommand)]
        cmd: KbCmd,
    },
    /// Download the latest best-practice packs into ~/.manny/packs.
    Update {
        /// Default: packs_url in ~/.manny/config.toml, else manny's GitHub packs.
        #[arg(long, env = "MANNY_PACKS_URL")]
        url: Option<String>,
    },
    /// Poll the project for uncommitted changes to protected paths and log them as violations.
    Watch {
        /// Seconds between checks.
        #[arg(long, default_value_t = 2)]
        interval: u64,
    },
    /// Open the desktop dashboard (manny-app) for this project.
    Ui {
        /// Write a static, self-contained HTML report to this file instead of opening the app.
        #[arg(long, value_name = "FILE")]
        export: Option<PathBuf>,
    },
    /// Architecture, database and security interview; your LLM compiles it into ARCHITECTURE.md and manny.toml.
    Brainstorm {
        #[command(flatten)]
        llm: LlmArg,
        /// Replace an existing ARCHITECTURE.md.
        #[arg(long)]
        force: bool,
    },
}

#[derive(clap::Args)]
struct LlmArg {
    /// Your LLM: claude, codex or gemini (their CLI), or http (MANNY_LLM_URL, MANNY_LLM_MODEL, MANNY_LLM_API_KEY).
    #[arg(long = "llm", env = "MANNY_LLM")]
    name: Option<String>,
}

impl LlmArg {
    fn get(&self) -> Result<Llm> {
        let saved = manny_core::settings::load()?.llm;
        let name = self
            .name
            .clone()
            .or((!saved.is_empty()).then_some(saved))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "choose an LLM with --llm, MANNY_LLM or manny's Settings: {}",
                    manny_core::llm::NAMES.join(", ")
                )
            })?;
        Llm::from_name(&name)
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("manny: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    let here = PathBuf::from(".");
    match cli.command {
        Cmd::Init { list: true, .. } => {
            for name in template_names() {
                println!("{name}");
            }
        }
        Cmd::Init { template, .. } => {
            for f in init(&here, &template)? {
                println!("wrote {f}");
            }
        }
        Cmd::Sync { force } => {
            for f in sync(&here, force)? {
                println!("wrote {f}");
            }
            println!("updated manny.lock");
            let (cfg, _) = manny_core::config::load(&here)?;
            for cmd in manny_core::sync::gemini_install_commands(&cfg) {
                println!("Gemini extensions install per user; run: {cmd}");
            }
        }
        Cmd::Check { path, setup } => return Ok(report(&check(&path, setup)?)),
        Cmd::Hook { agent } => return Ok(hook(&agent)),
        Cmd::Verify => {
            let cwd = std::env::current_dir()?;
            let root = manny_core::config::find_root(&cwd).unwrap_or(cwd);
            let findings = verify::verify(&root, true)?;
            let passed = !findings.iter().any(|f| f.level == Level::Error);
            events::log(
                json!({ "kind": "verify", "project": root, "decision": if passed { "allow" } else { "block" } }),
            );
            return Ok(report(&findings));
        }
        Cmd::Health { deep, llm } => {
            let cwd = std::env::current_dir()?;
            let root = manny_core::config::find_root(&cwd).unwrap_or(cwd);
            // Pick the LLM before running anything, so a bad --llm fails fast.
            let llm = if deep { Some(llm.get()?) } else { None };
            for p in health::health(&root)? {
                println!("{} (pack {})  score {}", p.pack, p.version, p.score());
                for r in &p.results {
                    let mark = match r.level {
                        Level::Ok => "ok  ",
                        Level::Warn => "skip",
                        Level::Error => "FAIL",
                    };
                    println!("  {mark}  {}: {}", r.id, r.message);
                    if r.level == Level::Error {
                        println!("        source: {}", r.source);
                    }
                }
            }
            if let Some(llm) = llm {
                println!("deep review");
                let findings = health::deep(&root, &llm)?;
                if findings.is_empty() {
                    println!("  ok    no contradictions, vague rules or missing examples found");
                }
                for f in findings {
                    println!(
                        "  {:<5} {}: {}\n        rule: {}",
                        f.severity, f.kind, f.message, f.rule
                    );
                }
            }
        }
        Cmd::Mcp => {
            let cwd = std::env::current_dir()?;
            let root = manny_core::config::find_root(&cwd).unwrap_or(cwd);
            let mut out = std::io::stdout().lock();
            for line in std::io::stdin().lock().lines() {
                if let Some(reply) = manny_core::mcp::handle(&root, &line?) {
                    writeln!(out, "{reply}")?;
                    out.flush()?;
                }
            }
        }
        Cmd::Kb { cmd: KbCmd::Update } => {
            println!("Downloading the knowledge base sources...");
            for s in manny_core::kb::update()?.sources {
                match s.error.as_str() {
                    "" => println!("  {:<32} {:>5} sections  ({})", s.id, s.chunks, s.license),
                    e => println!("  {:<32} kept {} old sections: {e}", s.id, s.chunks),
                }
            }
        }
        Cmd::Kb {
            cmd: KbCmd::Search { query },
        } => {
            let index = manny_core::kb::load();
            if index.chunks.is_empty() {
                anyhow::bail!("the knowledge base is empty: run `manny kb update`");
            }
            for h in manny_core::kb::search(&index, &query.join(" "), 10) {
                println!(
                    "{}\n  {} · {} · {}\n",
                    h.title, h.source_title, h.license, h.url
                );
            }
        }
        Cmd::Update { url } => {
            let saved = manny_core::settings::load()?.packs_url;
            let url = url
                .or((!saved.is_empty()).then_some(saved))
                .unwrap_or_else(|| manny_core::settings::DEFAULT_PACKS_URL.into());
            for (name, version, changed) in health::update(&url)? {
                println!(
                    "{name} {version}{}",
                    if changed {
                        " (updated)"
                    } else {
                        " (up to date)"
                    }
                );
            }
        }
        Cmd::Watch { interval } => {
            let cwd = std::env::current_dir()?;
            let root = manny_core::config::find_root(&cwd)
                .ok_or_else(|| anyhow::anyhow!("no manny.toml here or above; run `manny init`"))?;
            let root = root.canonicalize().unwrap_or(root);
            eprintln!("watching {} (Ctrl-C to stop)", root.display());
            let mut seen = std::collections::HashSet::new();
            // shortcut: polls `git status` instead of filesystem events; switch to the notify crate if this is too slow on huge repos.
            loop {
                match verify::watch_once(&root, &mut seen) {
                    Ok(found) => {
                        for (path, reason) in found {
                            println!("FAIL {path} changed: {reason}");
                        }
                    }
                    Err(e) => eprintln!("warn {e:#}"),
                }
                std::thread::sleep(std::time::Duration::from_secs(interval.max(1)));
            }
        }
        Cmd::Ui { export } => {
            let cwd = std::env::current_dir()?;
            let root = manny_core::config::find_root(&cwd).unwrap_or(cwd);
            if let Some(file) = export {
                let snap = manny_core::dashboard::snapshot(&root)?;
                std::fs::write(&file, manny_core::dashboard::html(&root, &snap))?;
                println!("wrote {}", file.display());
                return Ok(ExitCode::SUCCESS);
            }
            // Prefer the manny-app installed next to this binary, then the macOS installer's
            // location, then PATH.
            let name = format!("manny-app{}", std::env::consts::EXE_SUFFIX);
            let mut candidates = vec![std::env::current_exe()?.with_file_name(&name)];
            if cfg!(target_os = "macos") {
                let bundled = "Applications/manny.app/Contents/MacOS/manny-app";
                candidates.push(PathBuf::from("/").join(bundled));
                if let Some(home) = std::env::var_os("HOME") {
                    candidates.push(PathBuf::from(home).join(bundled));
                }
            }
            let app = candidates
                .into_iter()
                .find(|p| p.exists())
                .unwrap_or_else(|| PathBuf::from(&name));
            std::process::Command::new(&app)
                .arg(&root)
                .spawn()
                .map_err(|e| anyhow::anyhow!("cannot start {}: {e}. Install it from the manny installer, or see the README to build it.", app.display()))?;
        }
        Cmd::Brainstorm { llm, force } => {
            brainstorm::preflight(&here, force)?;
            let llm = llm.get()?;
            println!("Answer each question in one line (Enter to skip).\n");
            let mut answers = Vec::new();
            let stdin = std::io::stdin();
            for (section, q) in brainstorm::QUESTIONS {
                println!("[{section}] {q}");
                let mut line = String::new();
                stdin.read_line(&mut line)?;
                answers.push(line.trim().to_string());
            }
            println!("\nAsking your LLM to compile the plan...");
            let plan = llm.ask_json(&brainstorm::prompt(&answers))?;
            for f in brainstorm::apply(&here, &plan)? {
                println!("wrote {f}");
            }
            println!("Review both files, then run `manny sync` and `manny check --setup`.");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn report(findings: &[Finding]) -> ExitCode {
    for f in findings {
        let mark = match f.level {
            Level::Ok => "ok  ",
            Level::Warn => "warn",
            Level::Error => "FAIL",
        };
        println!("{mark}  {}", f.message);
    }
    if findings.iter().any(|f| f.level == Level::Error) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Exit 0 allows, exit 2 blocks with the reason on stderr (same contract in all three agents).
/// A bad payload exits 1, which agents treat as a non-blocking hook error.
fn hook(agent: &str) -> ExitCode {
    let mut input = String::new();
    let payload: serde_json::Value = match std::io::stdin()
        .read_to_string(&mut input)
        .map(|_| serde_json::from_str(&input))
    {
        Ok(Ok(v)) => v,
        _ => {
            eprintln!("manny hook: stdin is not a JSON hook payload");
            return ExitCode::FAILURE;
        }
    };
    let cwd = std::env::current_dir().unwrap_or_default();
    let (root, verdicts) = match policy::evaluate(&payload, &cwd) {
        Ok(r) => r,
        Err(e) => {
            // Inside a manny project with a broken config: fail closed.
            eprintln!("manny: cannot evaluate policy: {e:#}");
            return ExitCode::from(2);
        }
    };
    let root = root.map(|r| r.canonicalize().unwrap_or(r));
    let mut blocked = false;
    for v in &verdicts {
        events::log(json!({
            "kind": "hook", "agent": agent, "project": root, "tool": v.tool, "target": v.target,
            "decision": if v.blocked.is_some() { "block" } else { "allow" }, "reason": v.blocked,
        }));
        if let Some(reason) = &v.blocked {
            eprintln!("manny blocked this: {reason}");
            blocked = true;
        }
    }
    if blocked {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}
