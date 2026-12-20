//! Ask manny: context from the project's facts, answers and rule fixes from the LLM (a stub
//! OpenAI-compatible server here), and fixes applied only as approved.
use manny_core::assistant::{self, Changes, Lists};
use manny_core::brainstorm::Msg;
use manny_core::llm::Llm;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc;

fn project() -> PathBuf {
    let d = std::env::temp_dir().join(format!("manny-assistant-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("manny.toml"),
        "[project]\nname = \"shop\"\n\n[rules]\n# keep these short\nadvisory = [\"Write tests.\", \"Be nice.\"]\n\n[paths]\nprotected = [\".env\"]\n",
    )
    .unwrap();
    d
}

/// Answers each request with the next canned reply; hands back the prompts it received.
fn stub(replies: Vec<&'static str>) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for reply in replies {
            let (mut sock, _) = listener.accept().unwrap();
            let mut r = BufReader::new(sock.try_clone().unwrap());
            let mut len = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            tx.send(String::from_utf8(body).unwrap()).unwrap();
            let json =
                serde_json::json!({ "choices": [{ "message": { "content": reply } }] }).to_string();
            write!(sock, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len()).unwrap();
        }
    });
    (url, rx)
}

#[test]
fn ask_suggest_and_apply_approved_fixes() {
    std::env::set_var(
        "MANNY_HOME",
        std::env::temp_dir().join(format!("manny-assistant-home-{}", std::process::id())),
    );
    let root = project();
    manny_core::sync::sync(&root, false).unwrap();
    manny_core::events::log(
        serde_json::json!({ "project": root.canonicalize().unwrap(), "tool": "Edit",
        "decision": "block", "target": ".env", "reason": "protected" }),
    );

    let ctx = assistant::context(&root).unwrap();
    assert!(
        ctx.contains("Be nice.") && ctx.contains("Edit block .env protected"),
        "{ctx}"
    );

    let fix = r#"Sure: {"summary":"Agents keep editing .env.","add":{"advisory":["Read secrets from env vars, never from .env."],"protected":[".env.*"]},"remove":{"advisory":["Be nice."]}}"#;
    let (url, prompts) = stub(vec!["Claude tried to edit .env once; it was blocked.", fix]);
    let llm = Llm::Http {
        url,
        model: "stub".into(),
        key: None,
    };
    let history = vec![Msg {
        role: "user".into(),
        text: "What went wrong today?".into(),
    }];
    assert!(assistant::ask(&root, &llm, &history)
        .unwrap()
        .contains("blocked"));
    assert!(prompts.recv().unwrap().contains("Recent agent activity"));
    let c = assistant::suggest(&root, &llm, &history).unwrap();
    assert_eq!(c.remove.advisory, vec!["Be nice.".to_string()]);

    assistant::apply(&root, &c).unwrap();
    let toml = std::fs::read_to_string(root.join("manny.toml")).unwrap();
    assert!(toml.contains("# keep these short"), "comments kept");
    assert!(
        !toml.contains("Be nice.") && toml.contains("never from .env") && toml.contains(".env.*"),
        "{toml}"
    );
    assert!(
        std::fs::read_to_string(root.join("AGENTS.md"))
            .unwrap()
            .contains("never from .env"),
        "synced"
    );

    // Removing what manny.toml doesn't hold fails and leaves the file as it was.
    let bad = Changes {
        remove: Lists {
            blocked: vec!["rm -rf /".into()],
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(assistant::apply(&root, &bad).is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("manny.toml")).unwrap(),
        toml
    );
    assert!(
        assistant::apply(&root, &Changes::default()).is_err(),
        "nothing to change"
    );
}
