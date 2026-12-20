//! manny-app: desktop dashboard with a tray status badge. Launch with `manny ui` or `manny-app [project dir]`.

mod model;

use base64::Engine;
use dioxus::desktop::trayicon::{default_tray_icon, init_tray_icon, Icon};
use dioxus::desktop::{Config, LogicalSize, WindowBuilder, WindowCloseBehaviour};
use dioxus::prelude::*;
use manny_core::check::Level;
use model::{Promote, Snapshot};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

static ROOT: OnceLock<PathBuf> = OnceLock::new();
const CSS: &str = include_str!("style.css");
const MASCOT: &[u8] = include_bytes!("../../../assets/mascot-128.png");

fn root() -> &'static Path {
    ROOT.get().expect("set in main")
}

fn main() {
    let start = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let start = start.canonicalize().unwrap_or(start);
    let _ = ROOT.set(manny_core::config::find_root(&start).unwrap_or(start));
    let window = WindowBuilder::new()
        .with_title("manny")
        .with_inner_size(LogicalSize::new(1120.0, 800.0));
    let cfg = Config::new()
        .with_window(window)
        // Closing the window keeps manny in the tray; quit from the tray menu.
        .with_close_behaviour(WindowCloseBehaviour::WindowHides)
        .with_tray_icon_show_window_on_click(true)
        .with_custom_head(format!("<style>{CSS}</style>"));
    dioxus::LaunchBuilder::desktop().with_cfg(cfg).launch(App);
}

fn load() -> Result<Snapshot, String> {
    model::snapshot(root()).map_err(|e| format!("{e:#}"))
}

/// A filled circle in the status color, for the tray.
fn dot(level: Level) -> Icon {
    let (r, g, b) = match level {
        Level::Ok => (0x2f, 0x9e, 0x6e),
        Level::Warn => (0xe0, 0x9b, 0x1a),
        Level::Error => (0xd0, 0x46, 0x3b),
    };
    let size = 32u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let inside = dx * dx + dy * dy <= 11.0 * 11.0;
            rgba.extend_from_slice(&[r, g, b, if inside { 255 } else { 0 }]);
        }
    }
    Icon::from_rgba(rgba, size, size).expect("32x32 RGBA is a valid icon")
}

fn level_class(level: Level) -> &'static str {
    match level {
        Level::Ok => "ok",
        Level::Warn => "warn",
        Level::Error => "error",
    }
}

fn status_text(level: Level) -> &'static str {
    match level {
        Level::Ok => "All clear",
        Level::Warn => "Needs attention",
        Level::Error => "Out of alignment",
    }
}

fn ago(ts: u64) -> String {
    let s = model::now().saturating_sub(ts);
    match s {
        0..60 => format!("{s}s ago"),
        60..3600 => format!("{}m ago", s / 60),
        3600..86400 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Health,
    Map,
    Timeline,
}

#[component]
fn App() -> Element {
    let mut snap = use_signal(load);
    let tab = use_signal(|| Tab::Health);
    let notice = use_signal(|| None::<Result<String, String>>);
    let tray = use_hook(|| init_tray_icon(default_tray_icon(), Some(dot(Level::Ok))));

    // Live refresh: cheap, deterministic checks every 3 seconds.
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3)).await;
            snap.set(load());
        }
    });

    use_effect(move || {
        let level = snap
            .read()
            .as_ref()
            .map(|s| s.status)
            .unwrap_or(Level::Error);
        let _ = tray.set_icon(Some(dot(level)));
        let _ = tray.set_tooltip(Some(format!("manny: {}", status_text(level))));
    });

    let mascot = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(MASCOT)
    );
    let guard = snap.read();
    let (title, level) = match &*guard {
        Ok(s) => (s.name.clone(), s.status),
        Err(_) => ("manny".to_string(), Level::Error),
    };

    rsx! {
        header {
            img { class: "mascot", src: "{mascot}", alt: "manny the chef manatee" }
            div { class: "title",
                h1 { "{title}" }
                p { class: "path", "{root().display()}" }
            }
            span { class: "badge {level_class(level)}", "{status_text(level)}" }
        }
        nav {
            TabButton { tab, me: Tab::Health, label: "Health & Readiness" }
            TabButton { tab, me: Tab::Map, label: "Rule & Config Map" }
            TabButton { tab, me: Tab::Timeline, label: "Violation Timeline" }
        }
        if let Some(n) = &*notice.read() {
            match n {
                Ok(msg) => rsx! { div { class: "notice ok", "{msg}" } },
                Err(msg) => rsx! { div { class: "notice error", "{msg}" } },
            }
        }
        main {
            match &*guard {
                Err(e) => rsx! {
                    div { class: "card error",
                        h2 { "Cannot read this project" }
                        p { "{e}" }
                        p { "Run `manny init` in the project, or open manny-app with a project path." }
                    }
                },
                Ok(_) => match tab() {
                    Tab::Health => rsx! { HealthView { snap } },
                    Tab::Map => rsx! { MapView { snap, notice } },
                    Tab::Timeline => rsx! { TimelineView { snap, notice } },
                },
            }
        }
    }
}

