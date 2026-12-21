import { lazy, Suspense, useEffect, useId, useState } from "react";
import { architectureDrift, diagrams, type Diagrams } from "./api";

// Excalidraw is large: load it only on this tab. Its fonts ship with the app (see predev/prebuild).
(window as unknown as { EXCALIDRAW_ASSET_PATH: string }).EXCALIDRAW_ASSET_PATH = `${window.location.origin}/`;
const Sketch = lazy(() => import("./Sketch"));

const SIDES = [
  {
    which: "system",
    title: "Planned system",
    from: "the proposal you applied in Brainstorm",
    file: "docs/diagrams/system.excalidraw",
    db: "docs/diagrams/database.mmd",
    empty: "Nothing planned yet. In Brainstorm, propose architectures, choose one and apply it.",
  },
  {
    which: "current",
    title: "Current system",
    from: "your code, when you imported it in Brainstorm",
    file: "docs/diagrams/current.excalidraw",
    db: "docs/diagrams/current-database.mmd",
    empty: "Not imported. For a project with code, Brainstorm starts by importing its current architecture.",
  },
] as const;

/** The planned and the current system: each an Excalidraw map plus a Mermaid data model. */
export function DiagramsView({ root, onBrainstorm }: { root: string; onBrainstorm: () => void }) {
  const [d, setD] = useState<Diagrams | null>(null);
  const [drift, setDrift] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setD(null);
    setDrift([]);
    setError(null);
    diagrams()
      .then((x) => live && setD(x))
      .catch((e) => live && setError(String(e)));
    architectureDrift()
      .then((x) => live && setDrift(x))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [root]);

  if (!d) return error ? <div className="notice error" role="alert">{error}</div> : null;
  return (
    <>
      <p className="hint">
        Brainstorm writes these. System maps are Excalidraw drawings: Edit to move boxes, add parts or arrows, then Save.
        Data models are Mermaid text files you can edit in any editor.
      </p>
      {SIDES.map((side) => {
        const map = d[side.which];
        const db = side.which === "system" ? d.database : d.current_database;
        return (
          <section className="card diagram" key={side.which}>
            <h2>{side.title}</h2>
            {!map && !db ? (
              <div className="empty">
                <p>{side.empty}</p>
                <button type="button" onClick={onBrainstorm}>
                  Open Brainstorm
                </button>
              </div>
            ) : (
              <>
                <p className="muted">From {side.from}.</p>
                {map ? (
                  <>
                    <h3>System map</h3>
                    <p className="muted">Who uses it, the parts, and how they talk. {side.file}</p>
                    <Suspense fallback={<p className="muted">Loading the drawing…</p>}>
                      <Sketch which={side.which} version={map} />
                    </Suspense>
                    {side.which === "system" && drift.length > 0 && (
                      <>
                        <h3>Model and code differ</h3>
                        <p className="muted">
                          This map is drawn from docs/architecture/model.json, which agents keep through the manny MCP
                          tools. Saving edits made here changes the drawing only.
                        </p>
                        <ul>
                          {drift.map((x) => (
                            <li key={x}>{x}</li>
                          ))}
                        </ul>
                      </>
                    )}
                  </>
                ) : (
                  <p className="muted">No system map.</p>
                )}
                {db ? (
                  <>
                    <h3>Data model</h3>
                    <p className="muted">The tables and how they relate. {side.db}</p>
                    <Mermaid text={db} />
                  </>
                ) : (
                  <p className="muted">No data model.</p>
                )}
              </>
            )}
          </section>
        );
      })}
    </>
  );
}

export function Mermaid({ text }: { text: string }) {
  const id = "mmd" + useId().replace(/[^a-zA-Z0-9]/g, "");
  const [svg, setSvg] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    import("mermaid")
      .then(async ({ default: mermaid }) => {
        // strict: no scripts or clicks from the diagram text, which an LLM wrote.
        // shortcut: theme is read at render, so a system theme switch shows after the tab is reopened; add a matchMedia listener if that matters.
        mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "neutral" });
        const { svg } = await mermaid.render(id, text);
        if (live) {
          setSvg(svg);
          setError(null);
        }
      })
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [id, text]);
  if (error) return <pre className="notice error" role="alert">{error}</pre>;
  return <div className="mermaid" dangerouslySetInnerHTML={{ __html: svg }} />;
}
