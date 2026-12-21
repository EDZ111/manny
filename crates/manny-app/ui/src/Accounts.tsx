import { useCallback, useEffect, useState } from "react";
import { accounts, login, type Account } from "./api";

const LABEL: Record<string, string> = { claude: "Claude", gemini: "Gemini" };
const HOW: Record<string, string> = {
  claude: "A terminal opens and your browser asks you to sign in to your Claude account.",
  gemini: "A terminal opens Gemini: choose “Sign in with Google”, finish in the browser, then type /quit.",
};
const SIGN_IN: Record<string, string> = { claude: "Sign in to Claude", gemini: "Sign in with Google" };
const INSTALL: Record<string, string> = {
  claude: "npm install -g @anthropic-ai/claude-code",
  gemini: "npm install -g @google/gemini-cli",
};

/** Sign in to the CLIs manny runs. Their own login flows run; manny never sees credentials. */
export function AccountsCard() {
  const [list, setList] = useState<Account[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    accounts()
      .then((a) => {
        setList(a);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, []);
  useEffect(() => {
    refresh();
    // Coming back from the terminal or the browser is the moment the status may have changed.
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [refresh]);

  const start = async (name: string) => {
    try {
      await login(name);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <section className="card settings">
      <div className="row">
        <h2 className="grow">Accounts</h2>
        <button type="button" className="secondary" onClick={refresh}>
          Check again
        </button>
      </div>
      <p className="muted">
        manny runs these CLIs with your own subscription. Signing in happens in the CLI itself; manny only checks whether
        you are signed in.
      </p>
      {error && <div className="notice error" role="alert">{error}</div>}
      {!list && !error && <p className="muted" role="status">Checking…</p>}
      <ul className="accounts">
        {list?.map((a) => (
          <li key={a.name}>
            <span className={`dot ${a.signed_in ? "ok" : a.installed ? "warn" : "error"}`} aria-hidden="true" />
            <div className="grow">
              <strong>{LABEL[a.name] ?? a.name}</strong>
              <div className="muted">{a.detail}</div>
              {!a.installed && <code>{INSTALL[a.name]}</code>}
              {a.installed && !a.signed_in && <div className="muted">{HOW[a.name]}</div>}
            </div>
            {a.installed && (
              <button type="button" className={a.signed_in ? "secondary" : ""} onClick={() => start(a.name)}>
                {a.signed_in ? "Switch account" : SIGN_IN[a.name]}
              </button>
            )}
            {a.installed && a.name === "claude" && (
              <button type="button" className="secondary" onClick={() => start("claude-sso")}>
                Sign in with SSO
              </button>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
