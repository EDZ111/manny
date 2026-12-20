//! System diagrams as draw.io files. The LLM lists parts and connections ([`Graph`]); manny lays
//! them out left to right (LLMs place boxes badly by coordinates) and writes an uncompressed
//! `.drawio` file that draw.io, its desktop app, VS Code and GitHub all open and edit.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Write;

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

const W: i64 = 170;
const H: i64 = 70;
const GAP_X: i64 = 110;
const GAP_Y: i64 = 50;

fn style(kind: &str) -> (&'static str, i64, i64) {
    match kind {
        "user" => ("shape=umlActor;verticalLabelPosition=bottom;verticalAlign=top;html=1;fillColor=#f5f5f5;strokeColor=#666666;", 36, 60),
        "client" => ("rounded=1;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf;", W, H),
        "database" => ("shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;size=12;fillColor=#fff2cc;strokeColor=#d6b656;", W, H + 10),
        "queue" => ("shape=process;whiteSpace=wrap;html=1;size=0.08;fillColor=#ffe6cc;strokeColor=#d79b00;", W, H),
        "storage" => ("shape=document;whiteSpace=wrap;html=1;boundedLbl=1;size=0.2;fillColor=#f5f5f5;strokeColor=#666666;", W, H),
        "external" => ("ellipse;shape=cloud;whiteSpace=wrap;html=1;fillColor=#e1d5e7;strokeColor=#9673a6;", W, H + 20),
        _ => ("rounded=1;whiteSpace=wrap;html=1;fillColor=#d5e8d4;strokeColor=#82b366;", W, H),
    }
}

/// Escapes text for an XML attribute. Labels are HTML (html=1), so user text is escaped twice:
/// once as HTML, then the whole label as XML.
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "&#xa;")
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

/// The draw.io file for a graph. Edges to unknown nodes and duplicate node ids are dropped.
// shortcut: one barycenter pass orders each column; add more passes (or groups/boundaries) if
// real diagrams cross edges a lot.
pub fn to_xml(g: &Graph) -> String {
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
                    .filter(|&&(_, b)| b == i)
                    .filter(|&&(a, _)| layer[a] < c)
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
    let tallest = column.iter().map(Vec::len).max().unwrap_or(0) as i64;

    let mut s = String::from(
        "<mxfile host=\"manny\">\n  <diagram id=\"system\" name=\"System\">\n    <mxGraphModel grid=\"1\" gridSize=\"10\" guides=\"1\" connect=\"1\" arrows=\"1\" page=\"0\" math=\"0\" shadow=\"0\">\n      <root>\n        <mxCell id=\"0\" />\n        <mxCell id=\"1\" parent=\"0\" />\n",
    );
    for (c, members) in column.iter().enumerate() {
        let offset = (tallest - members.len() as i64) * (H + GAP_Y) / 2;
        for (r, &i) in members.iter().enumerate() {
            let n = nodes[i];
            let (st, w, h) = style(&n.kind);
            let x = c as i64 * (W + GAP_X) + (W - w) / 2;
            let y = offset + r as i64 * (H + GAP_Y) + (H - h) / 2;
            let html = |t: &str| xml(t).replace("&#xa;", "<br>");
            let label = if n.tech.trim().is_empty() {
                format!("<b>{}</b>", html(&n.label))
            } else {
                format!("<b>{}</b><br><i>{}</i>", html(&n.label), html(&n.tech))
            };
            let _ = writeln!(
                s,
                "        <mxCell id=\"n{i}\" value=\"{}\" style=\"{st}\" vertex=\"1\" parent=\"1\">\n          <mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\" />\n        </mxCell>",
                xml(&label)
            );
        }
    }
    let mut lanes = 0;
    for (k, &(a, b, label)) in edges.iter().enumerate() {
        // An edge that skips columns would run through the boxes between, so it
        // takes its own lane above the diagram instead.
        let points = if layer[b] > layer[a] + 1 {
            lanes += 1;
            let lane = -GAP_Y * lanes;
            let from = layer[a] as i64 * (W + GAP_X) + W + GAP_X / 2;
            let to = layer[b] as i64 * (W + GAP_X) - GAP_X / 2;
            format!("<Array as=\"points\"><mxPoint x=\"{from}\" y=\"{lane}\" /><mxPoint x=\"{to}\" y=\"{lane}\" /></Array>")
        } else {
            String::new()
        };
        // Left to right: out the right side, in the left, so no edge cuts through its column.
        let sides = if layer[b] > layer[a] {
            "exitX=1;exitY=0.5;exitDx=0;exitDy=0;entryX=0;entryY=0.5;entryDx=0;entryDy=0;"
        } else {
            ""
        };
        let _ = writeln!(
            s,
            "        <mxCell id=\"e{k}\" value=\"{}\" style=\"edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;endArrow=block;fontSize=11;labelBackgroundColor=#ffffff;{sides}\" edge=\"1\" parent=\"1\" source=\"n{a}\" target=\"n{b}\">\n          <mxGeometry relative=\"1\" as=\"geometry\">{points}</mxGeometry>\n        </mxCell>",
            xml(&xml(label))
        );
    }
    s.push_str("      </root>\n    </mxGraphModel>\n  </diagram>\n</mxfile>\n");
    s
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
    fn edge(from: &str, to: &str) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            label: String::new(),
        }
    }

    #[test]
    fn lays_out_left_to_right_and_survives_cycles() {
        assert_eq!(layers(3, &[(0, 1), (1, 2)]), [0, 1, 2]);
        assert_eq!(layers(3, &[(0, 1), (1, 2), (2, 1)]).len(), 3);
        assert_eq!(layers(2, &[(0, 0)]), [0, 0]);
    }

    #[test]
    fn edges_that_skip_columns_go_around() {
        let g = Graph {
            nodes: vec![node("a", ""), node("b", ""), node("c", "")],
            edges: vec![edge("a", "b"), edge("b", "c"), edge("a", "c")],
        };
        let x = to_xml(&g);
        assert_eq!(
            x.matches("as=\"points\"").count(),
            1,
            "only a->c skips a column: {x}"
        );
        assert!(x.contains("y=\"-50\""), "above the boxes: {x}");
    }

    #[test]
    fn writes_escaped_drawio_and_drops_bad_edges() {
        let g = Graph {
            nodes: vec![
                node("web", "client"),
                Node {
                    tech: "<script>alert(1)</script> & co".into(),
                    ..node("api", "service")
                },
                node("db", "database"),
                node("api", "service"),
            ],
            edges: vec![
                edge("web", "api"),
                edge("api", "db"),
                edge("api", "nowhere"),
            ],
        };
        let x = to_xml(&g);
        assert!(x.starts_with("<mxfile"));
        assert_eq!(x.matches("vertex=\"1\"").count(), 3, "duplicate id dropped");
        assert_eq!(
            x.matches("edge=\"1\"").count(),
            2,
            "edge to unknown node dropped"
        );
        assert!(x.contains("shape=cylinder3"));
        assert!(!x.contains("<script>"));
        assert!(
            x.contains("&amp;lt;script&amp;gt;"),
            "HTML-escaped, then XML-escaped: {x}"
        );
        // web, api, db sit in columns 0, 1, 2.
        assert!(
            x.contains("id=\"n0\"")
                && x.contains("x=\"0\"")
                && x.contains("x=\"280\"")
                && x.contains("x=\"560\"")
        );
    }
}