#[component]
fn TabButton(tab: Signal<Tab>, me: Tab, label: &'static str) -> Element {
    let active = if tab() == me { "active" } else { "" };
    rsx! {
        button { class: "tab {active}", onclick: move |_| tab.set(me), "{label}" }
    }
}

fn do_promote(
    mut snap: Signal<Result<Snapshot, String>>,
    mut notice: Signal<Option<Result<String, String>>>,
    p: Promote,
) {
    notice.set(Some(
        model::promote(root(), &p).map_err(|e| format!("{e:#}")),
    ));
    snap.set(load());
}

#[component]
fn HealthView(snap: Signal<Result<Snapshot, String>>) -> Element {
    let guard = snap.read();
    let Ok(s) = &*guard else { return rsx! {} };
    rsx! {
        section { class: "grid",
            for p in s.health.iter() {
                div { class: "card",
                    div { class: "card-head",
                        h2 { "{p.pack}" }
                        span { class: "score {score_class(p.score())}", "{p.score()}" }
                    }
                    p { class: "muted", "pack {p.version}" }
                    ul { class: "checks",
                        for r in p.results.iter() {
                            li { class: "{level_class(r.level)}",
                                span { class: "dot" }
                                div {
                                    div { class: "check-id", "{r.id}" }
                                    div { class: "check-msg", "{r.message}" }
                                    if r.level == Level::Error {
                                        div { class: "source", "source: {r.source}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        section { class: "card",
            h2 { "Setup readiness" }
            p { class: "muted", "Same checks as `manny check --setup`." }
            ul { class: "checks",
                for f in s.setup.iter() {
                    li { class: "{level_class(f.level)}",
                        span { class: "dot" }
                        div { class: "check-msg", "{f.message}" }
                    }
                }
            }
        }
    }
}

fn score_class(score: u32) -> &'static str {
    match score {
        100 => "ok",
        60..100 => "warn",
        _ => "error",
    }
}

#[component]
fn MapView(
    snap: Signal<Result<Snapshot, String>>,
    notice: Signal<Option<Result<String, String>>>,
) -> Element {
    let guard = snap.read();
    let Ok(s) = &*guard else { return rsx! {} };
    rsx! {
        section { class: "grid",
            for a in s.agents.iter() {
                div { class: if a.enabled { "card" } else { "card disabled" },
                    div { class: "card-head",
                        h2 { "{a.name}" }
                        if !a.enabled { span { class: "muted", "disabled" } }
                    }
                    p { class: "muted", "Loads, in order:" }
                    ol { class: "files",
                        for (file, exists) in a.files.iter() {
                            li { class: if *exists { "ok" } else { "error" },
                                code { "{file}" }
                                if !exists { span { class: "muted", " missing" } }
                            }
                        }
                    }
                    for f in a.issues.iter() {
                        div { class: "issue {level_class(f.level)}", "{f.message}" }
                    }
                }
            }
        }
        section { class: "card",
            h2 { "Rules" }
            p { class: "muted",
                span { class: "chip warn", "Advisory" }
                " rules are only text the agent may ignore. "
                span { class: "chip ok", "Enforced" }
                " rules are checked by manny hook before every edit or command."
            }
            h3 { "Advisory" }
            for rule in s.advisory.iter() {
                AdvisoryRule { key: "{rule}", rule: rule.clone(), snap, notice }
            }
            h3 { "Enforced" }
            div { class: "chips",
                for (kind, value) in s.enforced.iter() {
                    span { class: "chip ok", title: "{kind}", b { "{kind}" } " {value}" }
                }
            }
        }
    }
}

#[component]
fn AdvisoryRule(
    rule: String,
    snap: Signal<Result<Snapshot, String>>,
    notice: Signal<Option<Result<String, String>>>,
) -> Element {
    let mut value = use_signal(String::new);
    rsx! {
        div { class: "advisory",
            span { class: "chip warn", "{rule}" }
            div { class: "promote",
                input {
                    placeholder: "path glob or command that enforces this",
                    value: "{value}",
                    oninput: move |e| value.set(e.value()),
                }
                button { onclick: move |_| do_promote(snap, notice, Promote::Protect(value())), "Protect path" }
                button { onclick: move |_| do_promote(snap, notice, Promote::Block(value())), "Block command" }
            }
        }
    }
}

#[component]
fn TimelineView(
    snap: Signal<Result<Snapshot, String>>,
    notice: Signal<Option<Result<String, String>>>,
) -> Element {
    let guard = snap.read();
    let Ok(s) = &*guard else { return rsx! {} };
    if s.events.is_empty() {
        return rsx! {
            div { class: "card",
                h2 { "No events yet" }
                p { class: "muted", "Events appear here as agents run tools in this project (from ~/.manny/events.jsonl)." }
            }
        };
    }
    rsx! {
        section { class: "card",
            table { class: "timeline",
                thead { tr { th { "When" } th { "Agent" } th { "Tool" } th { "Target" } th { "Decision" } th {} } }
                tbody {
                    for (i, e) in s.events.iter().enumerate() {
                        TimelineRow { key: "{i}", event: e.clone(), snap, notice }
                    }
                }
            }
        }
    }
}

#[component]
fn TimelineRow(
    event: serde_json::Value,
    snap: Signal<Result<Snapshot, String>>,
    notice: Signal<Option<Result<String, String>>>,
) -> Element {
    let s = |k: &str| event[k].as_str().unwrap_or("").to_string();
    let (kind, decision, tool, target) = (s("kind"), s("decision"), s("tool"), s("target"));
    let when = ago(event["ts"].as_u64().unwrap_or(0));
    let blocked = decision == "block";
    let shell = model::is_shell_tool(&tool);
    let what = if kind == "verify" {
        "verify".to_string()
    } else {
        s("agent")
    };
    let target_shown = if kind == "verify" {
        "end-of-turn gate".to_string()
    } else {
        target.clone()
    };
    rsx! {
        tr { class: if blocked { "blocked" } else { "" },
            td { class: "muted", "{when}" }
            td { "{what}" }
            td { code { "{tool}" } }
            td { code { "{target_shown}" } }
            td { span { class: if blocked { "chip error" } else { "chip" }, "{decision}" } }
            td {
                if kind == "hook" && !blocked {
                    button {
                        title: "Add to manny.toml so this is blocked next time",
                        onclick: move |_| {
                            let p = if shell { Promote::Block(target.clone()) } else { Promote::Protect(target.clone()) };
                            do_promote(snap, notice, p);
                        },
                        if shell { "Block command" } else { "Protect path" }
                    }
                }
            }
        }
    }
}
