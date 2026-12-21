import { useEffect, useState } from "react";
import { architectureModel, readBrief, type Level, type Snapshot } from "./api";

export type Tab = "journey" | "brief" | "brainstorm" | "diagrams" | "activity" | "rules" | "checks" | "ask";

export function ago(ts = 0): string {
  const s = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

export const Check = () => (
  <svg className="tick" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M3 8.5 6.5 12 13 4.5" />
  </svg>
);

/** Something was written beyond the headings, comments and hint of the template in manny-core's library.rs. */
const briefWritten = (md: string) =>
  md
    .replace(/<!--[\s\S]*?-->/g, "")
    .split("\n")
    .some((l) => l.trim() && !l.startsWith("#") && l.trim() !== "Tech stack, hosting, budget, deadlines, compliance.");

interface Fix { level: Level; title: string; detail: string; ask?: string; go?: Tab }

/** Plain words for the setup checks people meet most (check.rs in manny-core); any other message is shown as it is. */
function explain(message: string): { title: string; detail: string } {
  let m = message.match(/^(.+) was edited by hand/);
  if (m) return { title: `${m[1]} was changed by hand`, detail: "manny writes this file from manny.toml. Move the change into manny.toml, then run `manny sync`." };
  if (message.startsWith("manny.toml changed since")) return { title: "Your agents have not received the latest rules", detail: "manny.toml changed. Run `manny sync` in the project folder." };
  m = message.match(/^(.+) is (?:missing|not generated yet);/);
  if (m) return { title: `${m[1]} is missing`, detail: "manny writes this file. Run `manny sync` in the project folder to create it." };
  if (message.startsWith(".env is not gitignored")) return { title: "Your secrets file could be committed by mistake", detail: "Git does not ignore .env. Add it to .gitignore." };
  return { title: message, detail: "" };
}

function fixes(snap: Snapshot, drift: string[]): Fix[] {
  const list: Fix[] = [
    ...snap.setup.map((f) => ({ level: f.level, ...explain(f.message), ask: f.message })),
    ...snap.health.flatMap((p) => p.results.map((r) => ({ level: r.level, title: r.message, detail: "", ask: `${r.message} (${r.id})` }))),
  ].filter((f) => f.level !== "ok");
  // Same window as status() in manny-core's dashboard.rs, so an amber project always has its reason here.
  const blocked = snap.events.filter((e) => e.blocked && Date.now() / 1000 - (e.ts ?? 0) < 600).length;
  if (blocked) list.push({ level: "warn", title: `manny blocked ${blocked} action${blocked === 1 ? "" : "s"} in the last 10 minutes`, detail: "", go: "activity" });
  if (drift.length) list.push({ level: "warn", title: "The system map does not match the code", detail: "", go: "diagrams" });
  return list.sort((a, b) => Number(b.level === "error") - Number(a.level === "error"));
}

const Text = ({ text }: { text: string }) => text.split("`").map((t, i) => (i % 2 ? <code key={i}>{t}</code> : t));

/** The project's home: the next step, all five steps, and what needs fixing. */
export function JourneyView({ snap, onGo, onAsk }: { snap: Snapshot; onGo: (t: Tab) => void; onAsk: (question: string) => void }) {
  const [plan, setPlan] = useState<{ brief: boolean; model: boolean; drift: string[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    Promise.all([readBrief(), architectureModel("system")])
      .then(([b, a]) => live && setPlan({ brief: briefWritten(b.text), model: !!a.model, drift: a.drift }))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, []);

  if (error) return <div className="notice error" role="alert">Cannot read this project's progress: {error}</div>;
  if (!plan) return <div className="card next loading" role="status"><span className="sr-only">Loading</span></div>;

  const agents = snap.agents.filter((a) => a.enabled).map((a) => a.name);
  const anyAgent = agents.length ? new Intl.ListFormat("en", { type: "disjunction" }).format(agents) : "your agent";
  const steps: { name: string; tab: Tab; done: boolean; note?: string }[] = [
    { name: "Set up", tab: "rules", done: true },
    { name: "Brief", tab: "brief", done: plan.brief },
    { name: "Brainstorm", tab: "brainstorm", done: plan.model },
    { name: "Diagrams", tab: "diagrams", done: plan.model, note: plan.drift.length ? "Out of date" : undefined },
    { name: "Build", tab: "activity", done: false, note: snap.events.length ? `Last activity ${ago(snap.events[0].ts)}` : undefined },
  ];
  const at = steps.findIndex((s) => !s.done);
  const next = {
    brief: ["Say what you are building", "Write a few lines on what it is, who it is for and what matters most. Your agents read it first, and brainstorming starts from it.", "Write the brief"],
    brainstorm: ["Talk through how it should work", "Pick an AI and describe what you want. It reads your brief, then offers two ways to build it. Nothing is saved until you approve it.", "Start brainstorming"],
    activity: ["Build it with your agents", `Open the project folder in ${anyAgent} and start building. What agents edit and run shows up here, and you can add a rule against anything you don't want repeated.`, "See activity"],
  }[steps[at].tab as "brief" | "brainstorm" | "activity"];
  const todo = fixes(snap, plan.drift);

  return (
    <>
      <section className="card next">
        <h2>{next[0]}</h2>
        <p>{next[1]}</p>
        <button className="primary" onClick={() => onGo(steps[at].tab)}>{next[2]}</button>
      </section>
      <div className="journey">
        <ol className="stops" aria-label="Project steps">
          {steps.map((s, i) => (
            <li key={s.name}>
              <button className={`stop ${i === at ? "current" : ""}`} aria-current={i === at ? "step" : undefined} onClick={() => onGo(s.tab)}>
                <span className="n">{s.done ? <Check /> : i + 1}</span>
                <strong>{s.name}</strong>
                <span>{i === at ? "You are here" : (s.note ?? (s.done ? "Done" : "Not started"))}</span>
              </button>
            </li>
          ))}
        </ol>
        <section className="card fixes">
          <h2>{todo.length ? `${todo.length} thing${todo.length === 1 ? "" : "s"} to fix` : "Nothing to fix"}</h2>
          {todo.length === 0 && <p className="muted">Every check passes.</p>}
          <ul>
            {todo.map((f, i) => (
              <li key={i}>
                <strong><Text text={f.title} /></strong>
                {f.detail && <p><Text text={f.detail} /></p>}
                {f.go ? (
                  <button className="link" onClick={() => onGo(f.go!)}>{f.go === "activity" ? "See activity" : "Open the diagram"}</button>
                ) : (
                  <button className="link" onClick={() => onAsk(`How do I fix this? ${f.ask}`)}>Ask manny how to fix it</button>
                )}
              </li>
            ))}
          </ul>
          <button className="link" onClick={() => onGo("checks")}>See all checks</button>
        </section>
      </div>
    </>
  );
}
