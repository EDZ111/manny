//! manny-app: Tauri v2 shell around the React dashboard in ui/. Launch with `manny ui` or `manny-app [project dir]`.

use manny_core::assistant::{self, Changes};
use manny_core::brainstorm::{self, Choice, Msg, Plan, Review};
use manny_core::check::Level;
use manny_core::config::{self, Config, Global, GlobalImport};
use manny_core::dashboard::{self, Promote};
use manny_core::library::Target;
use manny_core::settings::{self, Settings};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

struct Project {
    /// The project shown in the dashboard; the explorer switches it.
    root: Mutex<PathBuf>,
    /// Last status and tooltip shown in the tray, so it is only redrawn on change.
    shown: Mutex<Option<(Level, String)>>,
}

impl Project {
    fn root(&self) -> PathBuf {
        self.root.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn set_root(&self, root: PathBuf) {
        *self.root.lock().unwrap_or_else(|e| e.into_inner()) = root;
    }
}

/// A filled circle in the status color, for the tray.
fn dot(level: Level) -> Image<'static> {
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
    Image::new_owned(rgba, size, size)
}

fn set_tray(app: &AppHandle, level: Level, tooltip: String) {
    let project = app.state::<Project>();
    let mut shown = project.shown.lock().unwrap_or_else(|e| e.into_inner());
    let next = Some((level, tooltip));
    if *shown == next {
        return;
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_icon(Some(dot(level)));
        let _ = tray.set_tooltip(next.as_ref().map(|(_, t)| t.as_str()));
        *shown = next;
    }
}

