import { useCallback, useEffect, useState } from "react";
import mascot from "../../../../assets/mascot-128.png";
import {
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
import { ago, JourneyView, type Tab } from "./Journey";
import { LibraryView } from "./Library";
import { NewProjectView } from "./NewProject";
import { SettingsView } from "./Settings";

/** The header's five areas; an area with several screens shows them as a second row. */
const AREAS: [string, [Tab, string][]][] = [
  ["Journey", [["journey", "Journey"]]],
  ["Plan", [["brief", "Brief"], ["brainstorm", "Brainstorm"], ["diagrams", "Diagrams"]]],
  ["Activity", [["activity", "Activity"]]],
  ["Rules", [["rules", "Rules"], ["checks", "Checks"]]],
  ["Ask manny", [["ask", "Ask manny"]]],
];
/** What the main area shows: the selected project, or one of the sidebar pages. */
type View = "project" | "new" | "library" | "architectures" | "settings";
type Notice = { ok: boolean; text: string } | null;
type Promote = (kind: PromoteKind, value: string) => void;

const REFRESH_MS = 3000;
// Every project gets a full status check, so the list refreshes less often than the dashboard.
const PROJECTS_REFRESH_MS = 10000;

export function App() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("journey");
  const [notice, setNotice] = useState<Notice>(null);
  const [list, setList] = useState<ProjectEntry[]>([]);
  const [view, setView] = useState<View>("project");
  const [question, setQuestion] = useState("");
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

  const go = (t: Tab) => {
    setTab(t);
    setNotice(null);
    setQuestion("");
  };
  const ask = (q: string) => {
    go("ask");
    setQuestion(q);
  };

  const switchTo = async (path: string | null) => {
    if (!path) return;
    setView("project");
    go("journey");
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

  const onCreated = (c: Created) => {
    switchTo(c.path);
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

  const [area, subtabs] = AREAS.find(([, tabs]) => tabs.some(([id]) => id === tab))!;
  return (
    <div className="layout">
      <Explorer
        list={list}
        onSelect={onSelect}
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
          <div className="title">
            <h1>{snap?.name ?? "manny"}</h1>
            <p className="path">{snap?.root}</p>
          </div>
          <nav aria-label="Project views">
            {AREAS.map(([label, tabs]) => {
              const active = tabs.some(([id]) => id === tab);
              return (
                <button key={label} className={`tab ${active ? "active" : ""}`} aria-current={active ? "page" : undefined} onClick={() => go(tabs[0][0])}>
                  {label}
                </button>
              );
            })}
          </nav>
        </header>
        {!error && subtabs.length > 1 && (
          <nav className="subtabs" aria-label={area}>
            {subtabs.map(([id, label]) => (
              <button key={id} className={`tab ${tab === id ? "active" : ""}`} aria-current={tab === id ? "page" : undefined} onClick={() => go(id)}>
                {label}
              </button>
            ))}
          </nav>
        )}
        {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
        <main>
          {error ? (
            <div className="card error" role="alert">
              <h2>Cannot read this project</h2>
              <p>{error}</p>
              <p>Run `manny init` in the project, or open manny-app with a project path.</p>
            </div>
          ) : !snap ? null : tab === "journey" ? (
            <JourneyView key={snap.root} snap={snap} onGo={go} onAsk={ask} />
          ) : tab === "brief" ? (
            <BriefView key={snap.root} root={snap.root} />
          ) : tab === "brainstorm" ? (
            <BrainstormView key={snap.root} root={snap.root} onDiagrams={() => go("diagrams")} />
          ) : tab === "diagrams" ? (
            <DiagramsView key={snap.root} root={snap.root} onBrainstorm={() => go("brainstorm")} />
          ) : tab === "ask" ? (
            <AskView key={snap.root} root={snap.root} question={question} onApplied={load} />
          ) : tab === "checks" ? (
            <ChecksView snap={snap} />
          ) : tab === "rules" ? (
            <RulesView snap={snap} onPromote={doPromote} />
          ) : (
            <ActivityView snap={snap} onPromote={doPromote} />
          )}
        </main>
      </div>
      )}
    </div>
  );
}

const STATE = { ok: "All good", warn: "To check", error: "To fix" };

function Explorer({
  list,
  onSelect,
  view,
  onNew,
  onView,
}: {
  list: ProjectEntry[];
  onSelect: (path: string) => void;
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
      <p className="brand">
        <img src={mascot} alt="" />
        manny
      </p>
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
              <span className="project-name">{p.name}</span>
              <span className={`state ${p.status}`}>{STATE[p.status]}</span>
            </button>
          </li>
        ))}
      </ul>
      <button className={`add-project ${view === "new" ? "active" : ""}`} onClick={onNew}>
        Add project
      </button>
      {page("library", "Library", "settings-link")}
      {page("architectures", "Architectures")}
      {page("settings", "Settings")}
    </aside>
  );
}

