import { useEffect, useState } from "react";
import { applyFixes, askManny, suggestFixes, type Changes, type Msg } from "./api";
import { Chat, LlmPicker, useLlm } from "./Chat";

// shortcut: in memory, per project, until the app quits (like Brainstorm).
const chats = new Map<string, Msg[]>();

type Notice = { ok: boolean; text: string } | null;
type ListKey = keyof Changes["add"];
const LISTS: [ListKey, string][] = [
  ["advisory", "rule"],
  ["protected", "protected path"],
  ["create_only", "create-only path"],
  ["blocked", "blocked command"],
  ["verify", "verify command"],
];

/** Ask manny about the project; it answers from the rules, checks and agent activity. */
export function AskView({ root, question, onApplied }: { root: string; question: string; onApplied: () => void }) {
  const [llms, llm, setLlm] = useLlm();
  const [history, setHistory] = useState<Msg[]>(chats.get(root) ?? []);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice>(null);
  const [fixes, setFixes] = useState<Changes | null>(null);

  useEffect(() => {
    setHistory(chats.get(root) ?? []);
    setFixes(null);
    setNotice(null);
  }, [root]);
  useEffect(() => {
    chats.set(root, history);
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
  const send = (text: string) => {
    const next: Msg[] = [...history, { role: "user", text }];
    setHistory(next);
    run(`manny is asking ${llm}…`, async () => setHistory([...next, { role: "assistant", text: await askManny(llm, next) }]));
  };

  return (
    <section className="card settings brainstorm">
      <div className="row">
        <h2 className="grow">Ask manny</h2>
        <LlmPicker llms={llms} llm={llm} onChange={setLlm} disabled={!!busy} />
        <button type="button" disabled={!!busy} onClick={() => run(`${llm} is reviewing the rules…`, async () => setFixes(await suggestFixes(llm, history)))}>
          Suggest rule fixes
        </button>
      </div>
      <p className="muted">
        manny gives your LLM this project's rules, setup and health checks, and what agents did lately. Rule fixes are
        only suggestions: you pick which to apply.
      </p>
      {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
      {fixes ? (
        <FixReview
          fixes={fixes}
          busy={!!busy}
          onCancel={() => setFixes(null)}
          onApply={(c) =>
            run("Applying and syncing…", async () => {
              await applyFixes(c);
              setFixes(null);
              setNotice({ ok: true, text: "Applied to manny.toml and synced to every agent." });
              onApplied();
            })
          }
        />
      ) : (
        <Chat
          history={history}
          busy={!!busy}
          initial={question}
          empty="Ask what agents have been doing, why something was blocked, or how to tighten the rules."
          onSend={send}
        />
      )}
      {busy && <p className="muted" role="status">{busy}</p>}
    </section>
  );
}

/** Each change is a ticked line: - removes from manny.toml, + adds to it. */
function FixReview({ fixes, busy, onApply, onCancel }: { fixes: Changes; busy: boolean; onApply: (c: Changes) => void; onCancel: () => void }) {
  const lines = (["remove", "add"] as const).flatMap((side) =>
    LISTS.flatMap(([k, label]) => fixes[side][k].map((v) => ({ id: `${side}:${k}:${v}`, side, k, label, v }))),
  );
  const [picked, setPicked] = useState(() => new Set(lines.map((l) => l.id)));
  const accepted = (): Changes => {
    const pick = (side: "add" | "remove") =>
      Object.fromEntries(LISTS.map(([k]) => [k, fixes[side][k].filter((v) => picked.has(`${side}:${k}:${v}`))])) as unknown as Changes["add"];
    return { summary: fixes.summary, add: pick("add"), remove: pick("remove") };
  };
  return (
    <div className="proposal">
      <p>{fixes.summary}</p>
      {lines.length === 0 ? (
        <p className="muted">No changes suggested.</p>
      ) : (
        <div className="diff">
          {lines.map((l) => (
            <label key={l.id} className={`check ${l.side}`}>
              <input
                type="checkbox"
                checked={picked.has(l.id)}
                onChange={(e) =>
                  setPicked((s) => {
                    const n = new Set(s);
                    if (e.target.checked) n.add(l.id);
                    else n.delete(l.id);
                    return n;
                  })
                }
              />
              <span className="sign">{l.side === "add" ? "+" : "−"}</span>
              <span className="muted">{l.label}</span> {l.k === "advisory" ? l.v : <code>{l.v}</code>}
            </label>
          ))}
        </div>
      )}
      <div className="row">
        <button type="button" className="primary" onClick={() => onApply(accepted())} disabled={busy || picked.size === 0}>
          Apply {picked.size} change{picked.size === 1 ? "" : "s"}
        </button>
        <button type="button" className="secondary" onClick={onCancel} disabled={busy}>
          Back to the chat
        </button>
      </div>
    </div>
  );
}
