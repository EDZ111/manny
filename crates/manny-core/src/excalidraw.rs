//! System diagrams as Excalidraw files. The LLM lists parts, the group each belongs to and the
//! boundary it runs in, and their connections ([`Graph`]); manny lays them out like a cloud
//! reference architecture: parts as tiles inside grey group frames, groups inside titled
//! boundaries, arrows between groups, flowing left to right. LLMs place boxes badly by
//! coordinates, so they never give any. The `.excalidraw` file opens in the dashboard and at
//! excalidraw.com.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub id: String,
    pub label: String,
    /// user, client, service, database, queue, storage or external.
    pub kind: String,
    /// The technology, e.g. "Laravel 12" or "PostgreSQL 16".
    pub tech: String,
    /// Parts that work together share a group, e.g. "Data platform". Empty: on its own.
    pub group: String,
    /// Where the part runs, e.g. "AWS Cloud" or "On-premises". Empty for users and outside services.
    pub boundary: String,
    /// What the part does, in a sentence. Not drawn.
    pub description: String,
    /// Repo-relative files or directories that implement the part. Not drawn; the drift check
    /// in [`crate::architecture`] compares them with the code.
    pub code: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub label: String,
}

impl Graph {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

const TILE_W: f64 = 170.0;
const TILE_GAP: f64 = 16.0;
const PAD: f64 = 20.0;
const GAP_X: f64 = 130.0;
const GAP_Y: f64 = 70.0;
const BOUND_PAD: f64 = 28.0;
const BOUND_HEAD: f64 = 66.0;
const FONT: f64 = 15.0;
const NUNITO: u8 = 6;
const LABEL_CHARS: usize = 28;

/// Shape and fill per kind, from Excalidraw's palette.
fn look(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "user" => ("ellipse", "#e9ecef"),
        "client" => ("rectangle", "#a5d8ff"),
        "database" => ("rectangle", "#ffec99"),
        "queue" => ("rectangle", "#ffd8a8"),
        "storage" => ("rectangle", "#fff3bf"),
        "external" => ("rectangle", "#d0bfff"),
        _ => ("rectangle", "#b2f2bb"),
    }
}

