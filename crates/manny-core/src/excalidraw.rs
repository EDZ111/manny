//! System diagrams as Excalidraw files. The LLM lists parts and connections ([`Graph`]); manny
//! lays them out left to right (LLMs place boxes badly by coordinates) and writes a
//! `.excalidraw` file that the dashboard shows and edits, and excalidraw.com opens too.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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

const W: f64 = 180.0;
const H: f64 = 80.0;
const GAP_X: f64 = 120.0;
const GAP_Y: f64 = 50.0;
const FONT: f64 = 16.0;
const SMALL: f64 = 14.0;

/// Shape and fill per kind, from Excalidraw's own palette.
fn look(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "user" => ("ellipse", "#e9ecef", "solid"),
        "client" => ("rectangle", "#a5d8ff", "solid"),
        "database" => ("rectangle", "#ffec99", "solid"),
        "queue" => ("rectangle", "#ffd8a8", "solid"),
        "storage" => ("rectangle", "#e9ecef", "solid"),
        "external" => ("rectangle", "#d0bfff", "dashed"),
        _ => ("rectangle", "#b2f2bb", "solid"),
    }
}

/// Column per node: the longest path from a node with no incoming edge. Cycles stop growing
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

/// Fields every Excalidraw element has; the editor fills in the rest when it loads the file.
fn element(kind: &str, id: &str, x: f64, y: f64, w: f64, h: f64, seed: usize) -> Value {
    json!({
        "type": kind, "id": id, "x": x, "y": y, "width": w, "height": h, "angle": 0,
        "strokeColor": "#1e1e1e", "backgroundColor": "transparent", "fillStyle": "solid",
        "strokeWidth": 2, "strokeStyle": "solid", "roughness": 1, "opacity": 100,
        "groupIds": [], "frameId": null, "roundness": null, "seed": seed + 1, "version": 1,
        "versionNonce": seed + 1, "isDeleted": false, "boundElements": [], "updated": 1,
        "link": null, "locked": false,
    })
}

/// A label bound to a shape or an arrow, so it moves with it.
fn text(id: &str, container: &str, s: &str, size: f64, cx: f64, cy: f64, seed: usize) -> Value {
    let lines = s.lines().count().max(1) as f64;
    let w = s.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * size * 0.55;
    let h = lines * size * 1.25;
    let mut t = element("text", id, cx - w / 2.0, cy - h / 2.0, w, h, seed);
    let extra = json!({
        "text": s, "originalText": s, "fontSize": size, "fontFamily": 5, "textAlign": "center",
        "verticalAlign": "middle", "containerId": container, "autoResize": true, "lineHeight": 1.25,
    });
    t.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    t
}

