import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useId, useState } from "react";
import { diagrams, drawDiagrams, getSettings, type Diagrams } from "./api";

/** The floorplan system map and the Mermaid database diagram from docs/diagrams/. */
export function DiagramsView({ root, onBrainstorm }: { root: string; onBrainstorm: () => void }) {
  const [d, setD] = useState<Diagrams | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const load = () =>
    diagrams()
      .then(setD)
      .catch((e) => setError(String(e)));
  useEffect(() => {
    setD(null);
    setError(null);
    load();
  }, [root]);

  const redraw = async () => {
    setError(null);
    try {
      const llm = (await getSettings()).settings.llm || "claude";
      setBusy(`Drawing the map… If floorplan rejects the blueprint, ${llm} tries to fix it, which can take a few minutes.`);
      const report = await drawDiagrams(llm);
      if (report) setError(`floorplan could not draw the map, and ${llm} could not fix it:\n${report}`);
      await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  if (!d) return error ? <div className="notice error" role="alert">{error}</div> : null;
  const toBrainstorm = (
    <button type="button" onClick={onBrainstorm}>
      Open Brainstorm
    </button>
  );
  return (
    <>
      <p className="hint">
        Brainstorm writes these diagrams. They show the system as it is after you import the current code, and the planned
        system once you apply a proposal: applying replaces the imported ones.
      </p>
      {error && <div className="notice error" role="alert">{error}</div>}
      <section className="card diagram">
        <div className="row">
          <h2 className="grow">System map</h2>
          {d.blueprint && (
            <button type="button" onClick={redraw} disabled={!!busy}>
              {d.map ? "Redraw map" : "Draw map"}
            </button>
          )}
        </div>
        <p className="muted">
          The parts of the system, their files and routes, and how they connect. Zoom in for more detail.
          {d.blueprint &&
            " Drawn by floorplan (github.com/haydenschmitty/floorplan, MIT) from docs/diagrams/plan.json and architecture.json; if you edit those files by hand, redraw."}
        </p>
        {/* Always mounted, so screen readers announce the text when drawing starts. */}
        <div className={busy ? "busy" : "sr-only"} role="status">
          {busy}
        </div>
        {!d.blueprint ? (
          <div className="empty">
            <p>No system map yet. In Brainstorm, import the current code or apply a proposal to get one.</p>
            {toBrainstorm}
          </div>
        ) : d.map ? (
          // Own origin, no network, no access to manny: the map's scripts only draw.
          <iframe title="System map" sandbox="allow-scripts" src={`${convertFileSrc("index.html", "floorplan")}?v=${d.map}`} />
        ) : (
          <div className="empty">
            <p>The blueprint is saved, but the map has not been drawn from it yet. Click Draw map (needs Node.js 18 or newer).</p>
          </div>
        )}
      </section>
      <section className="card diagram">
        <h2>Data model</h2>
        <p className="muted">
          The tables and how they relate.{d.database && " From docs/diagrams/database.mmd (a Mermaid ER diagram); edit that file to change it."}
        </p>
        {d.database ? (
          <Mermaid text={d.database} />
        ) : (
          <div className="empty">
            <p>No data model yet. Brainstorm writes one when the imported code or the applied proposal has a database.</p>
            {d.blueprint && toBrainstorm}
          </div>
        )}
      </section>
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
