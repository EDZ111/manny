use anyhow::Result;
use clap::{Parser, Subcommand};
use manny_core::check::{check, Finding, Level};
use manny_core::sync::{init, sync, template_names};
use manny_core::{events, policy, verify};
use serde_json::json;
use std::io::Read;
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