/// The Excalidraw file for a graph. Edges to unknown nodes and duplicate node ids are dropped.
// shortcut: one barycenter pass orders each column and there are no groups; add more passes
// (or boundaries) if real diagrams cross edges a lot.
pub fn to_json(g: &Graph) -> String {
    let mut index = HashMap::new();
    let mut nodes = vec![];
    for n in &g.nodes {
        if !n.id.is_empty() && !index.contains_key(&n.id) {
            index.insert(n.id.clone(), nodes.len());
            nodes.push(n);
        }
    }
    let edges: Vec<(usize, usize, &str)> = g
        .edges
        .iter()
        .filter_map(|e| Some((*index.get(&e.from)?, *index.get(&e.to)?, e.label.as_str())))
        .filter(|&(a, b, _)| a != b)
        .collect();
    let pairs: Vec<(usize, usize)> = edges.iter().map(|&(a, b, _)| (a, b)).collect();
    let layer = layers(nodes.len(), &pairs);
    let cols = layer.iter().max().map_or(0, |m| m + 1);
    let mut column: Vec<Vec<usize>> = Vec::with_capacity(cols);
    let mut row = vec![0f64; nodes.len()];
    for c in 0..cols {
        let mut members: Vec<(f64, usize)> = (0..nodes.len())
            .filter(|&i| layer[i] == c)
            .map(|i| {
                let preds: Vec<f64> = pairs
                    .iter()
                    .filter(|&&(a, b)| b == i && layer[a] < c)
                    .map(|&(a, _)| row[a])
                    .collect();
                let key = if preds.is_empty() {
                    i as f64
                } else {
                    preds.iter().sum::<f64>() / preds.len() as f64
                };
                (key, i)
            })
            .collect();
        members.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (r, &(_, i)) in members.iter().enumerate() {
            row[i] = r as f64;
        }
        column.push(members.into_iter().map(|(_, i)| i).collect());
    }
    let tallest = column.iter().map(Vec::len).max().unwrap_or(0) as f64;

    // Box of each node: x, y (top left).
    let mut at = vec![(0.0, 0.0); nodes.len()];
    for (c, members) in column.iter().enumerate() {
        let offset = (tallest - members.len() as f64) * (H + GAP_Y) / 2.0;
        for (r, &i) in members.iter().enumerate() {
            at[i] = (c as f64 * (W + GAP_X), offset + r as f64 * (H + GAP_Y));
        }
    }

    let mut out = vec![];
    let mut seed = 0;
    let mut bound: Vec<Vec<Value>> = vec![vec![]; nodes.len()];
    let mut arrows = vec![];
    let mut lanes = 0.0;
    for (k, &(a, b, label)) in edges.iter().enumerate() {
        let id = format!("e{k}");
        let ((ax, ay), (bx, by)) = (at[a], at[b]);
        let (ay, by) = (ay + H / 2.0, by + H / 2.0);
        // Left to right: out the right side, in the left. An edge that skips columns would run
        // through the boxes between, so it takes its own lane above the diagram.
        let pts: Vec<(f64, f64)> = if layer[b] > layer[a] {
            let (sx, ex) = (ax + W, bx);
            if layer[b] > layer[a] + 1 {
                lanes += 1.0;
                let lane = -GAP_Y * lanes;
                let (m1, m2) = (sx + GAP_X / 2.0, ex - GAP_X / 2.0);
                vec![
                    (sx, ay),
                    (m1, ay),
                    (m1, lane),
                    (m2, lane),
                    (m2, by),
                    (ex, by),
                ]
            } else if (ay - by).abs() < 1.0 {
                vec![(sx, ay), (ex, by)]
            } else {
                let m = sx + GAP_X / 2.0;
                vec![(sx, ay), (m, ay), (m, by), (ex, by)]
            }
        } else {
            // Backwards (a cycle) or within a column: straight, centre to centre edges.
            vec![(ax + W / 2.0, ay + H / 2.0), (bx + W / 2.0, by - H / 2.0)]
        };
        let (x0, y0) = pts[0];
        let rel: Vec<[f64; 2]> = pts.iter().map(|&(x, y)| [x - x0, y - y0]).collect();
        let minx = rel.iter().map(|p| p[0]).fold(0.0, f64::min);
        let miny = rel.iter().map(|p| p[1]).fold(0.0, f64::min);
        let w = rel.iter().map(|p| p[0]).fold(0.0, f64::max) - minx;
        let h = rel.iter().map(|p| p[1]).fold(0.0, f64::max) - miny;
        seed += 1;
        let mut arrow = element("arrow", &id, x0, y0, w, h, seed);
        let bind = |n: usize| json!({ "elementId": format!("n{n}"), "focus": 0, "gap": 4 });
        let o = arrow.as_object_mut().unwrap();
        o.insert("points".into(), json!(rel));
        o.insert("startBinding".into(), bind(a));
        o.insert("endBinding".into(), bind(b));
        o.insert("startArrowhead".into(), Value::Null);
        o.insert("endArrowhead".into(), json!("arrow"));
        o.insert("lastCommittedPoint".into(), Value::Null);
        bound[a].push(json!({ "type": "arrow", "id": id }));
        bound[b].push(json!({ "type": "arrow", "id": id }));
        let label = label.trim();
        if label.is_empty() {
            arrows.push(arrow);
        } else {
            let tid = format!("{id}t");
            o.insert(
                "boundElements".into(),
                json!([{ "type": "text", "id": tid }]),
            );
            arrows.push(arrow);
            // On the middle segment, where the lines of a fan-out are apart.
            let mid = pts.len() / 2;
            let ((px, py), (qx, qy)) = (pts[mid - 1], pts[mid]);
            seed += 1;
            arrows.push(text(
                &tid,
                &id,
                label,
                SMALL,
                (px + qx) / 2.0,
                (py + qy) / 2.0,
                seed,
            ));
        }
    }

    for (i, n) in nodes.iter().enumerate() {
        let (shape, fill, stroke) = look(&n.kind);
        let (x, y) = at[i];
        seed += 1;
        let id = format!("n{i}");
        let mut el = element(shape, &id, x, y, W, H, seed);
        let o = el.as_object_mut().unwrap();
        o.insert("backgroundColor".into(), json!(fill));
        o.insert("strokeStyle".into(), json!(stroke));
        if shape == "rectangle" {
            o.insert("roundness".into(), json!({ "type": 3 }));
        }
        let tid = format!("{id}t");
        let mut b = vec![json!({ "type": "text", "id": tid })];
        b.append(&mut bound[i]);
        o.insert("boundElements".into(), json!(b));
        let label = if n.tech.trim().is_empty() {
            n.label.clone()
        } else {
            format!("{}\n{}", n.label, n.tech.trim())
        };
        out.push(el);
        seed += 1;
        out.push(text(
            &tid,
            &id,
            &label,
            FONT,
            x + W / 2.0,
            y + H / 2.0,
            seed,
        ));
    }
    out.extend(arrows);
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

    fn node(id: &str, kind: &str) -> Node {
        Node {
            id: id.into(),
            label: id.into(),
            kind: kind.into(),
            tech: String::new(),
        }
    }
    fn edge(a: &str, b: &str) -> Edge {
        Edge {
            from: a.into(),
            to: b.into(),
            label: format!("{a} to {b}"),
        }
    }
    fn parse(g: &Graph) -> Vec<Value> {
        let v: Value = serde_json::from_str(&to_json(g)).unwrap();
        assert_eq!(v["type"], "excalidraw");
        v["elements"].as_array().unwrap().clone()
    }
    fn by_id<'a>(els: &'a [Value], id: &str) -> &'a Value {
        els.iter().find(|e| e["id"] == id).unwrap()
    }

    #[test]
    fn lays_out_left_to_right_and_survives_cycles() {
        assert_eq!(layers(3, &[(0, 1), (1, 2)]), vec![0, 1, 2]);
        assert_eq!(layers(2, &[(0, 1), (1, 0)]).len(), 2);
        let g = Graph {
            nodes: vec![
                node("web", "client"),
                node("api", ""),
                node("db", "database"),
            ],
            edges: vec![edge("web", "api"), edge("api", "db"), edge("db", "web")],
        };
        let els = parse(&g);
        let x = |id: &str| by_id(&els, id)["x"].as_f64().unwrap();
        assert!(x("n0") < x("n1") && x("n1") < x("n2"));
    }

    #[test]
    fn binds_labels_and_drops_bad_edges() {
        let g = Graph {
            nodes: vec![
                Node {
                    tech: "Laravel <12>".into(),
                    ..node("api", "service")
                },
                node("db", "database"),
                node("api", "client"),
            ],
            edges: vec![edge("api", "db"), edge("api", "nowhere")],
        };
        let els = parse(&g);
        assert_eq!(els.iter().filter(|e| e["type"] == "rectangle").count(), 2);
        assert_eq!(els.iter().filter(|e| e["type"] == "arrow").count(), 1);
        assert_eq!(by_id(&els, "n0t")["text"], "api\nLaravel <12>");
        assert_eq!(by_id(&els, "n0t")["containerId"], "n0");
        let arrow = by_id(&els, "e0");
        assert_eq!(arrow["startBinding"]["elementId"], "n0");
        assert_eq!(arrow["endBinding"]["elementId"], "n1");
        assert_eq!(by_id(&els, "e0t")["containerId"], "e0");
        assert!(is_file(&to_json(&g)));
        assert!(!is_file("{\"type\":\"other\"}") && !is_file("<mxfile/>"));
    }

    #[test]
    fn edges_that_skip_columns_go_around() {
        let g = Graph {
            nodes: vec![node("a", ""), node("b", ""), node("c", "")],
            edges: vec![edge("a", "b"), edge("b", "c"), edge("a", "c")],
        };
        let els = parse(&g);
        let around = by_id(&els, "e2");
        let pts = around["points"].as_array().unwrap();
        assert_eq!(pts.len(), 6, "a->c gets a lane: {around}");
        let top = around["y"].as_f64().unwrap() + pts[2][1].as_f64().unwrap();
        assert!(top < 0.0, "the lane runs above the boxes");
        assert_eq!(by_id(&els, "e0")["points"].as_array().unwrap().len(), 2);
    }
}
