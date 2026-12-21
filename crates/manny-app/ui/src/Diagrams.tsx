import { lazy, Suspense, useEffect, useId, useState } from "react";
import { diagrams, type Diagrams } from "./api";

// The editor brings React Flow and ELK: load it only on this tab.
const Studio = lazy(() => import("./Studio"));

const SIDES = [
  { which: "system", title: "Planned system", from: "docs/architecture/model.json, which Brainstorm writes and agents keep through the manny MCP tools", db: "docs/diagrams/database.mmd" },
  { which: "current", title: "Current system", from: "your code, when you imported it in Brainstorm", db: "docs/diagrams/current-database.mmd" },
] as const;

/** The planned and the current system: each an architecture model plus a Mermaid data model. */
export function DiagramsView({ root, onBrainstorm }: { root: string; onBrainstorm: () => void }) {
  const [d, setD] = useState<Diagrams | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setD(null);
    setError(null);
    diagrams()
      .then((x) => live && setD(x))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [root]);

  if (!d) return error ? <div className="notice error" role="alert">{error}</div> : null;
  return (
    <>
      <p className="hint">
        The system map is the architecture model itself: add parts, connect them and Save. Data models are Mermaid text
        files you can edit in any editor.
      </p>
      {SIDES.map((side) => {
        const db = side.which === "system" ? d.database : d.current_database;
        return (
          <section className="card diagram" key={side.which}>
            <h2>{side.title}</h2>
            <p className="muted">From {side.from}.</p>
            <h3>System map</h3>
            <Suspense fallback={<p className="muted">Loading the editor…</p>}>
              <Studio which={side.which} onBrainstorm={onBrainstorm} />
            </Suspense>
            {db && (
              <>
                <h3>Data model</h3>
                <p className="muted">The tables and how they relate. {side.db}</p>
                <Mermaid text={db} />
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
