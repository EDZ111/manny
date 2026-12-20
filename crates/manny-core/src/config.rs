use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const FILE: &str = "manny.toml";
/// Global rules, MCP servers and plugins merged into every project: ~/.manny/global.toml.
pub const GLOBAL_FILE: &str = "global.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub project: Project,
    #[serde(default)]
    pub agents: Agents,
    #[serde(default)]
    pub rules: Rules,
    #[serde(default)]
    pub paths: Paths,
    #[serde(default)]
    pub commands: Commands,
    /// MCP servers by name, written to every enabled agent's config.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp: BTreeMap<String, McpServer>,
    #[serde(default)]
    pub plugins: Plugins,
    /// Which parts of ~/.manny/global.toml this project takes. Absent: all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global: Option<GlobalImport>,
}

/// A project's pick from the global config. Picks stay live: edits to an imported section or
/// item reach the project on its next sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GlobalImport {
    /// Advisory rules.
    pub rules: bool,
    /// Protected and create-only paths.
    pub paths: bool,
    /// Blocked and verify commands.
    pub commands: bool,
    /// Global MCP server names to take; "*" means all.
    pub mcp: Vec<String>,
    /// Global plugins and extensions to take; "*" means all.
    pub plugins: Vec<String>,
}

impl Default for GlobalImport {
    fn default() -> Self {
        GlobalImport {
            rules: true,
            paths: true,
            commands: true,
            mcp: vec!["*".into()],
            plugins: vec!["*".into()],
        }
    }
}

impl GlobalImport {
    fn takes(list: &[String], item: &str) -> bool {
        list.iter().any(|x| x == "*" || x == item)
    }
}

/// What ~/.manny/global.toml may hold: the parts of manny.toml that make sense for every project.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Global {
    pub rules: Rules,
    pub paths: Paths,
    pub commands: Commands,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp: BTreeMap<String, McpServer>,
    pub plugins: Plugins,
}

/// Either a local command (stdio) or a remote `url` (streamable HTTP). Secrets are never stored:
/// `env` and `bearer_token_env` name environment variables the agent reads at run time.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpServer {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Environment variable names passed through to the server.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Environment variable holding a bearer token for a remote server.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bearer_token_env: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Plugins {
    /// Claude Code plugins as `name@marketplace`, enabled in .claude/settings.json.
    pub claude: Vec<String>,
    /// Claude Code marketplaces: name -> GitHub `owner/repo` or a git URL.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub marketplaces: BTreeMap<String, String>,
    /// Gemini CLI extensions (GitHub URL or path). Gemini installs these per user, so manny
    /// only lists the install commands.
    pub gemini: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The project brief agents should read first, e.g. docs/PROJECT.md.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub brief: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Agents {
    pub claude: bool,
    pub codex: bool,
    pub gemini: bool,
}

