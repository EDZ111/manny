import { useEffect, useRef, useState } from "react";
import { brainstormApply, brainstormChat, brainstormPropose, getSettings, type Msg, type Proposal } from "./api";

// shortcut: chats live in memory, per project, until the app quits; persist them if people want
// to resume a brainstorm another day.
const chats = new Map<string, Msg[]>();

type Notice = { ok: boolean; text: string } | null;
type ListKey = "advisory" | "protected" | "create_only" | "blocked" | "verify";
const LISTS: [ListKey, string][] = [
  ["advisory", "Rules for agents"],
  ["protected", "Protected paths"],
  ["create_only", "Create-only paths"],
  ["blocked", "Blocked commands"],
  ["verify", "Verify commands"],
];

/** Brainstorm with the user's LLM, then review and apply its proposal. */
export function BrainstormView({ root, onDiagrams }: { root: string; onDiagrams: () => void }) {
  const [llms, setLlms] = useState<string[]>(["claude", "codex", "gemini", "http"]);
  const [llm, setLlm] = useState("claude");
  const [history, setHistory] = useState<Msg[]>(chats.get(root) ?? []);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice>(null);
  const [proposal, setProposal] = useState<Proposal | null>(null);
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    getSettings()
      .then((s) => {
        setLlms(s.llms);
        if (s.settings.llm) setLlm(s.settings.llm);
      })
      .catch(() => {});
  }, []);
  useEffect(() => {
    setHistory(chats.get(root) ?? []);
    setProposal(null);
    setNotice(null);
  }, [root]);
  useEffect(() => {
    chats.set(root, history);
    end.current?.scrollIntoView({ block: "end" });
  }, [root, history]);

  const run = async (label: string, f: () => Promise<void>) => {
    setBusy(label);
    setNotice(null);
    try {
      await f();
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    } finally {
      setBusy(null);
    }
  };
  const send = () => {
    const text = draft.trim();
    if (!text || busy) return;
    const next: Msg[] = [...history, { role: "user", text }];
    setHistory(next);
    setDraft("");
    run(`${llm} is thinking…`, async () => {
      const reply = await brainstormChat(llm, next);
      setHistory([...next, { role: "assistant", text: reply }]);
    });
  };
  const propose = () =>
    run(`${llm} is drafting the architecture, rules and diagrams… (this can take a few minutes)`, async () =>
      setProposal(await brainstormPropose(llm, history)),
    );

  return (
    <section className="card settings brainstorm">
      <div className="row">
        <h2 className="grow">Brainstorm</h2>
        <label className="inline">
          with{" "}
          <select value={llm} onChange={(e) => setLlm(e.target.value)} disabled={!!busy}>
            {llms.map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <button type="button" onClick={propose} disabled={!!busy}>
          Propose architecture
        </button>
      </div>
      <p className="muted">
        Your LLM sees docs/PROJECT.md and this chat, nothing else, and changes no files. When you're ready, Propose
        architecture drafts ARCHITECTURE.md, rules and diagrams for you to review.
      </p>
      {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`}>{notice.text}</div>}
      {proposal ? (
        <ProposalReview
          proposal={proposal}
          busy={!!busy}
          onCancel={() => setProposal(null)}
          onApply={(p) =>
            run("Writing files and drawing the diagrams…", async () => {
              const r = await brainstormApply(p, llm);
              setProposal(null);
              setNotice({
                ok: !r.draw_error,
                text: r.draw_error
                  ? `Wrote ${r.wrote.join(", ")}. The map could not be drawn:\n${r.draw_error}`
                  : `Wrote ${r.wrote.join(", ")}.`,
              });
              if (!r.draw_error && (p.plan || p.database)) onDiagrams();
            })
          }
        />
      ) : (
        <>
          <div className="chat" aria-live="polite">
            {history.length === 0 && (
              <p className="muted">Start with what you're unsure about: the stack, the data, who signs in, what to leave out.</p>
            )}
            {history.map((m, i) => (
              <div key={i} className={`msg ${m.role}`}>
                {m.text}
              </div>
            ))}
            <div ref={end} />
          </div>
          <div className="row">
            <textarea
              className="grow"
              aria-label="Message"
              rows={3}
              value={draft}
              placeholder="Message (Enter to send, Shift+Enter for a new line)"
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  send();
                }
              }}
            />
            <button type="button" onClick={send} disabled={!!busy || !draft.trim()}>
              Send
            </button>
          </div>
        </>
      )}
      {busy && <p className="muted">{busy}</p>}
    </section>
  );
}

/** Every part of the proposal can be edited or left out before it is written. */
function ProposalReview({
  proposal,
  busy,
  onApply,
  onCancel,
}: {
  proposal: Proposal;
  busy: boolean;
  onApply: (p: Proposal) => void;
  onCancel: () => void;
}) {
  const [md, setMd] = useState(proposal.architecture_md);
  const [picked, setPicked] = useState(() => new Set(LISTS.flatMap(([k]) => proposal[k].map((v) => `${k}:${v}`))));
  const hasBlueprint = !!proposal.plan && !!proposal.architecture;
  const [blueprint, setBlueprint] = useState(hasBlueprint);
  const [database, setDatabase] = useState(proposal.database);
  const [withDb, setWithDb] = useState(!!proposal.database.trim());

  const toggle = (id: string, on: boolean) =>
    setPicked((s) => {
      const n = new Set(s);
      if (on) n.add(id);
      else n.delete(id);
      return n;
    });
  const accepted = (): Proposal => {
    const p: Proposal = { ...proposal, architecture_md: md, database: withDb ? database : "" };
    for (const [k] of LISTS) p[k] = proposal[k].filter((v) => picked.has(`${k}:${v}`));
    if (!blueprint) {
      p.plan = null;
      p.architecture = null;
    }
    return p;
  };

  return (
    <div className="proposal">
      <h3>ARCHITECTURE.md</h3>
      <textarea className="brief" aria-label="ARCHITECTURE.md" value={md} onChange={(e) => setMd(e.target.value)} />
      {LISTS.filter(([k]) => proposal[k].length > 0).map(([k, label]) => (
        <fieldset key={k}>
          <legend>{label}</legend>
          {proposal[k].map((v) => (
            <label key={v} className="check">
              <input type="checkbox" checked={picked.has(`${k}:${v}`)} onChange={(e) => toggle(`${k}:${v}`, e.target.checked)} />
              {k === "advisory" ? v : <code>{v}</code>}
            </label>
          ))}
        </fieldset>
      ))}
      <fieldset>
        <legend>Diagrams</legend>
        <label className="check">
          <input type="checkbox" checked={blueprint} disabled={!hasBlueprint} onChange={(e) => setBlueprint(e.target.checked)} />
          System map (floorplan blueprint{hasBlueprint ? "" : ": none proposed"}), saved in docs/diagrams/
        </label>
        <label className="check">
          <input type="checkbox" checked={withDb} disabled={!proposal.database.trim()} onChange={(e) => setWithDb(e.target.checked)} />
          Database diagram{proposal.database.trim() ? "" : ": none proposed"}, saved in docs/diagrams/database.mmd
        </label>
        {withDb && (
          <textarea aria-label="Database diagram (Mermaid)" rows={8} value={database} onChange={(e) => setDatabase(e.target.value)} />
        )}
      </fieldset>
      <p className="muted">Apply overwrites ARCHITECTURE.md and docs/diagrams/, and adds the ticked items to manny.toml.</p>
      <div className="row">
        <button type="button" onClick={() => onApply(accepted())} disabled={busy || !md.trim()}>
          Apply
        </button>
        <button type="button" className="secondary" onClick={onCancel} disabled={busy}>
          Back to the chat
        </button>
      </div>
    </div>
  );
}
