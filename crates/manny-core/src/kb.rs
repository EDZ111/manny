//! The architecture knowledge base: openly licensed reference architectures and patterns,
//! downloaded to ~/.manny/kb and searched locally (BM25), so brainstorm proposals can build on
//! and cite them. Nothing is sent anywhere: the search runs on this machine.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

const DEFAULT_SOURCES: &str = include_str!("../../../assets/kb-sources.toml");

/// Licenses that allow reuse in derived work. NC/ND licenses are refused: hits end up in
/// project docs.
const OPEN_LICENSES: &[&str] = &[
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-SA-4.0",
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Unlicense",
];
const MAX_FILES: usize = 2000;
const CHUNK_CHARS: usize = 4000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub license: String,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default = "main")]
    pub branch: String,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
}

fn main() -> String {
    "main".into()
}

#[derive(Deserialize)]
struct SourceFile {
    #[serde(default)]
    source: Vec<Source>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chunk {
    pub source: String,
    pub title: String,
    pub url: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: String,
    pub title: String,
    pub license: String,
    /// Where it comes from, for attribution.
    pub home: String,
    pub chunks: usize,
    /// Empty when the last update worked.
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Index {
    /// Unix seconds of the last update; 0 if never.
    pub updated: u64,
    pub sources: Vec<SourceInfo>,
    pub chunks: Vec<Chunk>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub source: String,
    pub source_title: String,
    pub license: String,
    pub title: String,
    pub url: String,
    pub text: String,
    pub score: f64,
}

fn dir() -> Result<PathBuf> {
    Ok(crate::events::manny_home()
        .context("cannot find the home directory")?
        .join("kb"))
}

/// Built-in sources plus the user's ~/.manny/kb-sources.toml.
pub fn sources() -> Result<Vec<Source>> {
    let mut all = parse_sources(DEFAULT_SOURCES)?;
    if let Some(home) = crate::events::manny_home() {
        let user = home.join("kb-sources.toml");
        if let Ok(text) = std::fs::read_to_string(&user) {
            let mine = parse_sources(&text).with_context(|| format!("in {}", user.display()))?;
            all.retain(|s| !mine.iter().any(|m| m.id == s.id));
            all.extend(mine);
        }
    }
    Ok(all)
}

pub fn parse_sources(text: &str) -> Result<Vec<Source>> {
    let file: SourceFile = toml::from_str(text)?;
    for s in &file.source {
        if !OPEN_LICENSES.contains(&s.license.as_str()) {
            bail!(
                "source `{}` has license `{}`; use one that allows reuse: {}",
                s.id,
                s.license,
                OPEN_LICENSES.join(", ")
            );
        }
        match (&s.repo, &s.url) {
            (Some(_), None) if !s.include.is_empty() => {}
            (None, Some(u)) if u.starts_with("https://") => {}
            _ => bail!(
                "source `{}` needs either repo + include, or an https url",
                s.id
            ),
        }
    }
    Ok(file.source)
}

pub fn load() -> Index {
    dir()
        .ok()
        .and_then(|d| std::fs::read(d.join("index.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Downloads every source again. A source that fails keeps its previous chunks.
pub fn update() -> Result<Index> {
    let old = load();
    let mut index = Index {
        updated: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        ..Default::default()
    };
    for s in sources()? {
        let home = match (&s.repo, &s.url) {
            (Some(r), _) => format!("https://github.com/{r}"),
            (_, Some(u)) => u.clone(),
            _ => String::new(),
        };
        let mut info = SourceInfo {
            id: s.id.clone(),
            title: s.title.clone(),
            license: s.license.clone(),
            home,
            ..Default::default()
        };
        let got = match &s.repo {
            Some(repo) => fetch_repo(&s, repo),
            None => fetch_url(&s),
        };
        let chunks = match got {
            Ok(c) if !c.is_empty() => c,
            Ok(_) => {
                info.error = "no matching files".into();
                keep(&old, &s.id)
            }
            Err(e) => {
                info.error = format!("{e:#}");
                keep(&old, &s.id)
            }
        };
        info.chunks = chunks.len();
        index.chunks.extend(chunks);
        index.sources.push(info);
    }
    let d = dir()?;
    std::fs::create_dir_all(&d)?;
    std::fs::write(d.join("index.json"), serde_json::to_vec(&index)?)?;
    Ok(index)
}

fn keep(old: &Index, id: &str) -> Vec<Chunk> {
    old.chunks
        .iter()
        .filter(|c| c.source == id)
        .cloned()
        .collect()
}

fn get(url: &str) -> Result<String> {
    Ok(ureq::get(url)
        .call()
        .with_context(|| format!("cannot fetch {url}"))?
        .body_mut()
        .read_to_string()?)
}

fn fetch_repo(s: &Source, repo: &str) -> Result<Vec<Chunk>> {
    // shortcut: unauthenticated GitHub API (60 calls/hour, one per repo); fine for dozens of sources.
    let tree: serde_json::Value = serde_json::from_str(&get(&format!(
        "https://api.github.com/repos/{repo}/git/trees/{}?recursive=1",
        s.branch
    ))?)?;
    let mut globs = globset::GlobSetBuilder::new();
    for g in &s.include {
        globs.add(
            globset::GlobBuilder::new(g)
                .literal_separator(true)
                .build()?,
        );
    }
    let globs = globs.build()?;
    let paths: Vec<String> = tree["tree"]
        .as_array()
        .context("unexpected answer from GitHub")?
        .iter()
        .filter(|e| e["type"] == "blob")
        .filter_map(|e| e["path"].as_str())
        .filter(|p| globs.is_match(p))
        .take(MAX_FILES)
        .map(String::from)
        .collect();
    // Raw files in parallel: serverless-patterns alone has over a thousand.
    let lanes = 8;
    let chunks = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..lanes)
            .map(|lane| {
                let paths = &paths;
                scope.spawn(move || {
                    let mut out = Vec::new();
                    for p in paths.iter().skip(lane).step_by(lanes) {
                        let raw =
                            format!("https://raw.githubusercontent.com/{repo}/{}/{p}", s.branch);
                        // A missing or odd file is skipped, not fatal.
                        if let Ok(body) = get(&raw) {
                            out.extend(to_chunks(s, repo, p, &body));
                        }
                    }
                    out
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect::<Vec<_>>()
    });
    Ok(chunks)
}

fn fetch_url(s: &Source) -> Result<Vec<Chunk>> {
    let url = s.url.as_deref().unwrap_or_default();
    let body = get(url)?;
    let text = if body.trim_start().starts_with('<') {
        html_to_text(&body)
    } else {
        body
    };
    Ok(markdown_chunks(&s.id, &s.title, url, &text))
}

fn to_chunks(s: &Source, repo: &str, path: &str, body: &str) -> Vec<Chunk> {
    let (dir, _) = path.rsplit_once('/').unwrap_or(("", path));
    if path.ends_with(".json") {
        let tree_url = format!("https://github.com/{repo}/tree/{}/{dir}", s.branch);
        return pattern_chunk(&s.id, &tree_url, body).into_iter().collect();
    }
    let url = format!("https://github.com/{repo}/blob/{}/{path}", s.branch);
    let name = dir
        .rsplit('/')
        .next()
        .filter(|d| !d.is_empty())
        .unwrap_or(&s.title);
    markdown_chunks(&s.id, name, &url, body)
}

/// An AWS serverless-patterns example-pattern.json, as one chunk.
pub fn pattern_chunk(source: &str, url: &str, json: &str) -> Option<Chunk> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let title = v["title"].as_str()?.to_string();
    let lines = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut text = format!("{}\n", v["description"].as_str().unwrap_or_default());
    for l in lines(&v["introBox"]["text"]) {
        text.push_str(&l);
        text.push('\n');
    }
    for k in ["framework", "language"] {
        if let Some(x) = v[k].as_str() {
            text.push_str(&format!("{k}: {x}\n"));
        }
    }
    if let Some(bullets) = v["resources"]["bullets"].as_array() {
        for b in bullets {
            if let (Some(t), Some(l)) = (b["text"].as_str(), b["link"].as_str()) {
                text.push_str(&format!("- {t}: {l}\n"));
            }
        }
    }
    Some(Chunk {
        source: source.into(),
        title,
        url: url.into(),
        text,
    })
}

/// Splits Markdown at headings; each section becomes a chunk titled "doc › heading".
pub fn markdown_chunks(source: &str, doc: &str, url: &str, text: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut body = String::new();
    let mut in_code = false;
    let mut flush = |heading: &str, body: &mut String| {
        let t = body.trim();
        if t.len() > 40 {
            let title = if heading.is_empty() {
                doc.to_string()
            } else {
                format!("{doc} › {heading}")
            };
            for part in split_at_chars(t, CHUNK_CHARS) {
                out.push(Chunk {
                    source: source.into(),
                    title: title.clone(),
                    url: url.into(),
                    text: part,
                });
            }
        }
        body.clear();
    };
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        }
        let h = line.trim_start_matches('#');
        if !in_code && line.starts_with('#') && h.starts_with(' ') && line.len() - h.len() <= 3 {
            flush(&heading, &mut body);
            heading = h.trim().to_string();
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    flush(&heading, &mut body);
    out
}

fn split_at_chars(s: &str, max: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for para in s.split("\n\n") {
        if !cur.is_empty() && cur.len() + para.len() > max {
            parts.push(std::mem::take(&mut cur));
        }
        cur.push_str(para);
        cur.push_str("\n\n");
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts
}

// shortcut: crude tag stripping, enough for article text; use an HTML parser if pages look garbled.
fn html_to_text(html: &str) -> String {
    let mut html = html.to_string();
    for tag in ["script", "style"] {
        while let Some(i) = html.find(&format!("<{tag}")) {
            let close = format!("</{tag}>");
            let end = html[i..]
                .find(&close)
                .map_or(html.len(), |j| i + j + close.len());
            html.replace_range(i..end, " ");
        }
    }
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

const STOP: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "are", "you", "your", "can", "from", "use",
    "using", "into", "will", "not", "but", "how", "what", "when", "which", "also", "has", "have",
    "its", "all", "our", "was", "were", "they", "them", "then", "than", "more", "one", "any",
];

fn tokens(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() > 1)
        .map(|t| t.to_lowercase())
        .filter(|t| !STOP.contains(&t.as_str()))
}

/// The best `k` chunks for `query` by BM25; titles count double.
// shortcut: scores the whole index per query (~10k chunks, tens of ms); cache term stats if it grows.
pub fn search(index: &Index, query: &str, k: usize) -> Vec<Hit> {
    let q: Vec<String> = {
        let mut q: Vec<String> = tokens(query).collect();
        q.sort();
        q.dedup();
        q
    };
    if q.is_empty() || index.chunks.is_empty() {
        return Vec::new();
    }
    let docs: Vec<HashMap<String, f64>> = index
        .chunks
        .iter()
        .map(|c| {
            let mut tf: HashMap<String, f64> = HashMap::new();
            for t in tokens(&c.title) {
                *tf.entry(t).or_default() += 2.0;
            }
            for t in tokens(&c.text) {
                *tf.entry(t).or_default() += 1.0;
            }
            tf
        })
        .collect();
    let n = docs.len() as f64;
    let len = |d: &HashMap<String, f64>| d.values().sum::<f64>();
    let avg = docs.iter().map(len).sum::<f64>() / n;
    let idf: Vec<f64> = q
        .iter()
        .map(|t| {
            let df = docs.iter().filter(|d| d.contains_key(t)).count() as f64;
            ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
        })
        .collect();
    let (k1, b) = (1.2, 0.75);
    let mut scored: Vec<(f64, usize)> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let dl = len(d);
            let s = q
                .iter()
                .zip(&idf)
                .map(|(t, idf)| {
                    let f = d.get(t).copied().unwrap_or(0.0);
                    idf * f * (k1 + 1.0) / (f + k1 * (1.0 - b + b * dl / avg))
                })
                .sum::<f64>();
            (s, i)
        })
        .filter(|(s, _)| *s > 0.0)
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    // The same pattern often ships once per language; keep the best-scoring copy.
    let mut seen = std::collections::HashSet::new();
    scored
        .into_iter()
        .filter(|(_, i)| seen.insert(&index.chunks[*i].title))
        .take(k)
        .map(|(score, i)| {
            let c = &index.chunks[i];
            let src = index.sources.iter().find(|s| s.id == c.source);
            Hit {
                source: c.source.clone(),
                source_title: src.map(|s| s.title.clone()).unwrap_or_default(),
                license: src.map(|s| s.license.clone()).unwrap_or_default(),
                title: c.title.clone(),
                url: c.url.clone(),
                text: c.text.clone(),
                score,
            }
        })
        .collect()
}

/// Prompt section with the best references for `query`; empty without a knowledge base.
pub fn references(query: &str, k: usize) -> String {
    let hits = search(&load(), query, k);
    if hits.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "# Reference architectures\n\nFrom manny's knowledge base (openly licensed). Use them where they fit; \
         where you rely on one, list its URL under a \"References\" heading in ARCHITECTURE.md.\n",
    );
    for h in hits {
        let text: String = h.text.chars().take(1500).collect();
        s.push_str(&format!(
            "\n## {} ({}, {})\n{}\n\n{}\n",
            h.title, h.source_title, h.license, h.url, text
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_sources_parse() {
        assert!(parse_sources(DEFAULT_SOURCES).unwrap().len() >= 5);
        let nd = "[[source]]\nid='x'\ntitle='x'\nlicense='CC-BY-NC-ND-4.0'\nurl='https://x'";
        assert!(parse_sources(nd)
            .unwrap_err()
            .to_string()
            .contains("allows reuse"));
        let no_url = "[[source]]\nid='x'\ntitle='x'\nlicense='MIT'\nurl='http://x'";
        assert!(parse_sources(no_url).is_err());
    }

    #[test]
    fn chunks_markdown_by_heading() {
        let md = "# Primer\nintro text that is long enough to keep as its own chunk ok\n\
                  ## Caching\nPut a cache in front of the database to cut read latency a lot.\n\
                  ```\n# not a heading\n```\n";
        let c = markdown_chunks("s", "doc", "https://u", md);
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].title, "doc › Caching");
        assert!(c[1].text.contains("# not a heading"));
    }

    #[test]
    fn reads_serverless_pattern() {
        let j = r#"{"title":"SQS to Lambda","description":"Queue consumer","introBox":{"text":["Lambda polls the queue."]},
                    "resources":{"bullets":[{"text":"Docs","link":"https://d"}]}}"#;
        let c = pattern_chunk("p", "https://u", j).unwrap();
        assert_eq!(c.title, "SQS to Lambda");
        assert!(c.text.contains("Lambda polls the queue.") && c.text.contains("- Docs: https://d"));
    }

    #[test]
    fn ranks_relevant_chunks_first() {
        let chunk = |t: &str, x: &str| Chunk {
            source: "s".into(),
            title: t.into(),
            url: "u".into(),
            text: x.into(),
        };
        let index = Index {
            chunks: vec![
                chunk("Sharding", "Split a database across servers by key."),
                chunk(
                    "Queue",
                    "Use a message queue to decouple producers and consumers.",
                ),
                chunk("Cache", "Cache database reads in Redis."),
            ],
            ..Default::default()
        };
        let hits = search(&index, "message queue for producers", 2);
        assert_eq!(hits[0].title, "Queue");
        assert!(search(&index, "the and", 3).is_empty());
    }

    #[test]
    fn strips_html() {
        let t = html_to_text(
            "<html><style>p{}</style><p>Event &amp; queue</p><script>x()</script></html>",
        );
        assert!(t.contains("Event & queue") && !t.contains("x()") && !t.contains("p{}"));
    }
}
