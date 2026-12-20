import { useEffect, useState } from "react";
import {
  brainstormApply,
  brainstormChat,
  brainstormOptions,
  brainstormPropose,
  currentArchitecture,
  openLink,
  reviewArchitecture,
  saveArchitectureReview,
  type Choice,
  type Msg,
  type Proposal,
  type Review,
} from "./api";
import { Mermaid } from "./Diagrams";
import { Chat, LlmPicker, useLlm } from "./Chat";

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

/** Import an existing project's architecture, brainstorm, pick one of two options, then review and apply it. */
// Each project's brainstorm lives outside the view, so a running job and its result survive
// switching tabs: the job writes here and whichever view is open for that project shows it.
type Saved = {
  history: Msg[];
  busy: string | null;
  notice: Notice;
  proposal: Proposal | null;
  options: Choice[] | null;
  review: Review | null;
  current: { has_code: boolean; current: string } | null;
};
const saved = new Map<string, Saved>();
const listeners = new Map<string, Set<(s: Saved) => void>>();
const get = (root: string): Saved =>
  saved.get(root) ?? { history: chats.get(root) ?? [], busy: null, notice: null, proposal: null, options: null, review: null, current: null };
const put = (root: string, patch: Partial<Saved>) => {
  const s = { ...get(root), ...patch };
  saved.set(root, s);
  chats.set(root, s.history);
  listeners.get(root)?.forEach((f) => f(s));
};

