//! Bring-your-own LLM: the user's local agent CLI, or any OpenAI-compatible HTTP endpoint (Ollama included).

use crate::settings;
use anyhow::{bail, Context, Result};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::process::Command;
use std::time::Duration;

pub enum Llm {
    /// `claude`, `codex` or `gemini`, run non-interactively.
    Cli(&'static str),
    /// OpenAI-compatible `/chat/completions`. The key comes from the environment, never from a file.
    Http {
        url: String,
        model: String,
        key: Option<String>,
    },
}

pub const NAMES: &[&str] = &["claude", "codex", "gemini", "http"];
pub const DEFAULT_URL: &str = "http://localhost:11434/v1";

impl Llm {
    /// `http` reads MANNY_LLM_URL (default: local Ollama), MANNY_LLM_MODEL and MANNY_LLM_API_KEY,
    /// falling back to llm_url and llm_model in the global settings.
    pub fn from_name(name: &str) -> Result<Self> {
        let s = crate::settings::load()?;
        Ok(match name {
            "claude" => Llm::Cli("claude"),
            "codex" => Llm::Cli("codex"),
            "gemini" => Llm::Cli("gemini"),
            "http" => Llm::Http {
                url: settings::env_or("MANNY_LLM_URL", &s.llm_url)
                    .unwrap_or_else(|| DEFAULT_URL.into()),
                model: settings::env_or("MANNY_LLM_MODEL", &s.llm_model).context(
                    "set MANNY_LLM_MODEL or the model in manny's Settings to use --llm http",
                )?,
                key: std::env::var("MANNY_LLM_API_KEY").ok(),
            },
            other => bail!("unknown LLM `{other}`; use one of: {}", NAMES.join(", ")),
        })
    }

    pub fn ask(&self, prompt: &str) -> Result<String> {
        match self {
            Llm::Cli(bin) => {
                let args: Vec<&str> = match *bin {
                    "claude" => vec!["-p", prompt],
                    "codex" => vec!["exec", "--skip-git-repo-check", prompt],
                    _ => vec!["-p", prompt],
                };
                // Run in an empty directory so the agent can't touch the project or load its files as context.
                // One folder per call: the app runs several at once (brainstorm, health).
                static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let n = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let sandbox =
                    std::env::temp_dir().join(format!("manny-llm-{}-{n}", std::process::id()));
                std::fs::create_dir_all(&sandbox)?;
                let out = Command::new(bin).args(&args).current_dir(&sandbox).output();
                let _ = std::fs::remove_dir_all(&sandbox);
                let out = out
                    .with_context(|| format!("cannot run `{bin}`; is it installed and on PATH?"))?;
                if !out.status.success() {
                    bail!(
                        "`{bin}` failed: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    );
                }
                Ok(String::from_utf8_lossy(&out.stdout).into_owned())
            }
            Llm::Http { url, model, key } => {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(300)))
                    .build()
                    .into();
                let mut req = agent.post(format!("{}/chat/completions", url.trim_end_matches('/')));
                if let Some(k) = key {
                    req = req.header("Authorization", &format!("Bearer {k}"));
                }
                let body =
                    json!({ "model": model, "messages": [{ "role": "user", "content": prompt }] });
                let resp: Value = req.send_json(&body)?.body_mut().read_json()?;
                resp["choices"][0]["message"]["content"]
                    .as_str()
                    .map(String::from)
                    .context("the endpoint's reply has no choices[0].message.content")
            }
        }
    }

    /// Asks for JSON and parses it into `T`, tolerating prose or code fences around the object.
    pub fn ask_json<T: DeserializeOwned>(&self, prompt: &str) -> Result<T> {
        parse_json(&self.ask(prompt)?)
    }
}

pub fn parse_json<T: DeserializeOwned>(reply: &str) -> Result<T> {
    let (Some(start), Some(end)) = (reply.find('{'), reply.rfind('}')) else {
        bail!("the LLM did not reply with JSON: {}", excerpt(reply));
    };
    serde_json::from_str(&reply[start..=end]).with_context(|| {
        format!(
            "the LLM's JSON did not match the expected shape: {}",
            excerpt(reply)
        )
    })
}

fn excerpt(s: &str) -> String {
    let s = s.trim();
    match s.char_indices().nth(300) {
        Some((i, _)) => format!("{}...", &s[..i]),
        None => s.to_string(),
    }
}