impl Default for Agents {
    fn default() -> Self {
        Agents {
            claude: true,
            codex: true,
            gemini: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    pub advisory: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paths {
    pub protected: Vec<String>,
    pub create_only: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Commands {
    pub blocked: Vec<String>,
    pub verify: Vec<String>,
}

/// Returns the config with the global file merged in, and the raw text the lock hashes:
/// manny.toml plus global.toml, so editing either one asks for a sync.
pub fn load(root: &Path) -> Result<(Config, String)> {
    let path = root.join(FILE);
    let mut raw = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}; run `manny init` first", path.display()))?;
    let mut cfg: Config =
        toml::from_str(&raw).with_context(|| format!("invalid {}", path.display()))?;
    cfg.validate()
        .with_context(|| format!("invalid {}", path.display()))?;
    let (global, global_raw) = load_global()?;
    if !global_raw.is_empty() {
        cfg.merge(global);
        raw.push_str("\n# global.toml\n");
        raw.push_str(&global_raw);
    }
    Ok((cfg, raw))
}

pub fn global_path() -> Option<std::path::PathBuf> {
    crate::events::manny_home().map(|h| h.join(GLOBAL_FILE))
}

/// The global config and its raw text ("" when there is no file).
pub fn load_global() -> Result<(Global, String)> {
    let Some(path) = global_path() else {
        return Ok(Default::default());
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let g: Global = toml::from_str(&raw).with_context(|| format!("invalid {}", path.display()))?;
    validate_extras(&g.mcp, &g.plugins).with_context(|| format!("invalid {}", path.display()))?;
    Ok((g, raw))
}

/// Validates and writes the global config.
pub fn save_global(g: &Global) -> Result<()> {
    validate_extras(&g.mcp, &g.plugins)?;
    let path = global_path().context("cannot find the home directory")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, toml::to_string(g)?)?;
    Ok(())
}

fn push_new(to: &mut Vec<String>, from: Vec<String>) {
    for v in from {
        if !to.contains(&v) {
            to.push(v);
        }
    }
}

impl Config {
    /// Merges the parts of the global config this project imports ([global]). Global entries
    /// come after the project's; a project MCP server or marketplace with the same name wins.
    pub fn merge(&mut self, g: Global) {
        let pick = self.global.clone().unwrap_or_default();
        if pick.rules {
            push_new(&mut self.rules.advisory, g.rules.advisory);
        }
        if pick.paths {
            push_new(&mut self.paths.protected, g.paths.protected);
            push_new(&mut self.paths.create_only, g.paths.create_only);
        }
        if pick.commands {
            push_new(&mut self.commands.blocked, g.commands.blocked);
            push_new(&mut self.commands.verify, g.commands.verify);
        }
        let plugin = |p: &String| GlobalImport::takes(&pick.plugins, p);
        let claude: Vec<String> = g.plugins.claude.into_iter().filter(plugin).collect();
        // A marketplace comes along only for the imported plugins that need it.
        for (k, v) in g.plugins.marketplaces {
            if claude.iter().any(|p| p.ends_with(&format!("@{k}"))) {
                self.plugins.marketplaces.entry(k).or_insert(v);
            }
        }
        push_new(&mut self.plugins.claude, claude);
        push_new(
            &mut self.plugins.gemini,
            g.plugins.gemini.into_iter().filter(plugin).collect(),
        );
        for (k, v) in g.mcp {
            if GlobalImport::takes(&pick.mcp, &k) {
                self.mcp.entry(k).or_insert(v);
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_extras(&self.mcp, &self.plugins)
    }
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn is_env_name(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Names end up as JSON/TOML keys in generated files, and env names inside `${...}`, so both
/// are restricted to plain characters.
pub fn validate_extras(mcp: &BTreeMap<String, McpServer>, plugins: &Plugins) -> Result<()> {
    for (name, s) in mcp {
        if !is_name(name) {
            bail!("MCP server name `{name}` may only use letters, digits, '-', '_' and '.'");
        }
        match (s.command.is_empty(), s.url.is_empty()) {
            (false, true) if s.bearer_token_env.is_empty() => {}
            (false, true) => {
                bail!("MCP server `{name}`: bearer_token_env is only for a url server")
            }
            (true, false) if s.args.is_empty() && s.env.is_empty() => {
                if !s.url.starts_with("https://") && !s.url.starts_with("http://") {
                    bail!("MCP server `{name}`: url must start with http:// or https://");
                }
            }
            (true, false) => {
                bail!("MCP server `{name}`: args and env are only for a command server")
            }
            _ => bail!("MCP server `{name}` needs exactly one of command or url"),
        }
        for v in s
            .env
            .iter()
            .chain(Some(&s.bearer_token_env).filter(|v| !v.is_empty()))
        {
            if !is_env_name(v) {
                bail!("MCP server `{name}`: `{v}` is not an environment variable name (store names, never values)");
            }
        }
    }
    for p in &plugins.claude {
        match p.split_once('@') {
            Some((n, m)) if is_name(n) && is_name(m) => {}
            _ => bail!("Claude plugin `{p}` must look like name@marketplace"),
        }
    }
    for (name, source) in &plugins.marketplaces {
        if !is_name(name) {
            bail!("marketplace name `{name}` may only use letters, digits, '-', '_' and '.'");
        }
        if source.trim().is_empty() || source.chars().any(char::is_whitespace) {
            bail!("marketplace `{name}` needs a GitHub owner/repo or a git URL");
        }
    }
    Ok(())
}

/// The nearest directory at or above `start` that holds a manny.toml.
pub fn find_root(start: &Path) -> Option<std::path::PathBuf> {
    start
        .ancestors()
        .find(|d| d.join(FILE).is_file())
        .map(Path::to_path_buf)
}

/// Adds values to lists in manny.toml, e.g. `("paths", "protected", &[".env"])`. Skips values
/// already present and keeps comments and formatting. Restores the file if the result won't load.
pub fn add_to_lists(root: &Path, additions: &[(&str, &str, &[String])]) -> Result<()> {
    edit_lists(root, additions, &[])
}

/// Removes, then adds, values in manny.toml lists, like [`add_to_lists`]. Removing a value the
/// project doesn't list (e.g. one inherited from global.toml) is an error, so nothing is silently
/// left in force.
pub fn edit_lists(
    root: &Path,
    additions: &[(&str, &str, &[String])],
    removals: &[(&str, &str, &[String])],
) -> Result<()> {
    let path = root.join(FILE);
    let before = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let mut doc: toml_edit::DocumentMut = before.parse().context("invalid manny.toml")?;
    for (table, key, values) in removals {
        for v in values.iter() {
            let arr = doc
                .get_mut(table)
                .and_then(|t| t.get_mut(key))
                .and_then(|i| i.as_array_mut());
            let at = arr
                .as_ref()
                .and_then(|a| a.iter().position(|x| x.as_str() == Some(v.as_str())));
            match (arr, at) {
                (Some(a), Some(i)) => {
                    a.remove(i);
                }
                _ => bail!("[{table}] {key} in manny.toml has no `{v}` (is it from global.toml?)"),
            }
        }
    }
    for (table, key, values) in additions {
        let item = &mut doc[table][key];
        if item.is_none() {
            *item = toml_edit::value(toml_edit::Array::new());
        }
        let arr = item
            .as_array_mut()
            .with_context(|| format!("[{table}] {key} in manny.toml is not a list"))?;
        for v in values.iter() {
            if !arr.iter().any(|x| x.as_str() == Some(v.as_str())) {
                arr.push(v.as_str());
            }
        }
    }
    std::fs::write(&path, doc.to_string())?;
    // Policy::new compiles the globs, so a bad pattern is caught here too.
    if let Err(e) = load(root).and_then(|(cfg, _)| crate::policy::Policy::new(&cfg).map(|_| ())) {
        std::fs::write(&path, before)?;
        return Err(e.context("manny.toml was left unchanged"));
    }
    Ok(())
}
