import { useEffect, useState } from "react";
import { AccountsCard } from "./Accounts";
import { getSettings, saveSettings, type ProjectEntry, type Settings, type SettingsInfo } from "./api";

type Notice = { ok: boolean; text: string } | null;

/** Global defaults for every project, saved in ~/.manny/config.toml. */
export function SettingsView({ list, onRemove }: { list: ProjectEntry[]; onRemove: (path: string) => Promise<void> }) {
  const [info, setInfo] = useState<SettingsInfo | null>(null);
  const [form, setForm] = useState<Settings | null>(null);
  const [notice, setNotice] = useState<Notice>(null);

  useEffect(() => {
    getSettings()
      .then((i) => {
        setInfo(i);
        setForm(i.settings);
      })
      .catch((e) => setNotice({ ok: false, text: String(e) }));
  }, []);

  const set = (key: keyof Settings) => (e: { target: { value: string } }) =>
    setForm((f) => (f ? { ...f, [key]: e.target.value } : f));

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!form) return;
    try {
      setForm(await saveSettings(form));
      setNotice({ ok: true, text: "Saved. New commands use these settings." });
    } catch (err) {
      setNotice({ ok: false, text: String(err) });
    }
  };

  const remove = async (path: string) => {
    try {
      await onRemove(path);
    } catch (err) {
      setNotice({ ok: false, text: String(err) });
    }
  };

  return (
    <>
      <header>
        <div className="title">
          <h1>Settings</h1>
          <p className="path">Global defaults for every project, saved in ~/.manny/config.toml</p>
        </div>
      </header>
      {notice && <div className={`notice ${notice.ok ? "ok" : "error"}`} role={notice.ok ? "status" : "alert"}>{notice.text}</div>}
      <main>
        <AccountsCard />
        {form && info && (
          <form className="card settings" onSubmit={save}>
            <h2>LLM</h2>
            <p className="muted">
              Used by <code>manny brainstorm</code> and <code>manny check --deep</code>. The <code>--llm</code> flag and{" "}
              <code>MANNY_LLM*</code> environment variables override these.
            </p>
            <label>
              Backend
              <select value={form.llm} onChange={set("llm")}>
                <option value="">Not set (ask each time)</option>
                {info.llms.map((n) => (
                  <option key={n} value={n}>
                    {n === "http" ? "http (OpenAI-compatible endpoint, e.g. Ollama)" : `${n} CLI`}
                  </option>
                ))}
              </select>
            </label>
            {form.llm === "http" && (
              <>
                <label>
                  Model
                  <input value={form.llm_model} onChange={set("llm_model")} placeholder="e.g. qwen3" required />
                </label>
                <label>
                  Endpoint URL
                  <input value={form.llm_url} onChange={set("llm_url")} placeholder={info.default_llm_url} />
                </label>
                <p className="muted">
                  API keys are never saved to disk. Set <code>MANNY_LLM_API_KEY</code> in your environment if the endpoint
                  needs one.
                </p>
              </>
            )}
            <h2>Best-practice packs</h2>
            <label>
              <span>
                Packs URL for <code>manny update</code>
              </span>
              <input value={form.packs_url} onChange={set("packs_url")} placeholder={info.default_packs_url} />
            </label>
            <div>
              <button type="submit">Save settings</button>
            </div>
          </form>
        )}
        <section className="card">
          <h2>Projects in the explorer</h2>
          <p className="muted">Removing only hides a project here; its files are not touched. Add it again any time.</p>
          <ul className="rows">
            {list.map((p) => (
              <li key={p.path}>
                <span className={`dot ${p.status}`} role="img" aria-label={p.status} />
                <span className="grow" title={p.path}>
                  <strong>{p.name}</strong> <span className="muted">{p.path}</span>
                </span>
                {p.current ? (
                  <span className="muted">open</span>
                ) : (
                  <button onClick={() => remove(p.path)}>Remove</button>
                )}
              </li>
            ))}
          </ul>
        </section>
      </main>
    </>
  );
}
