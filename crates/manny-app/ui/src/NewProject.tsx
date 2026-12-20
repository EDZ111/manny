import { useEffect, useState } from "react";
import { createProject, library, pickFolder, type Created, type GlobalImport, type RuleSet, type Template } from "./api";

/** One click: template + location, then manny writes manny.toml, syncs every agent and opens it. */
export function NewProjectView({ initialTemplate, onCreated }: { initialTemplate?: string; onCreated: (c: Created) => void }) {
  const [templates, setTemplates] = useState<Template[]>([]);
  const [global, setGlobal] = useState<RuleSet | null>(null);
  const [imports, setImports] = useState<GlobalImport>({ rules: true, paths: true, commands: true, mcp: [], plugins: [] });
  const [template, setTemplate] = useState(initialTemplate ?? "default");
  const [mode, setMode] = useState<"new" | "existing">("new");
  const [folder, setFolder] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    library()
      .then((l) => {
        setTemplates(l.templates);
        setGlobal(l.global);
        // Everything global is ticked to start with.
        setImports({
          rules: true,
          paths: true,
          commands: true,
          mcp: Object.keys(l.global.mcp ?? {}),
          plugins: [...l.global.plugins.claude, ...l.global.plugins.gemini],
        });
      })
      .catch((e) => setError(String(e)));
  }, []);

  const chosen = templates.find((t) => t.name === template)?.config;
  const pick = async () => {
    const p = await pickFolder(mode === "new" ? "Where should the new project go?" : "Choose the project folder");
    if (p) setFolder(p);
  };
  const create = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      onCreated(await createProject(template, folder, mode === "new" ? name.trim() : undefined, imports));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <header>
        <div className="title">
          <h1>Add a project</h1>
          <p className="path">A new folder or one you already have, from a template plus your global rules, MCP servers and plugins</p>
        </div>
      </header>
      {error && <div className="notice error" role="alert">{error}</div>}
      <main>
        <form className="card settings" onSubmit={create}>
          <label>
            Template
            <select value={template} onChange={(e) => setTemplate(e.target.value)}>
              {templates.map((t) => (
                <option key={t.name} value={t.name}>
                  {t.name}
                  {t.builtin ? " (built-in)" : ""}
                </option>
              ))}
            </select>
          </label>
          {chosen && (
            <p className="muted">
              {chosen.rules.advisory.length} rules · {chosen.paths.protected.length} protected paths ·{" "}
              {Object.keys(chosen.mcp ?? {}).length} MCP servers · {chosen.plugins.claude.length + chosen.plugins.gemini.length}{" "}
              plugins · agents: {(["claude", "codex", "gemini"] as const).filter((a) => chosen.agents[a]).join(", ")}
            </p>
          )}
          {global && <GlobalPicker global={global} value={imports} onChange={setImports} />}
          <fieldset>
            <legend>Location</legend>
            <label className="check">
              <input type="radio" checked={mode === "new"} onChange={() => setMode("new")} /> Create a new folder (runs git init)
            </label>
            <label className="check">
              <input type="radio" checked={mode === "existing"} onChange={() => setMode("existing")} /> Use an existing folder
            </label>
          </fieldset>
          <div className="row">
            <input
              aria-label={mode === "new" ? "Parent folder" : "Project folder"}
              className="grow"
              value={folder}
              placeholder={mode === "new" ? "Parent folder" : "Project folder"}
              onChange={(e) => setFolder(e.target.value)}
              required
            />
            <button type="button" onClick={pick}>
              Choose…
            </button>
          </div>
          {mode === "new" && (
            <label>
              Project name
              <input value={name} onChange={(e) => setName(e.target.value)} placeholder="my-app" required />
            </label>
          )}
          <p className="muted">
            {mode === "new"
              ? "The new folder gets docs/PROJECT.md, a README and a .gitignore that keeps secrets out of git."
              : "Already a manny project? It just opens. Otherwise manny adds docs/PROJECT.md (if missing) and secret-file lines to .gitignore, and moves an existing AGENTS.md, CLAUDE.md or GEMINI.md into docs/agents/, where agents keep following it."}
          </p>
          <div>
            <button type="submit" disabled={busy || !folder || (mode === "new" && !name.trim())}>
              {busy ? "Adding…" : mode === "new" ? "Create project" : "Add project"}
            </button>
          </div>
        </form>
      </main>
    </>
  );
}

/** Checklist of global settings to import. Imports stay live: later edits to them reach the project. */
function GlobalPicker({ global, value, onChange }: { global: RuleSet; value: GlobalImport; onChange: (v: GlobalImport) => void }) {
  const sections = [
    ["rules", "Advisory rules", global.rules.advisory],
    ["paths", "Protected and create-only paths", [...global.paths.protected, ...global.paths.create_only]],
    ["commands", "Blocked and verify commands", [...global.commands.blocked, ...global.commands.verify]],
  ] as const;
  const items = [
    ...Object.keys(global.mcp ?? {}).map((n) => ["mcp", n, `MCP server: ${n}`] as const),
    ...global.plugins.claude.map((p) => ["plugins", p, `Claude plugin: ${p}`] as const),
    ...global.plugins.gemini.map((p) => ["plugins", p, `Gemini extension: ${p}`] as const),
  ];
  const toggle = (key: "mcp" | "plugins", item: string, on: boolean) =>
    onChange({ ...value, [key]: on ? [...value[key], item] : value[key].filter((x) => x !== item) });
  const shown = sections.filter(([, , list]) => list.length > 0);
  if (shown.length === 0 && items.length === 0) return null;
  return (
    <fieldset>
      <legend>Take from global settings</legend>
      {shown.map(([key, label, list]) => (
        <label key={key} className="check" title={list.join("\n")}>
          <input type="checkbox" checked={value[key]} onChange={(e) => onChange({ ...value, [key]: e.target.checked })} />
          {label} ({list.length})
        </label>
      ))}
      {items.map(([key, item, label]) => (
        <label key={`${key}:${item}`} className="check">
          <input type="checkbox" checked={value[key].includes(item)} onChange={(e) => toggle(key, item, e.target.checked)} />
          {label}
        </label>
      ))}
    </fieldset>
  );
}
