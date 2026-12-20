//! manny-app: Tauri v2 shell around the React dashboard in ui/. Launch with `manny ui` or `manny-app [project dir]`.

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
    /// Last status shown in the tray, so the icon is only redrawn on change.
    shown: Mutex<Option<Level>>,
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

fn set_tray(app: &AppHandle, project: &Project, level: Level) {
    let mut shown = project.shown.lock().unwrap_or_else(|e| e.into_inner());
    if *shown == Some(level) {
        return;
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_icon(Some(dot(level)));
        let _ = tray.set_tooltip(Some(format!("manny: {}", dashboard::status_text(level))));
        *shown = Some(level);
    }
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
async fn snapshot(app: AppHandle, project: State<'_, Project>) -> Result<Value, String> {
    let root = project.root();
    let s = match dashboard::snapshot(&root) {
        Ok(s) => s,
        Err(e) => {
            set_tray(&app, &project, Level::Error);
            return Err(format!("{e:#}"));
        }
    };
    set_tray(&app, &project, s.status);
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
async fn import_brief(app: AppHandle) -> Result<Option<String>, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Import a project brief")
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

/// Opens a folder picker, adds the chosen project to the explorer and switches to it.
#[tauri::command]
async fn add_project(
    app: AppHandle,
    project: State<'_, Project>,
) -> Result<Option<String>, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Add a manny project")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let dir = picked.into_path().map_err(|e| e.to_string())?;
    let root = dashboard::add_project(&dir).map_err(|e| format!("{e:#}"))?;
    project.set_root(root.clone());
    Ok(Some(root.display().to_string()))
}

fn main() {
    let start = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let start = start.canonicalize().unwrap_or(start);
    let root = manny_core::config::find_root(&start).unwrap_or(start);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Project {
            root: Mutex::new(root),
            shown: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            promote,
            projects,
            select_project,
            add_project,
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
            import_brief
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
