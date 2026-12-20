//! One test per binary: it sets MANNY_HOME and env vars for the whole process.
use manny_core::llm::Llm;
use manny_core::settings::{self, Settings};

#[test]
fn settings_save_validate_and_lose_to_env() {
    let home = std::env::temp_dir().join(format!("manny-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::env::set_var("MANNY_HOME", &home);
    std::env::remove_var("MANNY_LLM_URL");
    std::env::remove_var("MANNY_LLM_MODEL");

    assert_eq!(
        settings::load().unwrap(),
        Settings::default(),
        "no file yet"
    );

    let bad = |s: Settings| settings::save(&s).unwrap_err().to_string();
    assert!(bad(Settings {
        llm: "gpt".into(),
        ..Default::default()
    })
    .contains("unknown LLM"));
    assert!(bad(Settings {
        llm_url: "localhost:1".into(),
        ..Default::default()
    })
    .contains("http"));

    let saved = settings::save(&Settings {
        llm: " HTTP ".into(),
        llm_model: "qwen3".into(),
        llm_url: "https://llm.example/v1/".into(),
        packs_url: String::new(),
    })
    .unwrap();
    assert_eq!(saved.llm, "http");
    assert_eq!(settings::load().unwrap(), saved);
    let text = std::fs::read_to_string(home.join("config.toml")).unwrap();
    assert!(
        !text.contains("packs_url"),
        "unset values are left out: {text}"
    );

    let url = |llm: Llm| match llm {
        Llm::Http { url, model, .. } => (url, model),
        _ => panic!("expected http"),
    };
    assert_eq!(
        url(Llm::from_name("http").unwrap()),
        ("https://llm.example/v1".into(), "qwen3".into())
    );
    std::env::set_var("MANNY_LLM_URL", "http://env.example/v1");
    assert_eq!(
        url(Llm::from_name("http").unwrap()).0,
        "http://env.example/v1",
        "env wins"
    );

    std::fs::write(home.join("config.toml"), "llm = [").unwrap();
    assert!(
        settings::load().is_err(),
        "a broken file is an error, not silently ignored"
    );
}
