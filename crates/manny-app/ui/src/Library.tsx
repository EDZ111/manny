import { useCallback, useEffect, useState } from "react";
import {
  deleteTemplate,
  library,
  saveGlobal,
  saveTemplate,
  type Library,
  type McpServer,
  type ProjectConfig,
  type RuleSet,
} from "./api";

type Notice = { ok: boolean; text: string } | null;
/** "global" or a template name. */
type Selected = string;

const lines = (s: string) =>
  s
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
const words = (s: string) => s.split(/[\s,]+/).filter(Boolean);

/** Global rules and the template library: what every new project starts from. */
export function LibraryView({ onNewProject }: { onNewProject: (template: string) => void }) {
  const [lib, setLib] = useState<Library | null>(null);
  const [selected, setSelected] = useState<Selected>("global");
  const [notice, setNotice] = useState<Notice>(null);

  const load = useCallback(async () => {
    try {
      setLib(await library());
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
  }, []);
  useEffect(() => {
    load();
  }, [load]);

  const run = async (action: () => Promise<unknown>, ok: string) => {
    try {
      await action();
      setNotice({ ok: true, text: ok });
      await load();
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
  };

  const template = lib?.templates.find((t) => t.name === selected);
  const [copyName, setCopyName] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);
  useEffect(() => {
    setCopyName(`${selected}-copy`);
    setConfirmDelete(false);
  }, [selected]);

  const duplicate = () =>
    template &&
    run(() => saveTemplate(copyName, template.config), `Saved template ${copyName}.`).then(() => setSelected(copyName));

  return (
    <>
      <header>
        <div className="title">
          <h1>Library</h1>
          <p className="path">Global rules for every project, and templates for new ones</p>
        </div>
      </header>
      {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
      <main className="library">
        <nav className="library-list" aria-label="Library">
          <button className={`project ${selected === "global" ? "active" : ""}`} onClick={() => setSelected("global")}>
            🌐 Global (all projects)
          </button>
          <h2 className="sidebar-title">Templates</h2>
          {lib?.templates.map((t) => (
            <button
              key={t.name}
              className={`project ${selected === t.name ? "active" : ""}`}
              onClick={() => setSelected(t.name)}
            >
              <span className="project-name">{t.name}</span>
              {t.builtin && <span className="muted">built-in</span>}
            </button>
          ))}
        </nav>
        <div className="library-editor">
          {lib && selected === "global" && (
            <RuleSetForm
              key="global"
              title="Global (all projects)"
              intro={`Merged into every project on its next sync. Saved in ${lib.global_path ?? "~/.manny/global.toml"}. A project's own MCP server with the same name wins.`}
              value={lib.global}
              onSave={(g) => run(() => saveGlobal(g), "Saved. Run `manny sync` in each project (the dashboard flags the ones out of date).")}
            />
          )}
          {template && (
            <RuleSetForm
              key={template.name}
              title={template.name}
              intro={
                template.builtin
                  ? "Built-in template (read-only). Duplicate it to make your own."
                  : "New projects get a copy of this as their manny.toml."
              }
              value={template.config}
              readOnly={template.builtin}
              onSave={(c) => run(() => saveTemplate(template.name, c as ProjectConfig), `Saved template ${template.name}.`)}
              actions={
                <>
                  <button type="button" onClick={() => onNewProject(template.name)}>
                    New project from this
                  </button>
                  <span className="row">
                    <input aria-label="Name for the copy" value={copyName} onChange={(e) => setCopyName(e.target.value)} />
                    <button type="button" onClick={duplicate}>
                      Duplicate
                    </button>
                  </span>
                  {!template.builtin &&
                    (confirmDelete ? (
                      <button
                        type="button"
                        className="danger"
                        onClick={() =>
                          run(() => deleteTemplate(template.name), `Deleted ${template.name}.`).then(() => setSelected("global"))
                        }
                      >
                        Really delete {template.name}? (projects made from it are not affected)
                      </button>
                    ) : (
                      <button type="button" onClick={() => setConfirmDelete(true)}>
                        Delete
                      </button>
                    ))}
                </>
              }
            />
          )}
        </div>
      </main>
    </>
  );
}

/** Text form of the editable lists, so typing isn't fighting array updates. */
interface Draft {
  description: string;
  agents: { claude: boolean; codex: boolean; gemini: boolean } | null;
  advisory: string;
  protected: string;
  create_only: string;
  blocked: string;
  verify: string;
  mcp: { name: string; kind: "command" | "url"; command: string; env: string; url: string; token: string }[];
  claude: string;
  marketplaces: string;
  gemini: string;
}

function toDraft(v: RuleSet | ProjectConfig): Draft {
  const p = "project" in v ? v : null;
  return {
    description: p?.project.description ?? "",
    agents: p ? { ...p.agents } : null,
    advisory: v.rules.advisory.join("\n"),
    protected: v.paths.protected.join("\n"),
    create_only: v.paths.create_only.join("\n"),
    blocked: v.commands.blocked.join("\n"),
    verify: v.commands.verify.join("\n"),
    mcp: Object.entries(v.mcp ?? {}).map(([name, s]) => ({
      name,
      kind: s.url ? "url" : "command",
      command: [s.command ?? "", ...(s.args ?? [])].filter(Boolean).join(" "),
      env: (s.env ?? []).join(", "),
      url: s.url ?? "",
      token: s.bearer_token_env ?? "",
    })),
    claude: v.plugins.claude.join("\n"),
    marketplaces: Object.entries(v.plugins.marketplaces ?? {})
      .map(([k, src]) => `${k} ${src}`)
      .join("\n"),
    gemini: v.plugins.gemini.join("\n"),
  };
}

function fromDraft(d: Draft, base: RuleSet | ProjectConfig): RuleSet | ProjectConfig {
  const mcp: Record<string, McpServer> = {};
  for (const m of d.mcp) {
    if (!m.name.trim()) continue;
    // shortcut: the command line is split on spaces, so an argument can't contain one; edit the TOML file for that.
    const [command = "", ...args] = words(m.command);
    mcp[m.name.trim()] =
      m.kind === "url" ? { url: m.url.trim(), bearer_token_env: m.token.trim() } : { command, args, env: words(m.env) };
  }
  const marketplaces: Record<string, string> = {};
  for (const l of lines(d.marketplaces)) {
    const [name, src = ""] = l.split(/\s+/, 2);
    marketplaces[name] = src;
  }
  const rules: RuleSet = {
    rules: { advisory: lines(d.advisory) },
    paths: { protected: lines(d.protected), create_only: lines(d.create_only) },
    commands: { blocked: lines(d.blocked), verify: lines(d.verify) },
    mcp,
    plugins: { claude: lines(d.claude), marketplaces, gemini: lines(d.gemini) },
  };
  return "project" in base && d.agents
    ? { ...rules, project: { name: "", description: d.description.trim() }, agents: d.agents }
    : rules;
}

function RuleSetForm({
  title,
  intro,
  value,
  readOnly = false,
  onSave,
  actions,
}: {
  title: string;
  intro: string;
  value: RuleSet | ProjectConfig;
  readOnly?: boolean;
  onSave: (v: RuleSet | ProjectConfig) => void;
  actions?: React.ReactNode;
}) {
  const [d, setD] = useState<Draft>(() => toDraft(value));
  const field = (key: keyof Draft) => (e: { target: { value: string } }) => setD({ ...d, [key]: e.target.value });
  const area = (key: keyof Draft, label: string, hint: string, rows = 3) => (
    <label>
      {label}
      <span className="muted">{hint}</span>
      <textarea rows={rows} value={d[key] as string} onChange={field(key)} readOnly={readOnly} />
    </label>
  );
  const setMcp = (i: number, patch: Partial<Draft["mcp"][number]>) =>
    setD({ ...d, mcp: d.mcp.map((m, j) => (j === i ? { ...m, ...patch } : m)) });

  return (
    <form
      className="card settings"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(fromDraft(d, value));
      }}
    >
      <h2>{title}</h2>
      <p className="muted">{intro}</p>
      {actions && <div className="actions">{actions}</div>}

      {d.agents && (
        <>
          <label>
            Description
            <input value={d.description} onChange={field("description")} readOnly={readOnly} />
          </label>
          <fieldset>
            <legend>Agents</legend>
            {(["claude", "codex", "gemini"] as const).map((a) => (
              <label key={a} className="check">
                <input
                  type="checkbox"
                  checked={d.agents![a]}
                  disabled={readOnly}
                  onChange={(e) => setD({ ...d, agents: { ...d.agents!, [a]: e.target.checked } })}
                />
                {a === "claude" ? "Claude Code" : a === "codex" ? "Codex" : "Gemini CLI"}
              </label>
            ))}
          </fieldset>
        </>
      )}

      <h3>Rules</h3>
      {area("advisory", "Advisory rules", "One per line. Compiled into AGENTS.md.", 4)}
      {area("protected", "Protected paths", "Globs agents must not edit, one per line.")}
      {area("create_only", "Create-only paths", "Agents may add files here but not change existing ones.", 2)}
      {area("blocked", "Blocked commands", "One per line.")}
      {area("verify", "Verify commands", "Must pass before a task is done.", 2)}

      <h3>MCP servers</h3>
      <p className="muted">
        Written to .mcp.json (Claude Code), .codex/config.toml and .gemini/settings.json. Only environment variable{" "}
        <em>names</em> are stored; agents read the values at run time.
      </p>
      {d.mcp.map((m, i) => (
        <fieldset key={i} className="mcp">
          <div className="row">
            <input
              aria-label="Server name"
              placeholder="name"
              value={m.name}
              onChange={(e) => setMcp(i, { name: e.target.value })}
              readOnly={readOnly}
            />
            <select
              aria-label="Transport"
              value={m.kind}
              disabled={readOnly}
              onChange={(e) => setMcp(i, { kind: e.target.value as "command" | "url" })}
            >
              <option value="command">Local command</option>
              <option value="url">Remote URL</option>
            </select>
            {!readOnly && (
              <button type="button" onClick={() => setD({ ...d, mcp: d.mcp.filter((_, j) => j !== i) })}>
                Remove
              </button>
            )}
          </div>
          {m.kind === "command" ? (
            <div className="row">
              <input
                aria-label="Command"
                className="grow"
                placeholder="npx -y @modelcontextprotocol/server-github"
                value={m.command}
                onChange={(e) => setMcp(i, { command: e.target.value })}
                readOnly={readOnly}
              />
              <input
                aria-label="Environment variable names"
                placeholder="env names, e.g. GITHUB_TOKEN"
                value={m.env}
                onChange={(e) => setMcp(i, { env: e.target.value })}
                readOnly={readOnly}
              />
            </div>
          ) : (
            <div className="row">
              <input
                aria-label="URL"
                className="grow"
                placeholder="https://example.com/mcp"
                value={m.url}
                onChange={(e) => setMcp(i, { url: e.target.value })}
                readOnly={readOnly}
              />
              <input
                aria-label="Bearer token environment variable"
                placeholder="token env name (optional)"
                value={m.token}
                onChange={(e) => setMcp(i, { token: e.target.value })}
                readOnly={readOnly}
              />
            </div>
          )}
        </fieldset>
      ))}
      {!readOnly && (
        <div>
          <button
            type="button"
            onClick={() =>
              setD({ ...d, mcp: [...d.mcp, { name: "", kind: "command", command: "", env: "", url: "", token: "" }] })
            }
          >
            + Add MCP server
          </button>
        </div>
      )}

      <h3>Plugins</h3>
      {area("claude", "Claude Code plugins", "name@marketplace, one per line. Enabled for the repo in .claude/settings.json.")}
      {area("marketplaces", "Claude Code marketplaces", "name owner/repo (or a git URL), one per line.", 2)}
      {area(
        "gemini",
        "Gemini CLI extensions",
        "GitHub URL or path, one per line. Gemini installs extensions per user, so manny shows the install commands.",
        2,
      )}

      {!readOnly && (
        <div>
          <button type="submit">Save</button>
        </div>
      )}
    </form>
  );
}
