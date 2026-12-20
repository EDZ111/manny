use anyhow::Result;
use clap::{Parser, Subcommand};
use manny_core::check::{check, Level};
use manny_core::sync::{init, sync, template_names};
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
        Cmd::Check { path, setup } => {
            let findings = check(&path, setup)?;
            for f in &findings {
                let mark = match f.level {
                    Level::Ok => "ok  ",
                    Level::Warn => "warn",
                    Level::Error => "FAIL",
                };
                println!("{mark}  {}", f.message);
            }
            if findings.iter().any(|f| f.level == Level::Error) {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