function ChecksView({ snap }: { snap: Snapshot }) {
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
                    <div className="check-msg">{r.message}</div>
                    <div className="source">{r.id}</div>
                    {r.level === "error" && <div className="source">source: {r.source}</div>}
                  </div>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </section>
      <section className="card">
        <h2>Setup</h2>
        <p className="muted">The same checks as <code>manny check --setup</code>.</p>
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

function RulesView({ snap, onPromote }: { snap: Snapshot; onPromote: Promote }) {
  return (
    <>
      <section className="card">
        <h2>Rules</h2>
        <p className="muted">
          Guidance is text your agents read and may ignore. Enforced rules are checked before an agent edits a file or
          runs a command; for commands this is best effort.
        </p>
        <h3>Guidance</h3>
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
      <h2>What each agent reads</h2>
      <section className="grid">
        {snap.agents.map((a) => (
          <div className={a.enabled ? "card" : "card disabled"} key={a.name}>
            <div className="card-head">
              <h2>{a.name}</h2>
              {!a.enabled && <span className="muted">disabled</span>}
            </div>
            <p className="muted">Reads these files, in order:</p>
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
    </>
  );
}

function AdvisoryRule({ rule, onPromote }: { rule: string; onPromote: Promote }) {
  const [value, setValue] = useState("");
  return (
    <div className="advisory">
      <span className="rule">{rule}</span>
      <div className="promote">
        <input
          placeholder="File or command, e.g. src/billing/**"
          aria-label={`Enforce: ${rule}`}
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
        <button onClick={() => onPromote("protect", value)}>Protect file</button>
        <button onClick={() => onPromote("block", value)}>Block command</button>
      </div>
    </div>
  );
}

function ActivityView({ snap, onPromote }: { snap: Snapshot; onPromote: Promote }) {
  if (snap.events.length === 0) {
    return (
      <div className="card">
        <h2>No activity yet</h2>
        <p className="muted">When an agent edits a file or runs a command in this project, it shows up here.</p>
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
            <th>File or command</th>
            <th>Result</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {snap.events.map((e, i) => (
            <ActivityRow key={i} event={e} onPromote={onPromote} />
          ))}
        </tbody>
      </table>
    </section>
  );
}

const RESULT: Record<string, string> = { allow: "Allowed", block: "Blocked", violation: "Rule broken" };

function ActivityRow({ event: e, onPromote }: { event: ManEvent; onPromote: Promote }) {
  const target = e.target ?? "";
  return (
    <tr className={e.blocked ? "blocked" : ""}>
      <td className="muted">{ago(e.ts)}</td>
      <td>{e.kind === "hook" ? e.agent : e.kind}</td>
      <td>
        <code>{e.tool}</code>
      </td>
      <td>
        <code>{e.kind === "verify" ? "Checks at the end of a turn" : target}</code>
      </td>
      <td>
        <span className={e.blocked ? "chip error" : "chip"}>{RESULT[e.decision ?? ""] ?? e.decision}</span>
      </td>
      <td>
        {e.kind === "hook" && !e.blocked && (
          <button
            title="Add to manny.toml so this is blocked next time"
            onClick={() => onPromote(e.shell ? "block" : "protect", target)}
          >
            {e.shell ? "Block command" : "Protect file"}
          </button>
        )}
      </td>
    </tr>
  );
}
