import { useCallback, useEffect, useState } from "react";
import mascot from "../../../../assets/mascot-128.png";
import {
  addProject,
  projects,
  removeProject,
  promote,
  selectProject,
  snapshot,
  type ManEvent,
  type Created,
  type ProjectEntry,
  type PromoteKind,
  type Snapshot,
} from "./api";
import { AskView } from "./Ask";
import { BrainstormView } from "./Brainstorm";
import { BriefView } from "./Brief";
import { DiagramsView } from "./Diagrams";
import { ArchitecturesView } from "./Architectures";
import { LibraryView } from "./Library";
import { NewProjectView } from "./NewProject";
import { SettingsView } from "./Settings";

type Tab = "ask" | "brief" | "brainstorm" | "diagrams" | "health" | "map" | "timeline";
/** What the main area shows: the selected project, or one of the sidebar pages. */
type View = "project" | "new" | "library" | "architectures" | "settings";
type Notice = { ok: boolean; text: string } | null;
type Promote = (kind: PromoteKind, value: string) => void;

const REFRESH_MS = 3000;
// Every project gets a full status check, so the list refreshes less often than the dashboard.
const PROJECTS_REFRESH_MS = 10000;

function ago(ts = 0): string {
  const s = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

export function App() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("health");
  const [notice, setNotice] = useState<Notice>(null);
  const [list, setList] = useState<ProjectEntry[]>([]);
  const [view, setView] = useState<View>("project");
  const [newTemplate, setNewTemplate] = useState<string | undefined>();

  const load = useCallback(async () => {
    try {
      setSnap(await snapshot());
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const loadList = useCallback(async () => {
    try {
      setList(await projects());
    } catch {
      // The dashboard shows the error; keep the last list.
    }
  }, []);

  useEffect(() => {
    load();
    loadList();
    const a = setInterval(load, REFRESH_MS);
    const b = setInterval(loadList, PROJECTS_REFRESH_MS);
    return () => {
      clearInterval(a);
      clearInterval(b);
    };
  }, [load, loadList]);

  const switchTo = async (path: string | null) => {
    if (!path) return;
    setView("project");
    setNotice(null);
    setSnap(null);
    load();
    loadList();
  };

  const onSelect = async (path: string) => {
    try {
      await selectProject(path);
      switchTo(path);
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
  };

  const onAdd = async () => {
    try {
      switchTo(await addProject());
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
  };

  const onCreated = (c: Created) => {
    switchTo(c.path);
    setTab("brief");
    if (c.gemini_install.length)
      setNotice({ ok: true, text: `Created. Gemini installs extensions per user; run: ${c.gemini_install.join(" && ")}` });
  };

  const openNew = (template?: string) => {
    setNewTemplate(template);
    setView("new");
  };

  const onRemove = async (path: string) => {
    await removeProject(path);
    loadList();
  };

  const doPromote: Promote = async (kind, value) => {
    try {
      setNotice({ ok: true, text: await promote(kind, value) });
    } catch (e) {
      setNotice({ ok: false, text: String(e) });
    }
    load();
  };

  const level = error ? "error" : (snap?.status ?? "ok");
  return (
    <div className="layout">
      <Explorer
        list={list}
        onSelect={onSelect}
        onAdd={onAdd}
        view={view}
        onNew={() => openNew()}
        onView={setView}
      />
      {view !== "project" ? (
        <div className="content">
          {view === "settings" ? (
            <SettingsView list={list} onRemove={onRemove} />
          ) : view === "architectures" ? (
            <ArchitecturesView />
          ) : view === "library" ? (
            <LibraryView onNewProject={openNew} />
          ) : (
            <NewProjectView key={newTemplate} initialTemplate={newTemplate} onCreated={onCreated} />
          )}
        </div>
      ) : (
      <div className="content">
        <header>
          <img className="mascot" src={mascot} alt="manny the chef manatee" />
          <div className="title">
            <h1>{snap?.name ?? "manny"}</h1>
            <p className="path">{snap?.root}</p>
          </div>
          <nav aria-label="Project views">
            {(
              [
                ["brief", "Brief"],
                ["brainstorm", "Brainstorm"],
                ["diagrams", "Diagrams"],
                ["health", "Health & Readiness"],
                ["map", "Rule & Config Map"],
                ["timeline", "Violation Timeline"],
                ["ask", "Ask manny"],
              ] as const
            ).map(([id, label]) => (
              <button key={id} className={`tab ${tab === id ? "active" : ""}`} aria-current={tab === id ? "page" : undefined} onClick={() => setTab(id)}>
                {label}
              </button>
            ))}
          </nav>
          <span className={`badge ${level}`}>{error ? "Out of alignment" : (snap?.status_text ?? "Loading")}</span>
        </header>
        {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
        <main>
          {error ? (
            <div className="card error" role="alert">
              <h2>Cannot read this project</h2>
              <p>{error}</p>
              <p>Run `manny init` in the project, or open manny-app with a project path.</p>
            </div>
          ) : !snap ? null : tab === "brief" ? (
            <BriefView root={snap.root} />
          ) : tab === "brainstorm" ? (
            <BrainstormView root={snap.root} onDiagrams={() => setTab("diagrams")} />
          ) : tab === "diagrams" ? (
            <DiagramsView root={snap.root} />
          ) : tab === "ask" ? (
            <AskView root={snap.root} onApplied={load} />
          ) : tab === "health" ? (
            <HealthView snap={snap} />
          ) : tab === "map" ? (
            <MapView snap={snap} onPromote={doPromote} />
          ) : (
            <TimelineView snap={snap} onPromote={doPromote} />
          )}
        </main>
      </div>
      )}
    </div>
  );
}

function Explorer({
  list,
  onSelect,
  onAdd,
  view,
  onNew,
  onView,
}: {
  list: ProjectEntry[];
  onSelect: (path: string) => void;
  onAdd: () => void;
  view: View;
  onNew: () => void;
  onView: (v: View) => void;
}) {
  const settingsOpen = view !== "project";
  const page = (v: View, label: React.ReactNode, className = "") => (
    <button
      className={`project ${className} ${view === v ? "active" : ""}`}
      aria-current={view === v ? "page" : undefined}
      onClick={() => onView(v)}
    >
      {label}
    </button>
  );
  return (
    <aside className="sidebar" aria-label="Projects">
      <h2 className="sidebar-title">Projects</h2>
      {list.length === 0 && <p className="muted sidebar-empty">No manny projects yet.</p>}
      <ul className="projects">
        {list.map((p) => (
          <li key={p.path}>
            <button
              className={`project ${p.current && !settingsOpen ? "active" : ""}`}
              title={p.path}
              aria-current={p.current && !settingsOpen ? "page" : undefined}
              onClick={() => onSelect(p.path)}
            >
              <span className={`dot ${p.status}`} role="img" aria-label={p.status} />
              <span className="project-name">{p.name}</span>
            </button>
          </li>
        ))}
      </ul>
      <button className={`add-project ${view === "new" ? "active" : ""}`} onClick={onNew}>
        + New project
      </button>
      <button className="project open-project" onClick={onAdd}>
        Open existing…
      </button>
      {page("library", <><span aria-hidden="true">📚</span> Library</>, "settings-link")}
      {page("architectures", <><span aria-hidden="true">🏛</span> Architectures</>)}
      {page("settings", <><span aria-hidden="true">⚙</span> Settings</>)}
    </aside>
  );
}

function HealthView({ snap }: { snap: Snapshot }) {
  return (
    <>
      <section className="grid">
        {snap.health.map((p) => (
          <div className="card" key={p.pack}>
            <div className="card-head">
              <h2>{p.pack}</h2>
              <span className={`score ${p.score_class}`}>{p.score}</span>
            </div>
            <p className="muted">pack {p.version}</p>
            <ul className="checks">
              {p.results.map((r) => (
                <li className={r.level} key={r.id}>
                  <span className="dot" />
                  <span className="sr-only">{r.level}:</span>
                  <div>
                    <div className="check-id">{r.id}</div>
                    <div className="check-msg">{r.message}</div>
                    {r.level === "error" && <div className="source">source: {r.source}</div>}
                  </div>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </section>
      <section className="card">
        <h2>Setup readiness</h2>
        <p className="muted">Same checks as `manny check --setup`.</p>
        <ul className="checks">
          {snap.setup.map((f, i) => (
            <li className={f.level} key={i}>
              <span className="dot" />
              <span className="sr-only">{f.level}:</span>
              <div className="check-msg">{f.message}</div>
            </li>
          ))}
        </ul>
      </section>
    </>
  );
}

function MapView({ snap, onPromote }: { snap: Snapshot; onPromote: Promote }) {
  return (
    <>
      <section className="grid">
        {snap.agents.map((a) => (
          <div className={a.enabled ? "card" : "card disabled"} key={a.name}>
            <div className="card-head">
              <h2>{a.name}</h2>
              {!a.enabled && <span className="muted">disabled</span>}
            </div>
            <p className="muted">Loads, in order:</p>
            <ol className="files">
              {a.files.map(([file, exists]) => (
                <li className={exists ? "ok" : "error"} key={file}>
                  <code>{file}</code>
                  {!exists && <span className="muted"> missing</span>}
                </li>
              ))}
            </ol>
            {a.issues.map((f, i) => (
              <div className={`issue ${f.level}`} key={i}>
                {f.message}
              </div>
            ))}
          </div>
        ))}
      </section>
      <section className="card">
        <h2>Rules</h2>
        <p className="muted">
          <span className="chip warn">Advisory</span> rules are only text the agent may ignore.{" "}
          <span className="chip ok">Enforced</span> rules are checked by manny hook before every edit or command.
        </p>
        <h3>Advisory</h3>
        {snap.advisory.map((rule) => (
          <AdvisoryRule key={rule} rule={rule} onPromote={onPromote} />
        ))}
        <h3>Enforced</h3>
        <div className="chips">
          {snap.enforced.map(([kind, value]) => (
            <span className="chip ok" title={kind} key={`${kind}:${value}`}>
              <b>{kind}</b> {value}
            </span>
          ))}
        </div>
      </section>
    </>
  );
}

function AdvisoryRule({ rule, onPromote }: { rule: string; onPromote: Promote }) {
  const [value, setValue] = useState("");
  return (
    <div className="advisory">
      <span className="chip warn">{rule}</span>
      <div className="promote">
        <input
          placeholder="path glob or command that enforces this"
          aria-label={`Enforce: ${rule}`}
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
        <button onClick={() => onPromote("protect", value)}>Protect path</button>
        <button onClick={() => onPromote("block", value)}>Block command</button>
      </div>
    </div>
  );
}

function TimelineView({ snap, onPromote }: { snap: Snapshot; onPromote: Promote }) {
  if (snap.events.length === 0) {
    return (
      <div className="card">
        <h2>No events yet</h2>
        <p className="muted">Events appear here as agents run tools in this project (from ~/.manny/events.jsonl).</p>
      </div>
    );
  }
  return (
    <section className="card">
      <table className="timeline">
        <thead>
          <tr>
            <th>When</th>
            <th>Agent</th>
            <th>Tool</th>
            <th>Target</th>
            <th>Decision</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {snap.events.map((e, i) => (
            <TimelineRow key={i} event={e} onPromote={onPromote} />
          ))}
        </tbody>
      </table>
    </section>
  );
}

function TimelineRow({ event: e, onPromote }: { event: ManEvent; onPromote: Promote }) {
  const target = e.target ?? "";
  return (
    <tr className={e.blocked ? "blocked" : ""}>
      <td className="muted">{ago(e.ts)}</td>
      <td>{e.kind === "hook" ? e.agent : e.kind}</td>
      <td>
        <code>{e.tool}</code>
      </td>
      <td>
        <code>{e.kind === "verify" ? "end-of-turn gate" : target}</code>
      </td>
      <td>
        <span className={e.blocked ? "chip error" : "chip"}>{e.decision}</span>
      </td>
      <td>
        {e.kind === "hook" && !e.blocked && (
          <button
            title="Add to manny.toml so this is blocked next time"
            onClick={() => onPromote(e.shell ? "block" : "protect", target)}
          >
            {e.shell ? "Block command" : "Protect path"}
          </button>
        )}
      </td>
    </tr>
  );
}
