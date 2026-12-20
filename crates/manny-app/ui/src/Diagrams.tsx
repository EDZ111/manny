import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useId, useState } from "react";
import { diagrams, drawDiagrams, getSettings, type Diagrams } from "./api";

/** The floorplan system map and the Mermaid database diagram from docs/diagrams/. */
export function DiagramsView({ root }: { root: string }) {
  const [d, setD] = useState<Diagrams | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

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
    setBusy(true);
    setError(null);
    try {
      const llm = (await getSettings()).settings.llm || "claude";
      const report = await drawDiagrams(llm);
      if (report) setError(`floorplan could not draw the map, and ${llm} could not fix it:\n${report}`);
      await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!d) return error ? <div className="notice error" role="alert">{error}</div> : null;
  if (!d.blueprint && !d.database)
    return (
      <section className="card">
        <h2>Diagrams</h2>
        <p className="muted">No diagrams yet. Brainstorm, then Propose architecture: the system map and database diagram land in docs/diagrams/.</p>
      </section>
    );
  return (
    <>
      {error && <div className="notice error" role="alert">{error}</div>}
      {d.blueprint && (
        <section className="card diagram">
          <div className="row">
            <h2 className="grow">System map</h2>
            <button type="button" onClick={redraw} disabled={busy}>
              {busy ? "Drawing…" : "Redraw"}
            </button>
          </div>
          <p className="muted">
            Drawn by floorplan (github.com/haydenschmitty/floorplan, MIT) from docs/diagrams/plan.json and
            architecture.json. Edit those, then Redraw.
          </p>
          {d.map ? (
            // Own origin, no network, no access to manny: the map's scripts only draw.
            <iframe title="System map" sandbox="allow-scripts" src={`${convertFileSrc("index.html", "floorplan")}?v=${d.map}`} />
          ) : (
            <p className="muted">Not drawn yet: Redraw (needs Node.js 18 or newer).</p>
          )}
        </section>
      )}
      {d.database && (
        <section className="card diagram">
          <h2>Database</h2>
          <p className="muted">docs/diagrams/database.mmd (Mermaid)</p>
          <Mermaid text={d.database} />
        </section>
      )}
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