/// Every 30 s, for every project in the explorer: runs `manny watch`'s check, notifies about new
/// blocks and violations, and shows the worst status in the tray.
// shortcut: polls (git status, the event log, a snapshot per project); switch to file events if
// people keep dozens of large projects open.
fn monitor(app: AppHandle) {
    use std::collections::{HashMap, HashSet};
    use tauri_plugin_notification::NotificationExt;
    std::thread::spawn(move || {
        let mut seen: HashMap<PathBuf, HashSet<String>> = HashMap::new();
        // Only events newer than this are notified, so starting the app doesn't replay old ones.
        let mut last: HashMap<PathBuf, u64> = HashMap::new();
        let started = dashboard::now();
        loop {
            let projects = dashboard::projects(&app.state::<Project>().root());
            let mut worst = Level::Ok;
            let mut attention = vec![];
            for root in &projects {
                let name = root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let _ = manny_core::verify::watch_once(root, seen.entry(root.clone()).or_default());
                let since = last.entry(root.clone()).or_insert(started);
                let hits: Vec<Value> = manny_core::events::read(root, 50)
                    .into_iter()
                    .filter(|e| e["ts"].as_u64().unwrap_or(0) > *since)
                    .filter(|e| dashboard::is_block(e["decision"].as_str().unwrap_or("")))
                    .collect();
                if let Some(newest) = hits.first() {
                    *since = newest["ts"].as_u64().unwrap_or(*since);
                    let f = |k: &str| newest[k].as_str().unwrap_or("").to_string();
                    let what = format!("{} {}: {}", f("tool"), f("target"), f("reason"));
                    let body = match hits.len() {
                        1 => format!("Blocked {what}"),
                        n => format!("{n} rule hits. Latest: {what}"),
                    };
                    let _ = app
                        .notification()
                        .builder()
                        .title(format!("manny: {name}"))
                        .body(body)
                        .show();
                }
                let level = dashboard::snapshot(root)
                    .map(|s| s.status)
                    .unwrap_or(Level::Error);
                if level != Level::Ok {
                    attention.push(name);
                }
                worst = worst.max(level);
            }
            let tooltip = if attention.is_empty() {
                format!("manny: {} project(s) aligned", projects.len())
            } else {
                format!("manny: needs attention: {}", attention.join(", "))
            };
            set_tray(&app, worst, tooltip);
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

// Commands are async so they run off the main thread: snapshots shell out to git.

/// The dashboard's data, plus the derived fields the UI needs so no rule logic lives in TypeScript.
#[tauri::command]
async fn snapshot(project: State<'_, Project>) -> Result<Value, String> {
    let root = project.root();
    let s = dashboard::snapshot(&root).map_err(err)?;
    let mut v = serde_json::to_value(&s).map_err(|e| e.to_string())?;
    v["root"] = root.display().to_string().into();
    v["status_text"] = dashboard::status_text(s.status).into();
    if let Some(packs) = v["health"].as_array_mut() {
        for (json, pack) in packs.iter_mut().zip(&s.health) {
            json["score"] = pack.score().into();
            json["score_class"] = dashboard::score_class(pack.score()).into();
        }
    }
    if let Some(events) = v["events"].as_array_mut() {
        for e in events {
            e["blocked"] = dashboard::is_block(e["decision"].as_str().unwrap_or("")).into();
            e["shell"] = dashboard::is_shell_tool(e["tool"].as_str().unwrap_or("")).into();
        }
    }
    Ok(v)
}

/// kind is "protect" (path glob) or "block" (command).
#[tauri::command]
async fn promote(
    kind: String,
    value: String,
    project: State<'_, Project>,
) -> Result<String, String> {
    let p = match kind.as_str() {
        "protect" => Promote::Protect(value),
        "block" => Promote::Block(value),
        _ => return Err(format!("unknown promotion kind: {kind}")),
    };
    dashboard::promote(&project.root(), &p).map_err(|e| format!("{e:#}"))
}

/// The explorer list: every known project with its status color.
// shortcut: takes a full snapshot per project; fine for a handful, add a cheaper status check if lists grow.
#[tauri::command]
async fn projects(project: State<'_, Project>) -> Result<Vec<Value>, String> {
    let current = project.root();
    Ok(dashboard::projects(&current)
        .into_iter()
        .map(|p| {
            let status = dashboard::snapshot(&p)
                .map(|s| s.status)
                .unwrap_or(Level::Error);
            serde_json::json!({
                "path": p.display().to_string(),
                "name": p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                "status": dashboard::level_class(status),
                "current": p == current,
            })
        })
        .collect())
}

#[tauri::command]
async fn select_project(path: String, project: State<'_, Project>) -> Result<(), String> {
    let path = PathBuf::from(path);
    // Only switch to a real manny project root, never an arbitrary path from the page.
    if manny_core::config::find_root(&path).as_ref() != Some(&path) {
        return Err(format!("{} is not a manny project", path.display()));
    }
    project.set_root(path);
    Ok(())
}

/// Removes a project from the explorer list; its files are not touched.
#[tauri::command]
async fn remove_project(path: String) -> Result<(), String> {
    dashboard::remove_project(&PathBuf::from(path)).map_err(|e| format!("{e:#}"))
}

/// Global settings, plus the defaults used when a value is empty.
#[tauri::command]
async fn get_settings() -> Result<Value, String> {
    let s = settings::load().map_err(|e| format!("{e:#}"))?;
    Ok(serde_json::json!({
        "settings": s,
        "llms": manny_core::llm::NAMES,
        "default_llm_url": manny_core::llm::DEFAULT_URL,
        "default_packs_url": settings::DEFAULT_PACKS_URL,
    }))
}

#[tauri::command]
async fn save_settings(settings: Settings) -> Result<Settings, String> {
    settings::save(&settings).map_err(|e| format!("{e:#}"))
}

fn err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

/// Templates (built-in and the user's) and the global rules merged into every project.
#[tauri::command]
async fn library() -> Result<Value, String> {
    let (global, _) = config::load_global().map_err(err)?;
    Ok(serde_json::json!({
        "templates": manny_core::library::templates().map_err(err)?,
        "global": global,
        "global_path": config::global_path().map(|p| p.display().to_string()),
    }))
}

#[tauri::command]
async fn save_template(name: String, config: Config) -> Result<(), String> {
    manny_core::library::save_template(&name, &config).map_err(err)
}

#[tauri::command]
async fn delete_template(name: String) -> Result<(), String> {
    manny_core::library::delete_template(&name).map_err(err)
}

/// Saves global.toml. Projects pick it up on their next `manny sync` (the dashboard flags them).
#[tauri::command]
async fn save_global(global: Global) -> Result<(), String> {
    config::save_global(&global).map_err(err)
}

#[tauri::command]
async fn pick_folder(app: AppHandle, title: String) -> Result<Option<String>, String> {
    let Some(picked) = app.dialog().file().set_title(title).blocking_pick_folder() else {
        return Ok(None);
    };
    Ok(Some(
        picked
            .into_path()
            .map_err(|e| e.to_string())?
            .display()
            .to_string(),
    ))
}

/// One click: a new folder (`name` set) or an existing one, from a template; then opens it.
#[tauri::command]
async fn create_project(
    template: String,
    path: String,
    name: Option<String>,
    import: Option<GlobalImport>,
    project: State<'_, Project>,
) -> Result<Value, String> {
    let path = PathBuf::from(path);
    let target = match name.as_deref() {
        Some(name) => Target::New {
            parent: &path,
            name,
        },
        None => Target::Existing(&path),
    };
    let root =
        manny_core::library::create_project(target, &template, import.as_ref()).map_err(err)?;
    let (cfg, _) = config::load(&root).map_err(err)?;
    project.set_root(root.clone());
    Ok(serde_json::json!({
        "path": root.display().to_string(),
        "gemini_install": manny_core::sync::gemini_install_commands(&cfg),
    }))
}

/// The current project's brief: `{ path, text }`.
#[tauri::command]
async fn read_brief(project: State<'_, Project>) -> Result<Value, String> {
    let (path, text) = manny_core::library::read_brief(&project.root()).map_err(err)?;
    Ok(serde_json::json!({ "path": path, "text": text }))
}

#[tauri::command]
async fn save_brief(text: String, project: State<'_, Project>) -> Result<String, String> {
    manny_core::library::save_brief(&project.root(), &text).map_err(err)
}

/// Picks a Markdown or text file and returns its text for the brief editor (not saved yet).
#[tauri::command]
async fn import_brief(
    app: AppHandle,
    project: State<'_, Project>,
) -> Result<Option<String>, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Import a project brief")
        .set_directory(project.root())
        .add_filter("Markdown or text", &["md", "markdown", "txt"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    // shortcut: plain text only; converting .docx or PDF briefs would need a parser crate.
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    if bytes.len() > 1 << 20 {
        return Err("that file is over 1 MiB; a brief should be a few pages".into());
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "that file is not UTF-8 text".into())
}

/// Runs blocking work (LLM calls, file IO) off the async runtime.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)
}

fn llm(name: &str) -> anyhow::Result<manny_core::llm::Llm> {
    manny_core::llm::Llm::from_name(name)
}

/// The vendored draw.io viewer: bundled as a resource; the source tree in debug builds.
fn drawio_viewer(app: &AppHandle) -> PathBuf {
    let dev =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/drawio/viewer-static.min.js");
    if cfg!(debug_assertions) && dev.is_file() {
        return dev;
    }
    app.path()
        .resource_dir()
        .map(|d| d.join("drawio/viewer-static.min.js"))
        .unwrap_or(dev)
}

/// One brainstorm turn: the LLM's reply to the last user message.
#[tauri::command]
async fn brainstorm_chat(
    llm_name: String,
    history: Vec<Msg>,
    project: State<'_, Project>,
) -> Result<String, String> {
    let root = project.root();
    blocking(move || brainstorm::chat(&root, &llm(&llm_name)?, &history)).await
}

#[tauri::command]
async fn brainstorm_propose(
    llm_name: String,
    history: Vec<Msg>,
    choice: Option<Choice>,
    project: State<'_, Project>,
) -> Result<Plan, String> {
    let root = project.root();
    blocking(move || brainstorm::propose(&root, &llm(&llm_name)?, &history, choice.as_ref())).await
}

/// Two architecture options to choose from.
#[tauri::command]
async fn brainstorm_options(
    llm_name: String,
    history: Vec<Msg>,
    project: State<'_, Project>,
) -> Result<Vec<Choice>, String> {
    let root = project.root();
    blocking(move || brainstorm::options(&root, &llm(&llm_name)?, &history)).await
}

/// Whether the project has code, and its imported architecture (empty if none).
#[tauri::command]
async fn current_architecture(project: State<'_, Project>) -> Result<Value, String> {
    let root = project.root();
    blocking(move || {
        Ok(serde_json::json!({
            "has_code": brainstorm::has_code(&root),
            "current": std::fs::read_to_string(root.join(brainstorm::CURRENT_FILE)).unwrap_or_default(),
        }))
    })
    .await
}

/// Reads the existing code with the user's LLM and maps it as it is, with its issues.
#[tauri::command]
async fn review_architecture(
    llm_name: String,
    project: State<'_, Project>,
) -> Result<Review, String> {
    let root = project.root();
    blocking(move || brainstorm::review(&root, &llm(&llm_name)?)).await
}

/// Saves the review the user accepted, with the current system's diagrams.
#[tauri::command]
async fn save_architecture_review(
    review: Review,
    project: State<'_, Project>,
) -> Result<Vec<String>, String> {
    let root = project.root();
    blocking(move || brainstorm::save_review(&root, &review)).await
}

/// Writes the parts of the proposal the user accepted, diagrams included, and syncs.
#[tauri::command]
async fn brainstorm_apply(plan: Plan, project: State<'_, Project>) -> Result<Vec<String>, String> {
    let root = project.root();
    blocking(move || {
        let wrote = brainstorm::apply(&root, &plan)?;
        manny_core::sync::sync(&root, false)?;
        Ok(wrote)
    })
    .await
}

/// Ask manny: an answer from the user's LLM, given the project's rules, checks and events.
#[tauri::command]
async fn ask_manny(
    llm_name: String,
    history: Vec<Msg>,
    project: State<'_, Project>,
) -> Result<String, String> {
    let root = project.root();
    blocking(move || assistant::ask(&root, &llm(&llm_name)?, &history)).await
}

#[tauri::command]
async fn suggest_fixes(
    llm_name: String,
    history: Vec<Msg>,
    project: State<'_, Project>,
) -> Result<Changes, String> {
    let root = project.root();
    blocking(move || assistant::suggest(&root, &llm(&llm_name)?, &history)).await
}

/// Applies only the changes the user approved in the app.
#[tauri::command]
async fn apply_fixes(changes: Changes, project: State<'_, Project>) -> Result<(), String> {
    let root = project.root();
    blocking(move || assistant::apply(&root, &changes)).await
}

fn kb_info_of(i: manny_core::kb::Index) -> Value {
    serde_json::json!({ "updated": i.updated, "chunks": i.chunks.len(), "sources": i.sources })
}

/// The architecture knowledge base: when it was updated and what it holds.
#[tauri::command]
async fn kb_info() -> Result<Value, String> {
    blocking(|| Ok(kb_info_of(manny_core::kb::load()))).await
}

/// Downloads the knowledge base sources again (about a minute).
#[tauri::command]
async fn kb_update() -> Result<Value, String> {
    blocking(|| manny_core::kb::update().map(kb_info_of)).await
}

#[tauri::command]
async fn kb_search(query: String) -> Result<Vec<manny_core::kb::Hit>, String> {
    blocking(move || {
        let mut hits = manny_core::kb::search(&manny_core::kb::load(), &query, 20);
        for h in &mut hits {
            h.text = h.text.chars().take(600).collect();
        }
        Ok(hits)
    })
    .await
}

/// Opens a knowledge-base link in the browser. Only URLs from the index are accepted, so the
/// page can't make manny open arbitrary programs or files.
#[tauri::command]
async fn open_link(url: String) -> Result<(), String> {
    blocking(move || {
        let i = manny_core::kb::load();
        let known =
            i.chunks.iter().any(|c| c.url == url) || i.sources.iter().any(|s| s.home == url);
        if !known || !url.starts_with("https://") {
            anyhow::bail!("not a knowledge base link");
        }
        let mut cmd = if cfg!(target_os = "macos") {
            std::process::Command::new("open")
        } else if cfg!(windows) {
            let mut c = std::process::Command::new("explorer");
            c.arg(&url);
            c.spawn()?;
            return Ok(());
        } else {
            std::process::Command::new("xdg-open")
        };
        cmd.arg(&url).spawn()?;
        Ok(())
    })
    .await
}

/// Whether the claude and gemini CLIs are installed and signed in.
#[tauri::command]
async fn accounts() -> Result<Vec<manny_core::accounts::Account>, String> {
    blocking(|| {
        Ok(manny_core::accounts::NAMES
            .iter()
            .map(|n| manny_core::accounts::status(n))
            .collect())
    })
    .await
}

/// Opens a terminal running the CLI's own sign-in. manny never sees the credentials.
#[tauri::command]
async fn login(name: String) -> Result<(), String> {
    let cmd = manny_core::accounts::login_command(&name).ok_or("unknown CLI")?;
    open_terminal(&name, cmd).map_err(err)
}

/// macOS: a .command file opens in Terminal without needing automation permission.
// shortcut: Linux needs x-terminal-emulator (Debian/Ubuntu); elsewhere the error says what to run.
fn open_terminal(name: &str, cmd: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    if cfg!(target_os = "macos") {
        let file = std::env::temp_dir().join(format!("manny-login-{name}.command"));
        std::fs::write(&file, format!("#!/bin/sh\ncd ~\n{cmd}\n"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700))?;
        }
        std::process::Command::new("open").arg(&file).status()?;
    } else if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/c", "start", "manny login", "cmd", "/k", cmd])
            .status()?;
    } else {
        std::process::Command::new("x-terminal-emulator")
            .args(["-e", "sh", "-c", cmd])
            .spawn()
            .with_context(|| format!("no terminal found; run `{cmd}` in one yourself"))?;
    }
    Ok(())
}

/// What the Diagrams tab shows.
#[tauri::command]
async fn diagrams(project: State<'_, Project>) -> Result<Value, String> {
    let root = project.root();
    let modified = |rel: &str| {
        std::fs::metadata(root.join(rel))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
    };
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap_or_default();
    // Modified times, so the viewer reloads after an edit in draw.io.
    Ok(serde_json::json!({
        "system": modified(brainstorm::SYSTEM_FILE),
        "current": modified(brainstorm::CURRENT_SYSTEM_FILE),
        "database": read(brainstorm::DATABASE_FILE),
        "current_database": read(brainstorm::CURRENT_DATABASE_FILE),
    }))
}

/// Opens a system diagram in the app the OS uses for .drawio files (the draw.io desktop app).
#[tauri::command]
async fn open_diagram(which: String, project: State<'_, Project>) -> Result<(), String> {
    let rel = match which.as_str() {
        "system" => brainstorm::SYSTEM_FILE,
        "current" => brainstorm::CURRENT_SYSTEM_FILE,
        _ => return Err("unknown diagram".into()),
    };
    let path = project.root().join(rel);
    if !path.is_file() {
        return Err(format!("{rel} doesn't exist yet"));
    }
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let ok = std::process::Command::new(opener)
        .arg(&path)
        .status()
        .map(|s| s.success() || cfg!(windows))
        .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err(format!(
            "No app opens .drawio files. Install the free draw.io desktop app (https://www.drawio.com), \
             or open {} at app.diagrams.net (it runs in your browser; the file stays on your computer).",
            path.display()
        ))
    }
}

/// Serves the Diagrams tab's iframe on its own origin: `/viewer.js` is draw.io's viewer and
/// `/system.html` or `/current.html` a page showing that diagram. The CSP blocks every network
/// request, so neither the viewer nor the diagram can reach out.
fn serve_drawio(app: &AppHandle, path: &str) -> tauri::http::Response<Vec<u8>> {
    let builder = tauri::http::Response::builder().header(
        "Content-Security-Policy",
        "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:",
    );
    let not_found = |msg: &str| {
        tauri::http::Response::builder()
            .status(404)
            .body(msg.as_bytes().to_vec())
            .expect("a valid response")
    };
    let rel = match path {
        "/viewer.js" => {
            return match std::fs::read(drawio_viewer(app)) {
                Ok(js) => builder
                    .header("Content-Type", "text/javascript")
                    .body(js)
                    .expect("a valid response"),
                Err(_) => not_found("draw.io viewer missing"),
            }
        }
        "/system.html" => brainstorm::SYSTEM_FILE,
        "/current.html" => brainstorm::CURRENT_SYSTEM_FILE,
        _ => return not_found("not found"),
    };
    let Ok(xml) = std::fs::read_to_string(app.state::<Project>().root().join(rel)) else {
        return not_found("No diagram yet.");
    };
    let config = serde_json::json!({ "xml": xml, "nav": true, "resize": true, "toolbar": "zoom", "lightbox": false, "edit": null });
    let attr = config
        .to_string()
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><style>html,body{{margin:0;background:#fff}}</style>\
         <div class=\"mxgraph\" data-mxgraph=\"{attr}\"></div><script src=\"viewer.js\"></script>"
    );
    builder
        .header("Content-Type", "text/html; charset=utf-8")
        .body(html.into_bytes())
        .expect("a valid response")
}

/// Apps started from Finder or a desktop launcher get a bare PATH, without Homebrew, nvm or
/// ~/.local/bin, so `node`, `claude`, `codex` and `gemini` aren't found. Take the login shell's.
#[cfg(unix)]
fn use_login_shell_path() {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = std::process::Command::new(shell)
            .args(["-ilc", "printf '\n__MANNY_PATH__%s\n' \"$PATH\""])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        let _ = tx.send(out);
    });
    // A slow or broken shell profile must not hold up the app.
    if let Ok(Ok(out)) = rx.recv_timeout(std::time::Duration::from_secs(3)) {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(path) = text.lines().find_map(|l| l.strip_prefix("__MANNY_PATH__")) {
            if !path.is_empty() {
                std::env::set_var("PATH", path);
            }
        }
    }
}

