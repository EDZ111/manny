import { useEffect, useState } from "react";
import { createProject, library, pickFolder, type Created, type Template } from "./api";

/** One click: template + location, then manny writes manny.toml, syncs every agent and opens it. */
export function NewProjectView({ initialTemplate, onCreated }: { initialTemplate?: string; onCreated: (c: Created) => void }) {
  const [templates, setTemplates] = useState<Template[]>([]);
  const [template, setTemplate] = useState(initialTemplate ?? "default");
  const [mode, setMode] = useState<"new" | "existing">("new");
  const [folder, setFolder] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    library()
      .then((l) => setTemplates(l.templates))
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
      onCreated(await createProject(template, folder, mode === "new" ? name.trim() : undefined));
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
          <h1>New project</h1>
          <p className="path">From a template, plus your global rules, MCP servers and plugins</p>
        </div>
      </header>
      {error && <div className="notice error">{error}</div>}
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
          <div>
            <button type="submit" disabled={busy || !folder || (mode === "new" && !name.trim())}>
              {busy ? "Creating…" : "Create project"}
            </button>
          </div>
        </form>
      </main>
    </>
  );
}
