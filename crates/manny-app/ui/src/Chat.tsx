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

export function LlmPicker({ llms, llm, onChange, disabled }: { llms: string[]; llm: string; onChange: (n: string) => void; disabled: boolean }) {
  return (
    <label className="inline">
      with{" "}
      <select value={llm} onChange={(e) => onChange(e.target.value)} disabled={disabled}>
        {llms.map((n) => (
          <option key={n}>{n}</option>
        ))}
      </select>
    </label>
  );
}

/** A message list and composer. Enter sends, Shift+Enter starts a new line. */
export function Chat({ history, busy, empty, onSend }: { history: Msg[]; busy: boolean; empty: string; onSend: (text: string) => void }) {
  const [draft, setDraft] = useState("");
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
        <button type="button" onClick={send} disabled={busy || !draft.trim()}>
          Send
        </button>
      </div>
    </>
  );
}