/// Column per unit: the longest path from a unit with no incoming edge. Cycles stop growing
/// after n passes, so they can't loop.
fn layers(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut layer = vec![0; n];
    for _ in 0..n {
        let mut changed = false;
        for &(a, b) in edges {
            if a != b && layer[b] < layer[a] + 1 && layer[a] + 1 < n {
                layer[b] = layer[a] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    layer
}

/// Greedy word wrap; a word longer than the line gets a line of its own.
fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for word in s.split_whitespace() {
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + word.chars().count() <= width => {
                l.push(' ');
                l.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= LABEL_CHARS {
        return s.to_string();
    }
    let cut: String = s.chars().take(LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Fields every Excalidraw element has; the editor fills in the rest when it loads the file.
fn element(kind: &str, id: &str, (x, y, w, h): (f64, f64, f64, f64), seed: &mut u32) -> Value {
    *seed += 1;
    json!({
        "type": kind, "id": id, "x": x, "y": y, "width": w, "height": h, "angle": 0,
        "strokeColor": "#1e1e1e", "backgroundColor": "transparent", "fillStyle": "solid",
        "strokeWidth": 1, "strokeStyle": "solid", "roughness": 0, "opacity": 100,
        "groupIds": [], "frameId": null, "roundness": null, "seed": *seed, "version": 1,
        "versionNonce": *seed, "isDeleted": false, "boundElements": [], "updated": 1,
        "link": null, "locked": false,
    })
}

fn set(v: &mut Value, fields: Value) {
    let o: &mut Map<String, Value> = v.as_object_mut().unwrap();
    o.extend(fields.as_object().unwrap().clone());
}

/// Text centred on (cx, cy); bound to `container` (a shape or arrow) if given, so it moves with it.
fn text(
    id: &str,
    container: Option<&str>,
    s: &str,
    size: f64,
    (cx, cy): (f64, f64),
    seed: &mut u32,
) -> Value {
    let lines = s.lines().count().max(1) as f64;
    let w = s.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * size * 0.55;
    let h = lines * size * 1.25;
    let mut t = element("text", id, (cx - w / 2.0, cy - h / 2.0, w, h), seed);
    set(
        &mut t,
        json!({
            "text": s, "originalText": s, "fontSize": size, "fontFamily": NUNITO,
            "textAlign": if container.is_some() { "center" } else { "left" },
            "verticalAlign": "middle", "containerId": container, "autoResize": true, "lineHeight": 1.25,
        }),
    );
    t
}

struct Unit {
    /// Group name; empty for a part on its own.
    name: String,
    boundary: String,
    nodes: Vec<usize>,
    cols: usize,
    tile_h: f64,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
}

/// Parts outside every boundary (users, outside services) go in a column before the boundaries
/// if they only call in, or after them, so a boundary's box never has to cover them.
fn outside_first_or_last(units: &[Unit], layer: &mut [usize]) {
    let inside: Vec<usize> = (0..units.len())
        .filter(|&u| !units[u].boundary.is_empty())
        .collect();
    let (Some(lo), Some(hi)) = (
        inside.iter().map(|&u| layer[u]).min(),
        inside.iter().map(|&u| layer[u]).max(),
    ) else {
        return;
    };
    let before = (0..units.len()).any(|u| units[u].boundary.is_empty() && layer[u] < lo);
    for u in 0..units.len() {
        layer[u] = if !units[u].boundary.is_empty() {
            layer[u] - lo + usize::from(before)
        } else if layer[u] < lo {
            0
        } else {
            hi - lo + 1 + usize::from(before)
        };
    }
}

/// The Excalidraw file for a graph. Edges to unknown nodes and duplicate node ids are dropped.
// shortcut: one barycenter pass orders each column, and a boundary whose box would cover another
// boundary's group is left out; add passes or boundary-aware layering if real diagrams need it.
pub fn to_json(g: &Graph) -> String {
    let mut index = HashMap::new();
    let mut nodes = vec![];
    for n in &g.nodes {
        if !n.id.is_empty() && !index.contains_key(&n.id) {
            index.insert(n.id.clone(), nodes.len());
            nodes.push(n);
        }
    }

    // Units: one per group, and one per part without a group.
    let mut units: Vec<Unit> = vec![];
    let mut unit_of = vec![0; nodes.len()];
    let mut by_group: HashMap<&str, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        let group = n.group.trim();
        let u = match by_group.get(group) {
            Some(&u) if !group.is_empty() => u,
            _ => {
                units.push(Unit {
                    name: group.to_string(),
                    boundary: n.boundary.trim().to_string(),
                    nodes: vec![],
                    cols: 1,
                    tile_h: 0.0,
                    w: 0.0,
                    h: 0.0,
                    x: 0.0,
                    y: 0.0,
                });
                if !group.is_empty() {
                    by_group.insert(group, units.len() - 1);
                }
                units.len() - 1
            }
        };
        units[u].nodes.push(i);
        unit_of[i] = u;
    }
    let labels: Vec<String> = nodes
        .iter()
        .map(|n| {
            let mut l = wrap(&n.label, 20);
            l.extend(wrap(n.tech.trim(), 22));
            l.join("\n")
        })
        .collect();
    for u in &mut units {
        let n = u.nodes.len();
        u.cols = ((n as f64).sqrt().ceil() as usize).clamp(1, 3);
        let rows = n.div_ceil(u.cols) as f64;
        let lines = u
            .nodes
            .iter()
            .map(|&i| labels[i].lines().count())
            .max()
            .unwrap_or(1);
        u.tile_h = (lines as f64 * FONT * 1.25 + 26.0).max(60.0);
        let cols = u.cols as f64;
        let inner_w = cols * TILE_W + (cols - 1.0) * TILE_GAP;
        let inner_h = rows * u.tile_h + (rows - 1.0) * TILE_GAP;
        (u.w, u.h) = if u.name.is_empty() {
            (inner_w, inner_h)
        } else {
            (inner_w + 2.0 * PAD, inner_h + 2.0 * PAD)
        };
    }

    // Arrows between units, deduplicated, with their labels joined.
    let mut links: Vec<((usize, usize), Vec<String>)> = vec![];
    for e in &g.edges {
        let (Some(&a), Some(&b)) = (index.get(&e.from), index.get(&e.to)) else {
            continue;
        };
        let pair = (unit_of[a], unit_of[b]);
        if pair.0 == pair.1 {
            continue;
        }
        let label = e.label.trim().to_string();
        match links.iter_mut().find(|(p, _)| *p == pair) {
            Some((_, l)) => {
                if !label.is_empty() && !l.contains(&label) {
                    l.push(label)
                }
            }
            None => links.push((
                pair,
                if label.is_empty() {
                    vec![]
                } else {
                    vec![label]
                },
            )),
        }
    }
    let pairs: Vec<(usize, usize)> = links.iter().map(|(p, _)| *p).collect();
    let mut layer = layers(units.len(), &pairs);
    outside_first_or_last(&units, &mut layer);

    // Columns, ordered by boundary (so a boundary's groups sit together), then barycenter.
    let mut boundaries: Vec<String> = vec![];
    for u in &units {
        if !u.boundary.is_empty() && !boundaries.contains(&u.boundary) {
            boundaries.push(u.boundary.clone());
        }
    }
    let rank = |b: &str| boundaries.iter().position(|x| x == b).map_or(0, |p| p + 1);
    let cols = layer.iter().max().map_or(0, |m| m + 1);
    let mut row = vec![0f64; units.len()];
    let mut column: Vec<Vec<usize>> = Vec::with_capacity(cols);
    for c in 0..cols {
        let mut members: Vec<(usize, f64, usize)> = (0..units.len())
            .filter(|&u| layer[u] == c)
            .map(|u| {
                let preds: Vec<f64> = pairs
                    .iter()
                    .filter(|&&(a, b)| b == u && layer[a] < c)
                    .map(|&(a, _)| row[a])
                    .collect();
                let key = if preds.is_empty() {
                    u as f64
                } else {
                    preds.iter().sum::<f64>() / preds.len() as f64
                };
                (rank(&units[u].boundary), key, u)
            })
            .collect();
        members.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        for (r, &(_, _, u)) in members.iter().enumerate() {
            row[u] = r as f64;
        }
        column.push(members.into_iter().map(|(_, _, u)| u).collect());
    }

    // Positions: columns left to right, each centred on the tallest. Boundaries need room
    // around their groups, so the gaps leave it.
    let heights: Vec<f64> = column
        .iter()
        .map(|m| m.iter().map(|&u| units[u].h).sum::<f64>() + GAP_Y * (m.len().max(1) - 1) as f64)
        .collect();
    let tallest = heights.iter().cloned().fold(0.0, f64::max);
    let mut x = 0.0;
    for (c, members) in column.iter().enumerate() {
        let width = members.iter().map(|&u| units[u].w).fold(0.0, f64::max);
        let mut y = (tallest - heights[c]) / 2.0;
        for &u in members {
            units[u].x = x + (width - units[u].w) / 2.0;
            units[u].y = y;
            y += units[u].h + GAP_Y;
        }
        x += width + GAP_X;
    }

    let mut seed = 0u32;
    let mut out = vec![];
    let rect = |u: &Unit| (u.x, u.y, u.x + u.w, u.y + u.h);
    let overlaps = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| {
        a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
    };

    // Boundaries first, so they sit behind everything.
    for (k, name) in boundaries.iter().enumerate() {
        let inside: Vec<&Unit> = units.iter().filter(|u| &u.boundary == name).collect();
        let (x0, y0, x1, y1) = inside
            .iter()
            .map(|u| rect(u))
            .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, r| {
                (a.0.min(r.0), a.1.min(r.1), a.2.max(r.2), a.3.max(r.3))
            });
        let area = (
            x0 - BOUND_PAD,
            y0 - BOUND_HEAD,
            x1 + BOUND_PAD,
            y1 + BOUND_PAD,
        );
        if units
            .iter()
            .any(|u| &u.boundary != name && overlaps(area, rect(u)))
        {
            continue;
        }
        let id = format!("b{k}");
        let mut b = element(
            "rectangle",
            &id,
            (area.0, area.1, area.2 - area.0, area.3 - area.1),
            &mut seed,
        );
        set(
            &mut b,
            json!({ "strokeColor": "#495057", "strokeWidth": 2 }),
        );
        out.push(b);
        let mut title = text(&format!("{id}t"), None, name, 18.0, (0.0, 0.0), &mut seed);
        set(
            &mut title,
            json!({ "x": area.0 + 14.0, "y": area.1 + 10.0 }),
        );
        out.push(title);
    }

    // Groups as frames with a grey background, parts as tiles in a grid.
    let mut bound: HashMap<String, Vec<Value>> = HashMap::new();
    let anchor = |u: usize| {
        if units[u].name.is_empty() {
            format!("n{}", units[u].nodes[0])
        } else {
            format!("g{u}")
        }
    };
    let mut frames = vec![];
    for (u, unit) in units.iter().enumerate() {
        let frame = (!unit.name.is_empty()).then(|| format!("f{u}"));
        let (ox, oy) = if frame.is_some() {
            let mut bg = element(
                "rectangle",
                &format!("g{u}"),
                (unit.x, unit.y, unit.w, unit.h),
                &mut seed,
            );
            set(
                &mut bg,
                json!({ "backgroundColor": "#f1f3f5", "strokeColor": "#ced4da", "frameId": frame }),
            );
            out.push(bg);
            (unit.x + PAD, unit.y + PAD)
        } else {
            (unit.x, unit.y)
        };
        for (k, &i) in unit.nodes.iter().enumerate() {
            let (c, r) = ((k % unit.cols) as f64, (k / unit.cols) as f64);
            let (tx, ty) = (
                ox + c * (TILE_W + TILE_GAP),
                oy + r * (unit.tile_h + TILE_GAP),
            );
            let (shape, fill) = look(&nodes[i].kind);
            let id = format!("n{i}");
            let mut tile = element(shape, &id, (tx, ty, TILE_W, unit.tile_h), &mut seed);
            set(
                &mut tile,
                json!({ "backgroundColor": fill, "frameId": frame }),
            );
            if shape == "rectangle" {
                set(&mut tile, json!({ "roundness": { "type": 3 } }));
            }
            if nodes[i].kind == "external" {
                set(&mut tile, json!({ "strokeStyle": "dashed" }));
            }
            bound
                .entry(id.clone())
                .or_default()
                .push(json!({ "type": "text", "id": format!("{id}t") }));
            out.push(tile);
            let centre = (tx + TILE_W / 2.0, ty + unit.tile_h / 2.0);
            let mut t = text(
                &format!("{id}t"),
                Some(&id),
                &labels[i],
                FONT,
                centre,
                &mut seed,
            );
            set(&mut t, json!({ "frameId": frame }));
            out.push(t);
        }
        if let Some(f) = frame {
            let mut fr = element("frame", &f, (unit.x, unit.y, unit.w, unit.h), &mut seed);
            set(&mut fr, json!({ "name": unit.name, "strokeColor": "#bbb" }));
            frames.push(fr);
        }
    }

    // Arrows between units: right side to left side going forward; a link that skips columns
    // curves over the top so it doesn't cross the groups between.
    let top = units.iter().map(|u| u.y).fold(0.0, f64::min) - BOUND_HEAD;
    let mut lanes = 0.0;
    for (k, ((a, b), ls)) in links.iter().enumerate() {
        let (ua, ub) = (&units[*a], &units[*b]);
        let (pts, curved): (Vec<(f64, f64)>, bool) = if layer[*b] > layer[*a] {
            let s = (ua.x + ua.w, ua.y + ua.h / 2.0);
            let e = (ub.x, ub.y + ub.h / 2.0);
            if layer[*b] > layer[*a] + 1 {
                lanes += 1.0;
                (vec![s, ((s.0 + e.0) / 2.0, top - 18.0 * lanes), e], true)
            } else {
                (vec![s, e], false)
            }
        } else if layer[*b] == layer[*a] {
            let (s, e) = if ub.y > ua.y {
                ((ua.x + ua.w / 2.0, ua.y + ua.h), (ub.x + ub.w / 2.0, ub.y))
            } else {
                ((ua.x + ua.w / 2.0, ua.y), (ub.x + ub.w / 2.0, ub.y + ub.h))
            };
            (vec![s, e], false)
        } else {
            (
                vec![(ua.x, ua.y + ua.h / 2.0), (ub.x + ub.w, ub.y + ub.h / 2.0)],
                false,
            )
        };
        let (x0, y0) = pts[0];
        let rel: Vec<[f64; 2]> = pts.iter().map(|&(x, y)| [x - x0, y - y0]).collect();
        let span = |f: fn(&[f64; 2]) -> f64| {
            let v: Vec<f64> = rel.iter().map(f).collect();
            v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
        };
        let (w, h) = (span(|p| p[0]), span(|p| p[1]));
        let id = format!("e{k}");
        let mut arrow = element("arrow", &id, (x0, y0, w, h), &mut seed);
        let (sa, sb) = (anchor(*a), anchor(*b));
        set(
            &mut arrow,
            json!({
                "points": rel, "strokeWidth": 2, "strokeColor": "#343a40",
                "roundness": if curved { json!({ "type": 2 }) } else { Value::Null },
                "startBinding": { "elementId": sa, "focus": 0, "gap": 6 },
                "endBinding": { "elementId": sb, "focus": 0, "gap": 6 },
                "startArrowhead": null, "endArrowhead": "arrow", "lastCommittedPoint": null,
            }),
        );
        bound
            .entry(sa)
            .or_default()
            .push(json!({ "type": "arrow", "id": id }));
        bound
            .entry(sb)
            .or_default()
            .push(json!({ "type": "arrow", "id": id }));
        let label = short(&ls.join(", "));
        if label.is_empty() {
            out.push(arrow);
        } else {
            let tid = format!("{id}t");
            set(
                &mut arrow,
                json!({ "boundElements": [{ "type": "text", "id": tid }] }),
            );
            out.push(arrow);
            let mid = if pts.len() == 3 {
                pts[1]
            } else {
                ((pts[0].0 + pts[1].0) / 2.0, (pts[0].1 + pts[1].1) / 2.0)
            };
            out.push(text(&tid, Some(&id), &label, 13.0, mid, &mut seed));
        }
    }
    for el in &mut out {
        if let Some(b) = el["id"].as_str().and_then(|id| bound.get(id)) {
            el["boundElements"] = json!(b);
        }
    }
    out.extend(frames);

    let doc = json!({
        "type": "excalidraw", "version": 2, "source": "manny", "elements": out,
        "appState": { "viewBackgroundColor": "#ffffff", "gridSize": null }, "files": {},
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// True if `s` is an Excalidraw file: what the editor may save back.
pub fn is_file(s: &str) -> bool {
    serde_json::from_str::<Value>(s)
        .map(|v| v["type"] == "excalidraw" && v["elements"].is_array())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, kind: &str, group: &str, boundary: &str) -> Node {
        Node {
            id: id.into(),
            label: id.into(),
            kind: kind.into(),
            tech: String::new(),
            group: group.into(),
            boundary: boundary.into(),
            ..Default::default()
        }
    }
    fn edge(a: &str, b: &str, label: &str) -> Edge {
        Edge {
            from: a.into(),
            to: b.into(),
            label: label.into(),
        }
    }
    fn parse(g: &Graph) -> Vec<Value> {
        let v: Value = serde_json::from_str(&to_json(g)).unwrap();
        assert_eq!(v["type"], "excalidraw");
        v["elements"].as_array().unwrap().clone()
    }
    fn by_id<'a>(els: &'a [Value], id: &str) -> &'a Value {
        els.iter()
            .find(|e| e["id"] == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn wraps_and_shortens() {
        assert_eq!(
            wrap("Rust crate: health, packs, kb", 12),
            ["Rust crate:", "health,", "packs, kb"]
        );
        assert_eq!(short("REST"), "REST");
        assert!(short(&"x ".repeat(40)).ends_with('…'));
        assert_eq!(layers(3, &[(0, 1), (1, 2)]), vec![0, 1, 2]);
        assert_eq!(layers(2, &[(0, 1), (1, 0)]).len(), 2);
    }

    #[test]
    fn groups_become_frames_inside_boundaries() {
        let g = Graph {
            nodes: vec![
                node("user", "user", "", ""),
                node("web", "client", "Apps", "Cloud"),
                node("api", "service", "Apps", "Cloud"),
                node("db", "database", "Data", "Cloud"),
                node("api", "client", "", ""),
            ],
            edges: vec![
                edge("user", "web", "uses"),
                edge("web", "api", "REST"),
                edge("api", "db", "SQL"),
                edge("web", "db", "reads"),
                edge("api", "nowhere", "x"),
            ],
        };
        let els = parse(&g);
        let count = |t: &str| els.iter().filter(|e| e["type"] == t).count();
        assert_eq!(count("frame"), 2, "Apps and Data");
        assert_eq!(by_id(&els, "f1")["name"], "Apps");
        assert_eq!(by_id(&els, "n1")["frameId"], "f1", "web is in Apps");
        assert_eq!(by_id(&els, "b0t")["text"], "Cloud");
        // user->Apps and Apps->Data (twice, merged); web->api stays inside Apps.
        assert_eq!(count("arrow"), 2);
        let merged = els
            .iter()
            .find(|e| e["type"] == "text" && e["text"] == "SQL, reads");
        assert!(merged.is_some(), "labels of merged links are joined");
        let x = |id: &str| by_id(&els, id)["x"].as_f64().unwrap();
        assert!(
            x("n0") < x("g1") && x("g1") < x("g2"),
            "flows left to right"
        );
        assert!(is_file(&to_json(&g)));
        assert!(!is_file("{\"type\":\"other\"}") && !is_file("<mxfile/>"));
    }

    #[test]
    fn outside_parts_sit_beside_the_boundary() {
        let g = Graph {
            nodes: vec![
                node("dev", "user", "", ""),
                node("app", "client", "Apps", "Machine"),
                node("core", "service", "Core", "Machine"),
                node("db", "database", "Data", "Machine"),
                node("llm", "external", "", ""),
            ],
            edges: vec![
                edge("dev", "app", ""),
                edge("app", "core", ""),
                edge("core", "db", ""),
                edge("app", "llm", ""),
            ],
        };
        let els = parse(&g);
        let x = |id: &str| by_id(&els, id)["x"].as_f64().unwrap();
        assert!(
            x("n4") > x("g3"),
            "the outside service is right of every group"
        );
        assert_eq!(
            by_id(&els, "b0t")["text"],
            "Machine",
            "so the boundary is drawn"
        );
    }

    #[test]
    fn links_that_skip_columns_curve_over_the_top() {
        let g = Graph {
            nodes: vec![
                node("a", "", "", ""),
                node("b", "", "", ""),
                node("c", "", "", ""),
            ],
            edges: vec![edge("a", "b", ""), edge("b", "c", ""), edge("a", "c", "")],
        };
        let els = parse(&g);
        let around = by_id(&els, "e2");
        assert_eq!(around["points"].as_array().unwrap().len(), 3);
        assert_eq!(around["roundness"]["type"], 2);
        let peak = around["y"].as_f64().unwrap() + around["points"][1][1].as_f64().unwrap();
        assert!(peak < 0.0, "above the boxes");
    }
}
