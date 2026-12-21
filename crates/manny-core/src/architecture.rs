//! The architecture model: the system's parts, the code that implements each and how they
//! connect, kept as a file in the repo. The CLI, the app and the MCP server (`manny mcp`) all
//! read and change it through this module, so agents work on the same model the dashboard shows.
//! The app's Diagrams editor edits it; the Excalidraw file is an export drawn from it.

use crate::brainstorm::{write_file, SYSTEM_FILE};
use crate::excalidraw::{self, Edge, Graph};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub const MODEL_FILE: &str = "docs/architecture/model.json";
/// Where the app's editor keeps the positions of the model's parts. Display only: the MCP tools
/// and the drift check never read or write it.
pub const LAYOUT_FILE: &str = "docs/architecture/layout.json";
/// The system as it was when the code was imported, in the model's shape. Read-only in the app.
pub const CURRENT_MODEL_FILE: &str = "docs/architecture/current.json";
/// Canvas coordinates beyond this are dropped: no real layout is a million pixels wide.
const MAX_COORD: f64 = 1_000_000.0;

const MAX_NODES: usize = 200;
const MAX_EDGES: usize = 500;
const MAX_ID: usize = 64;
const MAX_TEXT: usize = 120;
const MAX_DESCRIPTION: usize = 600;
const MAX_CODE_PATHS: usize = 30;
const MAX_PATH: usize = 200;
/// Folders whose sub-folders are the project's source units, each expected to belong to a part.
const UNIT_DIRS: &[&str] = &["crates", "apps", "packages", "services", "src"];

/// The model, or `None` when the project has none yet.
pub fn load(root: &Path) -> Result<Option<Graph>> {
    read(root, MODEL_FILE)
}

/// The imported current system, or `None` when the project has none.
pub fn load_current(root: &Path) -> Result<Option<Graph>> {
    read(root, CURRENT_MODEL_FILE)
}

fn read(root: &Path, rel: &str) -> Result<Option<Graph>> {
    let path = root.join(rel);
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path).with_context(|| format!("cannot read {rel}"))?;
    Ok(Some(
        serde_json::from_str(&raw).with_context(|| format!("{rel} is not a valid model"))?,
    ))
}

/// Where a part sits on the editor's canvas.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
}

/// Positions by part id.
pub type Layout = BTreeMap<String, Pos>;

/// The usable part of a layout someone else wrote (the webview, or a hand-edited file): positions
/// of parts that exist, with finite coordinates on a sane canvas. Everything else is dropped, and
/// the editor places those parts itself.
pub fn clean_layout(g: &Graph, raw: &Value) -> Layout {
    let Some(o) = raw.as_object() else {
        return Layout::new();
    };
    // Walks the model, not the input, so the result is never larger than the model.
    g.nodes
        .iter()
        .filter_map(|n| {
            let p = o.get(&n.id)?;
            let (x, y) = (p.get("x")?.as_f64()?, p.get("y")?.as_f64()?);
            let ok = |v: f64| v.is_finite() && v.abs() <= MAX_COORD;
            (ok(x) && ok(y)).then(|| (n.id.clone(), Pos { x, y }))
        })
        .collect()
}