export function BrainstormView({ root, onDiagrams }: { root: string; onDiagrams: () => void }) {
  const [llms, llm, setLlm] = useLlm();
  const [st, setSt] = useState<Saved>(() => get(root));
  useEffect(() => {
    const set = listeners.get(root) ?? new Set();
    listeners.set(root, set);
    set.add(setSt);
    setSt(get(root));
    currentArchitecture()
      .then((current) => put(root, { current }))
      .catch(() => {});
    return () => {
      set.delete(setSt);
    };
  }, [root]);
  const { history, busy, notice, proposal, options, review, current } = st;
  const setProposal = (proposal: Proposal | null) => put(root, { proposal });
  const setOptions = (options: Choice[] | null) => put(root, { options });
  const setReview = (review: Review | null) => put(root, { review });
  const setNotice = (notice: Notice) => put(root, { notice });

  const run = async (label: string, f: () => Promise<void>) => {
    put(root, { busy: label, notice: null });
    try {
      await f();
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    } finally {
      put(root, { busy: null });
    }
  };
  const send = (text: string) => {
    const next: Msg[] = [...history, { role: "user", text }];
    put(root, { history: next });
    run(`${llm} is thinking…`, async () => {
      const reply = await brainstormChat(llm, next);
      put(root, { history: [...next, { role: "assistant", text: reply }] });
    });
  };
  const importCurrent = () =>
    run(`${llm} is reading the code and mapping the current architecture… (this can take a few minutes)`, async () =>
      setReview(await reviewArchitecture(llm)),
    );
  const saveReview = (r: Review) =>
    run("Saving the current architecture and drawing it…", async () => {
      const res = await saveArchitectureReview(r, llm);
      put(root, { review: null, current: await currentArchitecture() });
      setNotice({
        ok: !res.draw_error,
        text: res.draw_error
          ? `Wrote ${res.wrote.join(", ")}. The map could not be drawn:\n${res.draw_error}`
          : `Saved the current architecture (${res.wrote.join(", ")}). Its diagrams are on the Diagrams tab. Next: describe what you want to build or change.`,
      });
    });
  const proposeOptions = () =>
    run(`${llm} is drafting two architectures from the knowledge base… (this can take a few minutes)`, async () =>
      setOptions(await brainstormOptions(llm, history)),
    );
  const choose = (c: Choice) =>
    run(`${llm} is designing "${c.name}" in full: architecture, rules and diagrams… (this can take a few minutes)`, async () => {
      put(root, { proposal: await brainstormPropose(llm, history, c), options: null });
    });
  const hasCurrent = !!current?.current.trim();
  const needsImport = !!current?.has_code && !hasCurrent;
  // Same order as the panels below: the step shown as current is the panel on screen.
  const stage = review || needsImport ? "import" : proposal ? "review" : options ? "choose" : "describe";
  const steps = [
    ...(current?.has_code || hasCurrent || review ? [["import", "Import current code"]] : []),
    ["describe", "Describe what to build"],
    ["choose", "Choose an option"],
    ["review", "Review and apply"],
  ];
  const at = steps.findIndex(([id]) => id === stage);

  return (
    <section className="card settings brainstorm">
      <div className="row">
        <h2 className="grow">Brainstorm</h2>
        <LlmPicker llms={llms} llm={llm} onChange={setLlm} disabled={!!busy} />
      </div>
      <ol className="steps" aria-label="Brainstorm steps">
        {steps.map(([id, label], i) => (
          <li key={id} className={i < at ? "done" : i === at ? "current" : undefined} aria-current={i === at ? "step" : undefined}>
            <span className="n" aria-hidden="true">{i < at ? "✓" : i + 1}</span>
            {label}
            {i < at && <span className="sr-only"> (done)</span>}
          </li>
        ))}
      </ol>
      <p className="hint">
        {review
          ? `Check what ${llm} found in the code. Edit the description and untick issues that are wrong. Nothing is saved until you click Save.`
          : stage === "import"
            ? `This project already has code, so start from what exists. manny sends ${llm} the file list, manifests, routes, schemas and CI files (never .env or key files). ${llm} describes the system as it is and flags its issues. You check the result before anything is saved.`
            : stage === "review"
              ? "This is the full draft of the option you chose. Edit the text and untick anything you don't want. No file changes until you click Apply."
              : stage === "choose"
                ? `Two ways to build it, based on the architecture knowledge base. Choose one and ${llm} drafts it in full for you to review. No files change yet.`
                : `Say what you want to build or change. ${llm} reads docs/PROJECT.md, ${hasCurrent ? "the imported architecture " : ""}and this chat, and changes no files. When the direction is clear, ask for two options below.`}
      </p>
      {needsImport && !review && (
        <div className="row">
          <button type="button" onClick={importCurrent} disabled={!!busy}>
            Import current architecture
          </button>
          <span className="muted">Takes a few minutes.</span>
        </div>
      )}
      {hasCurrent && !review && (
        <details className="current">
          <summary>Current architecture (imported){issueCount(current!.current)}</summary>
          <div className="md">{current!.current}</div>
          <div className="row">
            <button type="button" onClick={importCurrent} disabled={!!busy}>
              Import again
            </button>
            <span className="muted">Re-reads the code. You review the result before it replaces docs/architecture/current.md.</span>
          </div>
        </details>
      )}
      {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
      {review ? (
        <ReviewPanel review={review} busy={!!busy} onSave={saveReview} onCancel={() => setReview(null)} />
      ) : proposal ? (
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
                  : `Applied. Wrote ${r.wrote.join(", ")} and synced the agent files.`,
              });
              if (!r.draw_error && (p.plan || p.database)) onDiagrams();
            })
          }
        />
      ) : options ? (
        <Options options={options} busy={!!busy} onChoose={choose} onBack={() => setOptions(null)} />
      ) : needsImport ? null : (
        <Chat
          history={history}
          busy={!!busy}
          empty={
            current?.current.trim()
              ? "Say what you want to build or change, and which issues matter most."
              : "Start with what you're unsure about: the stack, the data, who signs in, what to leave out."
          }
          onSend={send}
        />
      )}
      {stage === "describe" && (
        <div className="row">
          <button type="button" onClick={proposeOptions} disabled={!!busy}>
            Propose 2 architectures
          </button>
          <span className="muted">Takes a few minutes. You pick one to draft in full; nothing is written yet.</span>
        </div>
      )}
      {/* Always mounted, so screen readers announce the text when a job starts. */}
      <div className={busy ? "busy" : "sr-only"} role="status">
        {busy}
      </div>
    </section>
  );
}

const issueCount = (md: string) => {
  const n = md.split("\n").filter((l) => l.startsWith("- **[")).length;
  return n ? ` · ${n} issue${n === 1 ? "" : "s"}` : "";
};

