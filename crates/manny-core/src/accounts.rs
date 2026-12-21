//! Sign-in state of the LLM CLIs manny runs (`claude`, `gemini`). manny never handles their
//! credentials: it asks the CLI (claude) or checks that a login is cached (gemini), and signing
//! in runs the CLI's own flow in a terminal.

use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;

/// The CLIs with a sign-in flow manny can start.
pub const NAMES: &[&str] = &["claude", "gemini"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Account {
    pub name: &'static str,
    pub installed: bool,
    pub signed_in: bool,
    /// What the user sees: who is signed in, or what to do.
    pub detail: String,
}

/// The command that signs in, run in a terminal because the CLIs may ask questions there.
pub fn login_command(name: &str) -> Option<&'static str> {
    match name {
        "claude" => Some("claude auth login"),
        // Organizations that sign in through their identity provider (Okta, Entra ID, Google Workspace).
        "claude-sso" => Some("claude auth login --sso"),
        // Gemini has no login subcommand: its first interactive run offers "Sign in with Google".
        "gemini" => Some("gemini"),
        _ => None,
    }
}

pub fn status(name: &'static str) -> Account {
    let installed = on_path(name).is_some();
    let (signed_in, detail) = match (name, installed) {
        (_, false) => (false, format!("`{name}` is not installed or not on PATH.")),
        ("claude", true) => match Command::new(name)
            .args(["auth", "status", "--json"])
            .output()
        {
            Ok(out) => claude_status(&String::from_utf8_lossy(&out.stdout)),
            Err(e) => (false, format!("cannot run `claude auth status`: {e}")),
        },
        ("gemini", true) => gemini_status(
            std::env::home_dir().map(|h| h.join(".gemini/oauth_creds.json")),
            std::env::var_os("GEMINI_API_KEY").is_some(),
        ),
        _ => (false, String::new()),
    };
    Account {
        name,
        installed,
        signed_in,
        detail,
    }
}

/// From `claude auth status --json`.
pub fn claude_status(json: &str) -> (bool, String) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return (false, "could not read `claude auth status`.".into());
    };
    if v["loggedIn"] != true {
        return (false, "Not signed in.".into());
    }
    let who = v["email"].as_str().unwrap_or("an Anthropic account");
    match v["subscriptionType"].as_str().filter(|s| !s.is_empty()) {
        Some(plan) => (true, format!("Signed in as {who} ({plan} plan).")),
        None => (true, format!("Signed in as {who}.")),
    }
}

/// Only checks that the cached Google login exists; its contents are never read.
// shortcut: ignores Vertex AI and a key in ~/.gemini/.env; `gemini -p` reports those itself.
pub fn gemini_status(oauth_file: Option<PathBuf>, api_key_env: bool) -> (bool, String) {
    if oauth_file.is_some_and(|f| f.is_file()) {
        (true, "Signed in with Google.".into())
    } else if api_key_env {
        (
            true,
            "Using the GEMINI_API_KEY environment variable.".into(),
        )
    } else {
        (false, "Not signed in.".into())
    }
}

fn on_path(bin: &str) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| exts.iter().map(move |e| dir.join(format!("{bin}{e}"))))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claude_status() {
        let (ok, d) =
            claude_status(r#"{"loggedIn":true,"email":"a@b.c","subscriptionType":"max"}"#);
        assert!(ok && d == "Signed in as a@b.c (max plan).");
        assert!(!claude_status(r#"{"loggedIn":false}"#).0);
        assert!(!claude_status("not json").0);
    }

    #[test]
    fn reads_gemini_status() {
        let dir = std::env::temp_dir().join(format!("manny-gemini-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let creds = dir.join("oauth_creds.json");
        assert!(!gemini_status(Some(creds.clone()), false).0);
        assert!(gemini_status(Some(creds.clone()), true)
            .1
            .contains("GEMINI_API_KEY"));
        std::fs::write(&creds, "{}").unwrap();
        assert_eq!(
            gemini_status(Some(creds), false),
            (true, "Signed in with Google.".into())
        );
    }
}
