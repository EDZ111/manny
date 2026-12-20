import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useId, useState } from "react";
import { diagrams, openDiagram, type Diagrams } from "./api";

const SIDES = [
  {
    which: "system",
    title: "Planned system",
    from: "the proposal you applied in Brainstorm",
    file: "docs/diagrams/system.drawio",
    db: "docs/diagrams/database.mmd",
    empty: "Nothing planned yet. In Brainstorm, propose architectures, choose one and apply it.",
  },
  {
    which: "current",
    title: "Current system",
    from: "your code, when you imported it in Brainstorm",
    file: "docs/diagrams/current.drawio",
    db: "docs/diagrams/current-database.mmd",
    empty: "Not imported. For a project with code, Brainstorm starts by importing its current architecture.",
  },
] as const;

/** The planned and the current system: each a draw.io map plus a Mermaid data model. */
export function DiagramsView({ root, onBrainstorm }: { root: string; onBrainstorm: () => void }) {
  const [d, setD] = useState<Diagrams | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    const load = () =>
      diagrams()
        .then((x) => live && setD(x))
        .catch((e) => live && setError(String(e)));
    setD(null);
    setError(null);
    load();
    // Back from editing in draw.io: show the saved changes.
    window.addEventListener("focus", load);
    return () => {
      live = false;
      window.removeEventListener("focus", load);
    };
  }, [root]);

  if (!d) return error ? <div className="notice error" role="alert">{error}</div> : null;
  const open = (which: "system" | "current") => {
    setError(null);
    openDiagram(which).catch((e) => setError(String(e)));
  };
  return (
    <>
      <p className="hint">
        Brainstorm writes these. System maps are draw.io files: Open in draw.io to move boxes or add parts, save, and
        manny shows your changes when you come back. Data models are Mermaid text files you can edit in any editor.
      </p>
      {error && <div className="notice error" role="alert">{error}</div>}
      {SIDES.map((side) => {
        const map = d[side.which];
        const db = side.which === "system" ? d.database : d.current_database;
        return (
          <section className="card diagram" key={side.which}>
            <div className="row">
              <h2 className="grow">{side.title}</h2>
              {map && (
                <button type="button" className="secondary" onClick={() => open(side.which)}>
                  Open in draw.io
                </button>
              )}
            </div>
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
                    {/* Own origin, no network, no access to manny: draw.io's viewer only draws. */}
                    <iframe title={`${side.title} map`} sandbox="allow-scripts" src={`${convertFileSrc(`${side.which}.html`, "drawio")}?v=${map}`} />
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