fn main() {
    #[cfg(unix)]
    use_login_shell_path();
    let start = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let start = start.canonicalize().unwrap_or(start);
    // Started outside a project (e.g. from Finder): show the first project in the explorer
    // instead of a folder that isn't one.
    let root = manny_core::config::find_root(&start)
        .or_else(|| {
            dashboard::projects(&start)
                .into_iter()
                .find(|p| manny_core::config::find_root(p).as_ref() == Some(p))
        })
        .unwrap_or(start);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .register_uri_scheme_protocol("drawio", |ctx, req| {
            serve_drawio(ctx.app_handle(), req.uri().path())
        })
        .manage(Project {
            root: Mutex::new(root),
            shown: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            promote,
            projects,
            select_project,
            remove_project,
            get_settings,
            save_settings,
            library,
            save_template,
            delete_template,
            save_global,
            pick_folder,
            create_project,
            read_brief,
            save_brief,
            import_brief,
            brainstorm_chat,
            brainstorm_propose,
            brainstorm_options,
            current_architecture,
            review_architecture,
            save_architecture_review,
            brainstorm_apply,
            diagrams,
            open_diagram,
            ask_manny,
            accounts,
            kb_info,
            kb_update,
            kb_search,
            open_link,
            login,
            suggest_fixes,
            apply_fixes
        ])
        .setup(|app| {
            let show = MenuItem::with_id(app, "show", "Show dashboard", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit manny", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(dot(Level::Ok))
                .tooltip("manny")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id().as_ref() {
                    "show" => show_main(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = e
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;
            monitor(app.handle().clone());
            Ok(())
        })
        // Closing the window keeps manny in the tray; quit from the tray menu.
        .on_window_event(|window, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .run(tauri::generate_context!())
        .expect("manny-app failed to start");
}
