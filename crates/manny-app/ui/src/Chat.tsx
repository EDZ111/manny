import { useEffect, useRef, useState } from "react";
import { getSettings, type Msg } from "./api";

/** The LLMs the user can pick, and the one picked (Settings' default to start). */
export function useLlm(): [string[], string, (n: string) => void] {
  const [llms, setLlms] = useState<string[]>(["claude", "codex", "gemini", "http"]);
  const [llm, setLlm] = useState("claude");
  useEffect(() => {
    getSettings()
      .then((s) => {
        setLlms(s.llms);
        if (s.settings.llm) setLlm(s.settings.llm);
      })
      .catch(() => {});
  }, []);
  return [llms, llm, setLlm];
}

// Suggestions only: any model name the CLI accepts can be typed.
const MODELS: Record<string, string[]> = {
  claude: ["opus", "sonnet", "haiku"],
  gemini: ["gemini-2.5-pro", "gemini-2.5-flash"],
  codex: ["gpt-5", "gpt-5-codex"],
};

/** Picks the LLM and, optionally, its model; the value is `name` or `name:model`. */
export function LlmPicker({ llms, llm, onChange, disabled }: { llms: string[]; llm: string; onChange: (n: string) => void; disabled: boolean }) {
  const i = llm.indexOf(":");
  const name = i < 0 ? llm : llm.slice(0, i);
  const model = i < 0 ? "" : llm.slice(i + 1);
  const set = (n: string, m: string) => onChange(m.trim() ? `${n}:${m.trim()}` : n);
  return (
    <span className="inline llm-picker">
      <label>
        with{" "}
        <select value={name} onChange={(e) => set(e.target.value, "")} disabled={disabled}>
          {llms.map((n) => (
            <option key={n}>{n}</option>
          ))}
        </select>
      </label>
      <input
        aria-label="Model"
        placeholder="default model"
        list={`models-${name}`}
        value={model}
        onChange={(e) => set(name, e.target.value)}
        disabled={disabled}
        size={14}
      />
      <datalist id={`models-${name}`}>
        {(MODELS[name] ?? []).map((m) => (
          <option key={m} value={m} />
        ))}
      </datalist>
    </span>
  );
}

/** A message list and composer. Enter sends, Shift+Enter starts a new line. */
export function Chat({ history, busy, empty, initial = "", onSend }: { history: Msg[]; busy: boolean; empty: string; initial?: string; onSend: (text: string) => void }) {
  const [draft, setDraft] = useState(initial);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [history]);
  const send = () => {
    const text = draft.trim();
    if (!text || busy) return;
    setDraft("");
    onSend(text);
  };
  return (
    <>
      <div className="chat" aria-live="polite">
        {history.length === 0 && <p className="muted">{empty}</p>}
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
        <button type="button" className="primary" onClick={send} disabled={busy || !draft.trim()}>
          Send
        </button>
      </div>
    </>
  );
}
