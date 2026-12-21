import { useEffect, useState } from "react";
import { importBrief, readBrief, saveBrief } from "./api";

type Notice = { ok: boolean; text: string } | null;

/** The project brief (docs/PROJECT.md): what agents read first. */
export function BriefView({ root }: { root: string }) {
  const [path, setPath] = useState("docs/PROJECT.md");
  const [text, setText] = useState<string | null>(null);
  const [saved, setSaved] = useState("");
  const [notice, setNotice] = useState<Notice>(null);

  useEffect(() => {
    setText(null);
    readBrief()
      .then((b) => {
        setPath(b.path);
        setText(b.text);
        setSaved(b.text);
      })
      .catch((e) => setNotice({ ok: false, text: String(e) }));
  }, [root]);

  const save = async () => {
    if (text === null) return;
    try {
      setPath(await saveBrief(text));
      setSaved(text);
      setNotice({ ok: true, text: "Saved. Agents read it at the start of each session." });
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
  };
  const load = async () => {
    try {
      const t = await importBrief();
      if (t !== null) {
        setText(t);
        setNotice({ ok: true, text: "Imported. Review it, then Save." });
      }
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
  };

  const dirty = text !== null && text !== saved;
  return (
    <section className="card settings">
      <div className="row">
        <h2 className="grow">Project brief</h2>
        <button type="button" onClick={load}>
          Import file…
        </button>
        <button type="button" className="primary" onClick={save} disabled={!dirty}>
          {dirty ? "Save" : "Saved"}
        </button>
      </div>
      <p className="muted">
        <code>{path}</code>: what you are building, for whom and why. AGENTS.md tells every agent to read it first, and
        Brainstorm starts from it.
      </p>
      {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
      {text !== null && (
        <textarea
          className="brief"
          aria-label="Project brief"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === "s") {
              e.preventDefault();
              save();
            }
          }}
          spellCheck
        />
      )}
    </section>
  );
}
