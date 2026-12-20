import { useEffect, useState } from "react";
import { kbInfo, kbSearch, kbUpdate, openLink, type KbHit, type KbInfo } from "./api";

const SUGGESTIONS = ["event driven queue", "url shortener", "cache database reads", "serverless api", "rate limiting"];

/** Browse the architecture knowledge base that brainstorm proposals draw on. */
export function ArchitecturesView() {
  const [info, setInfo] = useState<KbInfo | null>(null);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<KbHit[] | null>(null);
  const [busy, setBusy] = useState<"" | "update" | "search">("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    kbInfo().then(setInfo, (e) => setError(String(e)));
  }, []);

  const run = async (q: string) => {
    setQuery(q);
    if (!q.trim()) return;
    setBusy("search");
    try {
      setHits(await kbSearch(q));
      setError(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  };

  const update = async () => {
    setBusy("update");
    try {
      setInfo(await kbUpdate());
      setError(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  };

  const open = (url: string) => openLink(url).catch((e) => setError(String(e)));
  const empty = info !== null && info.chunks === 0;

  return (
    <>
      <header>
        <div className="title">
          <h1>Architectures</h1>
          <p className="path">Reference architectures and patterns, searched on this machine</p>
        </div>
      </header>
      {error && <div className="notice error" role="alert">{error}</div>}
      <main>
        <section className="card kb">
          <div className="row">
            <h2 className="grow">Knowledge base</h2>
            <button type="button" className={empty ? "" : "secondary"} onClick={update} disabled={busy !== ""}>
              {busy === "update" ? "Downloading…" : empty ? "Download" : "Update"}
            </button>
          </div>
          <p className="muted" role="status">
            {info === null
              ? "Loading…"
              : empty
                ? "Not downloaded yet. Downloading takes about a minute; after that, Brainstorm's proposals build on and cite these sources."
                : `${info.chunks.toLocaleString()} sections, updated ${new Date(info.updated * 1000).toLocaleDateString()}. Brainstorm's proposals build on and cite them.`}
          </p>
          {info && info.sources.length > 0 && (
            <ul className="kb-sources">
              {info.sources.map((s) => (
                <li key={s.id}>
                  <button type="button" className="link" onClick={() => open(s.home)}>{s.title}</button>
                  <span className="muted"> · {s.license} · {s.chunks.toLocaleString()} sections</span>
                  {s.error && <div className="error-text">Last update failed, kept the previous copy: {s.error}</div>}
                </li>
              ))}
            </ul>
          )}
          <p className="muted">
            Only openly licensed sources. Add your own (GitHub repos or web pages) in <code>~/.manny/kb-sources.toml</code>.
          </p>
        </section>

        {!empty && info && (
          <section className="card kb">
            <form
              className="row"
              role="search"
              onSubmit={(e) => {
                e.preventDefault();
                run(query);
              }}
            >
              <label className="sr-only" htmlFor="kb-q">Search architectures</label>
              <input
                id="kb-q"
                className="grow"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="What are you building? e.g. image upload with thumbnails"
              />
              <button type="submit" disabled={busy !== "" || !query.trim()}>
                {busy === "search" ? "Searching…" : "Search"}
              </button>
            </form>
            {hits === null && (
              <p className="muted">
                Try:{" "}
                {SUGGESTIONS.map((s, i) => (
                  <span key={s}>
                    {i > 0 && " · "}
                    <button type="button" className="link" onClick={() => run(s)}>{s}</button>
                  </span>
                ))}
              </p>
            )}
            {hits?.length === 0 && <p className="muted">Nothing matches. Try other words.</p>}
            <ol className="kb-hits">
              {hits?.map((h) => (
                <li key={h.url + h.title}>
                  <button type="button" className="link kb-title" onClick={() => open(h.url)}>{h.title}</button>
                  <div className="muted small">{h.source_title} · {h.license}</div>
                  <p>{h.text.length >= 600 ? h.text.trimEnd() + "…" : h.text}</p>
                </li>
              ))}
            </ol>
          </section>
        )}
      </main>
    </>
  );
}