/// The saved positions for `g`; empty when there are none or the file can't be read.
pub fn load_layout(root: &Path, g: &Graph) -> Layout {
    std::fs::read_to_string(root.join(LAYOUT_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .map(|v| clean_layout(g, &v))
        .unwrap_or_default()
}

/// The editor's save: the model if it is valid, then the positions of its parts.
// shortcut: replaces the whole model, so a change an agent made through MCP while the editor was
// open is overwritten; compare a version or the file's mtime on save if that happens in practice.
pub fn save_edited(root: &Path, g: &Graph, layout: &Value) -> Result<Vec<String>> {
    validate(g)?;
    let mut wrote = save(root, g)?;
    let layout = serde_json::to_string_pretty(&clean_layout(g, layout))? + "\n";
    write_file(root, LAYOUT_FILE, &layout)?;
    wrote.push(LAYOUT_FILE.to_string());
    Ok(wrote)
}

/// Writes the model and redraws its Excalidraw file, an export for excalidraw.com and its editor
/// plugins: the redraw replaces the whole drawing, and the app edits the model, not this file.
pub fn save(root: &Path, g: &Graph) -> Result<Vec<String>> {
    write_file(root, MODEL_FILE, &(serde_json::to_string_pretty(g)? + "\n"))?;
    write_file(root, SYSTEM_FILE, &excalidraw::to_json(g))?;
    Ok(vec![MODEL_FILE.to_string(), SYSTEM_FILE.to_string()])
}

/// Makes `g` the model. Parts that stay (same id) keep the description and code paths recorded
/// for them when `g` gives none, so applying a new proposal doesn't forget what agents mapped.
pub fn replace(root: &Path, g: &Graph) -> Result<Vec<String>> {
    let old = load(root).ok().flatten().unwrap_or_default();
    let mut g = g.clone();
    for n in &mut g.nodes {
        if let Some(o) = old.nodes.iter().find(|o| o.id == n.id) {
            if n.code.is_empty() {
                n.code.clone_from(&o.code);
            }
            if n.description.is_empty() {
                n.description.clone_from(&o.description);
            }
        }
    }
    save(root, &g)
}

fn plain(what: &str, s: &str, max: usize) -> Result<()> {
    if s.chars().count() > max {
        bail!("{what} is longer than {max} characters");
    }
    if s.chars().any(char::is_control) {
        bail!("{what} contains control characters");
    }
    Ok(())
}

/// A relative path that stays inside the project.
fn inside(p: &str) -> bool {
    let path = Path::new(p);
    !p.trim().is_empty()
        && !p.contains('\\')
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// What a model must satisfy before manny writes it for an agent.
pub fn validate(g: &Graph) -> Result<()> {
    if g.nodes.len() > MAX_NODES || g.edges.len() > MAX_EDGES {
        bail!("the model holds at most {MAX_NODES} parts and {MAX_EDGES} connections");
    }
    let mut ids = std::collections::HashSet::new();
    for n in &g.nodes {
        if n.id.trim().is_empty() {
            bail!("every part needs an id");
        }
        plain("a part id", &n.id, MAX_ID)?;
        if !ids.insert(n.id.as_str()) {
            bail!("two parts share the id `{}`", n.id);
        }
        for (what, s) in [
            ("label", &n.label),
            ("kind", &n.kind),
            ("tech", &n.tech),
            ("group", &n.group),
            ("boundary", &n.boundary),
        ] {
            plain(&format!("part `{}`: {what}", n.id), s, MAX_TEXT)?;
        }
        plain(
            &format!("part `{}`: description", n.id),
            &n.description,
            MAX_DESCRIPTION,
        )?;
        if n.code.len() > MAX_CODE_PATHS {
            bail!(
                "part `{}` lists more than {MAX_CODE_PATHS} code paths; name directories instead of files",
                n.id
            );
        }
        for p in &n.code {
            plain(&format!("part `{}`: a code path", n.id), p, MAX_PATH)?;
            if !inside(p) {
                bail!(
                    "part `{}`: code path `{p}` must be relative to the project root, without `..`",
                    n.id
                );
            }
        }
    }
    for e in &g.edges {
        for end in [&e.from, &e.to] {
            if !ids.contains(end.as_str()) {
                plain("a connection end", end, MAX_ID)?;
                bail!(
                    "connection {} -> {}: no part has the id `{end}`",
                    e.from,
                    e.to
                );
            }
        }
        plain(
            &format!("connection {} -> {}: label", e.from, e.to),
            &e.label,
            MAX_TEXT,
        )?;
    }
    Ok(())
}

/// Where the model and the code part ways: code paths that don't exist, source units no part
/// claims, and connections to parts that aren't in the model.
// shortcut: compares paths only (it does not read imports or calls), and looks one level into
// crates/, apps/, packages/, services/ and src/; parse the code once that misses real drift.
pub fn drift(root: &Path, g: &Graph) -> Vec<String> {
    let mut out = vec![];
    let ids: std::collections::HashSet<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut claims = vec![];
    for n in &g.nodes {
        for p in &n.code {
            let p = p.trim().trim_start_matches("./").trim_end_matches('/');
            if !inside(p) {
                out.push(format!(
                    "part `{}`: code path `{p}` is not a path inside the project",
                    n.id
                ));
            } else if !root.join(p).exists() {
                out.push(format!("part `{}`: code path `{p}` does not exist", n.id));
            } else {
                claims.push(p);
            }
        }
    }
    for e in &g.edges {
        for end in [&e.from, &e.to] {
            if !ids.contains(end.as_str()) {
                out.push(format!(
                    "connection {} -> {}: no part has the id `{end}`",
                    e.from, e.to
                ));
            }
        }
    }
    for parent in UNIT_DIRS {
        let mut units: Vec<String> = std::fs::read_dir(root.join(parent))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with('.'))
            .map(|name| format!("{parent}/{name}"))
            .collect();
        units.sort();
        for u in units {
            // Claimed by a path that is the unit, holds it, or lies inside it.
            let claimed = claims.iter().any(|c| {
                *c == u || u.starts_with(&format!("{c}/")) || c.starts_with(&format!("{u}/"))
            });
            if !claimed {
                out.push(format!(
                    "`{u}` is claimed by no part; add it to a part's code paths, or add a part for it"
                ));
            }
        }
    }
    out
}

/// The drift findings for the project's model; `None` when it has no model. A model that
/// can't be read is itself a finding.
pub fn check(root: &Path) -> Option<Vec<String>> {
    match load(root) {
        Ok(None) => None,
        Ok(Some(g)) => Some(drift(root, &g)),
        Err(e) => Some(vec![format!("{e:#}")]),
    }
}

/// A change to the model. Removals run first, then upserts.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Update {
    /// Parts by id: a new id adds a part, a known id changes only the fields given.
    pub upsert_nodes: Vec<Map<String, Value>>,
    /// Ids of parts to remove, with their connections.
    pub remove_nodes: Vec<String>,
    /// Connections by (from, to): added, or relabelled if they exist.
    pub upsert_edges: Vec<Edge>,
    /// Connections to remove, matched on (from, to).
    pub remove_edges: Vec<Edge>,
}

/// Applies `u`, and writes the model and its drawing only if the result is valid.
pub fn update(root: &Path, u: Update) -> Result<Graph> {
    let mut g = load(root)?.unwrap_or_default();
    g.nodes.retain(|n| !u.remove_nodes.contains(&n.id));
    g.edges.retain(|e| {
        !u.remove_nodes.contains(&e.from)
            && !u.remove_nodes.contains(&e.to)
            && !u
                .remove_edges
                .iter()
                .any(|r| r.from == e.from && r.to == e.to)
    });
    for fields in u.upsert_nodes {
        let id = fields.get("id").and_then(Value::as_str).unwrap_or_default();
        let at = g.nodes.iter().position(|n| n.id == id);
        let mut v = match at {
            Some(i) => serde_json::to_value(&g.nodes[i])?,
            None => Value::Object(Map::new()),
        };
        if let Some(o) = v.as_object_mut() {
            o.extend(fields);
        }
        let node = serde_json::from_value(v).context("a part has a field of the wrong type")?;
        match at {
            Some(i) => g.nodes[i] = node,
            None => g.nodes.push(node),
        }
    }
    for e in u.upsert_edges {
        match g
            .edges
            .iter_mut()
            .find(|x| x.from == e.from && x.to == e.to)
        {
            Some(x) => x.label = e.label,
            None => g.edges.push(e),
        }
    }
    validate(&g)?;
    save(root, &g)?;
    Ok(g)
}