/** The imported architecture: what the LLM saw, before it is saved. */
function ReviewPanel({ review, busy, onSave, onCancel }: { review: Review; busy: boolean; onSave: (r: Review) => void; onCancel: () => void }) {
  const [summary, setSummary] = useState(review.summary);
  const [dropped, setDropped] = useState(new Set<number>());
  return (
    <div className="proposal">
      <h3>Current architecture</h3>
      <textarea className="brief" value={summary} onChange={(e) => setSummary(e.target.value)} aria-label="Current architecture" />
      <h3>Issues ({review.issues.length - dropped.size})</h3>
      {review.issues.length === 0 && <p className="muted">No issues flagged.</p>}
      <ul className="issues">
        {review.issues.map((i, n) => (
          <li key={n}>
            <label className="check">
              <input
                type="checkbox"
                checked={!dropped.has(n)}
                onChange={(e) =>
                  setDropped((s) => {
                    const t = new Set(s);
                    if (e.target.checked) t.delete(n);
                    else t.add(n);
                    return t;
                  })
                }
              />
              <span>
                <span className={`sev ${i.severity}`}>{i.severity}</span> <strong>{i.title}</strong>: {i.detail}
                {i.files.length > 0 && <span className="muted"> ({i.files.join(", ")})</span>}
              </span>
            </label>
          </li>
        ))}
      </ul>
      {review.database.trim() && (
        <>
          <h3>Data model found in the code</h3>
          <Mermaid text={review.database} />
        </>
      )}
      <p className="muted">
        Save writes docs/architecture/current.md{review.plan ? ", a system map of the code as it is" : ""}
        {review.database.trim() ? " and this data model" : ""} (shown on the Diagrams tab). Proposals start from it.
      </p>
      <div className="row">
        <button type="button" onClick={() => onSave({ ...review, summary, issues: review.issues.filter((_, n) => !dropped.has(n)) })} disabled={busy || !summary.trim()}>
          Save current architecture
        </button>
        <button type="button" className="link" onClick={onCancel} disabled={busy}>
          Discard
        </button>
      </div>
    </div>
  );
}

/** The two options side by side. */
function Options({ options, busy, onChoose, onBack }: { options: Choice[]; busy: boolean; onChoose: (c: Choice) => void; onBack: () => void }) {
  return (
    <>
      <div className="options">
        {options.map((o) => (
          <article className="option" key={o.name}>
            <h3>{o.name}</h3>
            <p className="md">{o.summary}</p>
            {o.diagram.trim() && <Mermaid text={o.diagram} />}
            <List title="Parts" items={o.components} />
            <List title="Pros" items={o.pros} />
            <List title="Cons" items={o.cons} />
            <List title="Fixes these imported issues" items={o.fixes} />
            {o.effort && (
              <p>
                <strong>Effort:</strong> {o.effort}
              </p>
            )}
            {o.references.length > 0 && (
              <p className="muted">
                Based on:{" "}
                {o.references.map((u, n) => (
                  <span key={u}>
                    {n > 0 && ", "}
                    <button type="button" className="link" onClick={() => openLink(u).catch(() => {})}>
                      {shortUrl(u)}
                    </button>
                  </span>
                ))}
              </p>
            )}
            <button type="button" onClick={() => onChoose(o)} disabled={busy}>
              Choose {o.name}
            </button>
          </article>
        ))}
      </div>
      <button type="button" className="link" onClick={onBack} disabled={busy}>
        Back to the chat
      </button>
    </>
  );
}

function List({ title, items }: { title: string; items: string[] }) {
  if (!items.length) return null;
  return (
    <div>
      <strong>{title}</strong>
      <ul>
        {items.map((i) => (
          <li key={i}>{i}</li>
        ))}
      </ul>
    </div>
  );
}

const shortUrl = (u: string) => u.replace(/^https:\/\/(www\.)?/, "").replace(/^github\.com\//, "").slice(0, 60);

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
          System map of the planned system{hasBlueprint ? "" : ": none proposed"} (parts, files and routes), saved in docs/diagrams/
        </label>
        <label className="check">
          <input type="checkbox" checked={withDb} disabled={!proposal.database.trim()} onChange={(e) => setWithDb(e.target.checked)} />
          Data model{proposal.database.trim() ? "" : ": none proposed"} (tables and relations, as Mermaid text), saved in docs/diagrams/database.mmd
        </label>
        {withDb && (
          <textarea aria-label="Database diagram (Mermaid)" rows={8} value={database} onChange={(e) => setDatabase(e.target.value)} />
        )}
      </fieldset>
      <p className="muted">
        Apply overwrites ARCHITECTURE.md, adds the ticked rules to manny.toml and syncs the agent files. The ticked diagrams
        replace the ones on the Diagrams tab, including any imported from the current code.
      </p>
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
