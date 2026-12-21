# manny

<p align="center"><img src="assets/mascot.png" alt="manny, a manatee in a chef's hat" width="200"></p>

> Calm, deterministic governance for AI coding agents.

**Mascot & Symbol:** A friendly manatee wearing a white chef's hat (`assets/mascot.png`) — calm, steady, and keeping the kitchen in order.

**manny** is a cross-platform Rust CLI and local visual dashboard that keeps AI coding agents (**Claude Code**, **Codex**, and **Gemini CLI**) aligned across all your repositories. It helps you architect and harden new projects before writing code, turns advisory Markdown instructions into deterministic, code-enforced guardrails, and audits your project rules against updatable provider best practices.

---

## Status

**Phases 1–4 are working:** `manny init`, `sync`, `check [--setup]`, `hook`, `verify`, `health [--deep]`, `update`, `brainstorm`, `watch` and `ui` (the desktop dashboard).

```sh
cargo install --path crates/manny-cli   # installs the `manny` binary (must be on PATH for hooks)
cd your-project
manny init --template rust-cli          # or: manny init --list
manny check --setup                     # exits 1 on any error
manny verify                            # run at the end of an agent's turn
manny health                            # best-practice scorecard (zero tokens)
manny health --deep --llm claude        # plus a semantic review by your own LLM
manny brainstorm --llm claude           # architecture interview -> ARCHITECTURE.md + manny.toml
manny update                            # fetch the latest best-practice packs
manny watch                             # log uncommitted changes to protected paths as they happen
manny ui                                # open the desktop dashboard for this project
manny ui --export report.html           # static, shareable HTML report (no app needed)
```

The dashboard is a separate Tauri v2 app with a React + TypeScript frontend (in `crates/manny-app/ui`). It needs Node.js to build:

```sh
npm --prefix crates/manny-app/ui ci && npm --prefix crates/manny-app/ui run build
cargo install --path crates/manny-app --features custom-protocol   # embeds ui/dist
```

To build installers instead, run `npm --prefix crates/manny-app/ui ci`, then `npm --prefix crates/manny-app/ui exec -- tauri build` from `crates/manny-app` (it builds the UI itself). Output goes to `target/release/bundle/`: `.app` and `.dmg` on macOS, `.msi` and NSIS `.exe` on Windows, `.deb`, `.rpm` and AppImage on Linux. Each OS can only build its own installers. The installers are not code-signed yet, so macOS Gatekeeper and Windows SmartScreen will warn on first launch. `manny ui` finds an app installed in `/Applications` or `~/Applications`.

For development with hot reload, run `npm --prefix crates/manny-app/ui run dev` in one terminal and `cargo run -p manny-app -- /path/to/project` in another: debug builds load the Vite dev server, so React edits show up without restarting. `npm run dev` alone also works in any browser at http://localhost:5173 for UI work: outside Tauri, dev builds show sample data (`ui/src/mock.ts`, never included in production builds). On Linux the app needs WebKitGTK and libappindicator (`libwebkit2gtk-4.1-dev libayatana-appindicator3-dev` on Debian/Ubuntu). A project explorer on the left lists every manny project it knows (ones you add with **Add project**, saved in `~/.manny/projects.json`, plus any project agents have run in) with its status; click one to switch. **Settings** at the bottom of the sidebar edits global defaults in `~/.manny/config.toml` (`llm`, `llm_model`, `llm_url`, `packs_url`); `--llm`/`--url` flags and `MANNY_*` environment variables still win, and API keys are only read from `MANNY_LLM_API_KEY`, never saved. Settings also removes projects from the explorer (their files are untouched). A project opens on **Journey**: the next step, all five steps (set up, brief, brainstorm, diagrams, build) and a list of what needs fixing. The other areas are **Plan** (brief, brainstorm, diagrams), **Activity** (what agents did, where an allowed edit or command can be blocked with one click), **Rules** (guidance vs. enforced rules, which files each agent loads, and a Checks screen with pack scores and setup checks) and **Ask manny**. Status refreshes every 3 seconds. Promoting a rule adds it to `manny.toml` and runs `manny sync`. The tray dot is green when everything passes, amber for warnings, failed best-practice checks or a block in the last 10 minutes, and red for drift or failed setup checks. Closing the window keeps manny in the tray; quit from the tray menu. `manny ui --export <file.html>` writes the same three views as one self-contained HTML file (inline styles and mascot, no scripts, times in UTC) that you can attach or share; it needs only the `manny` binary.

`--llm` (or `MANNY_LLM`) picks your LLM: `claude`, `codex` or `gemini` runs that CLI non-interactively in an empty temporary directory; `http` calls any OpenAI-compatible endpoint using `MANNY_LLM_URL` (default: local Ollama, `http://localhost:11434/v1`), `MANNY_LLM_MODEL` and `MANNY_LLM_API_KEY`. manny never stores keys.

`manny sync` never overwrites a file it did not create, or one edited by hand since the last sync, unless you pass `--force`.

`manny sync` wires `manny hook` into all three agents: Claude Code `PreToolUse` in `.claude/settings.json`, Codex `PreToolUse` in `.codex/config.toml`, and Gemini CLI `BeforeTool` in `.gemini/settings.json`. Codex runs project hooks only after you trust the project and the hook (`/hooks`). The hook blocks edits to protected paths, changes to existing files in create-only paths, and blocked commands. It cannot see a file changed through a shell command (for example `sed -i`); `manny verify` catches those from `git status`, and `manny watch` reports them while they happen (it checks every 2 seconds; a change is reported once, then again only after it was committed or reverted). Events go to `~/.manny/events.jsonl` (set `MANNY_HOME` to move it).

---

## 1. The Problem

Working with multiple AI coding agents across multiple repositories creates four recurring failures:

1. **Weak Project Foundations:** AI-generated codebases often drift in the first 30 minutes because system architecture, database paradigms, and security boundaries are left implicit—so agents fill in the gaps with inconsistent guesses.
2. **Silent Config Drift:** Each agent resolves instruction files differently (`CLAUDE.md` shadowing `AGENTS.md`, Codex truncating at `project_doc_max_bytes`, Gemini CLI ignoring `AGENTS.md` without `.gemini/settings.json`). Projects silently diverge.
3. **Advisory Rules Aren't Enforced:** Rules written in `AGENTS.md` (e.g., *"Never edit generated files"*, *"Always run tests"*) are only suggestions. Under long sessions or compaction, models violate them.
4. **Stale Best Practices:** Anthropic, OpenAI, and Google regularly update their prompting and context-engineering guidelines. Manually auditing and refactoring every repo to keep up is tedious and rarely happens.

---

## 2. Core Philosophy

manny follows a strict split between **deterministic local code** and **Bring-Your-Own-LLM (BYO-LLM)**:

* **100% Deterministic Engine (Zero Tokens):** Scanning repos, resolving agent precedence, hashing lockfiles, verifying setup readiness, blocking forbidden edits/commands, and running post-turn verification are handled purely in Rust.
* **BYO-LLM for Semantics Only:** Architecture brainstorming, deep healthchecks, contradiction detection, and plain-English explanations use the user's own LLM—either by invoking their existing local CLI (`claude`, `codex`, `gemini`) or calling an OpenAI-compatible / Ollama HTTP endpoint. No vendor lock-in, no managed API keys.
* **Native Desktop UI:** Instead of a heavy Electron app, `manny-app` is a lightweight cross-platform Tauri v2 app (system web view, React + TypeScript UI) with a system tray status badge. `manny ui` launches it.

---

## 3. Key Features

### A. Spec-Driven Project Brainstorming (`brainstorm`)
A structured, BYO-LLM interview for new projects that compiles architectural decisions directly into `ARCHITECTURE.md` and deterministic rules in `manny.toml`:
* **System Architecture:** Walks through concrete trade-offs (monolith vs. modular monolith vs. microservices; sync REST/RPC vs. event-driven; state boundaries; explicit non-goals) and generates module-boundary rules.
* **Database Architecture:** Compares paradigms against actual access patterns (relational/normalized, document, event-sourced, local-first; multi-tenancy and migration strategies) and locks in schema guardrails (e.g., create-only `migrations/` rules, blocking destructive resets).
* **Two-Layer Security & Threat Modeling:**
  * *Application Security:* Auth/session model, secret management, input validation boundaries, and least-privilege DB roles.
  * *Agent & Supply-Chain Security:* Protects `manny.toml` and agent rule files from agent self-modification, enforces least-privilege tool/MCP configs, hardens dependencies (e.g., cooldown/pinning checks), and prevents agents from deleting or weakening security tests.
* **Deterministic Setup Readiness Gate (`manny check --setup`):** Verifies in pure Rust that `.env` is gitignored and blocked, rule files are locked, runnable test/lint commands exist for `manny verify`, and all agent configs are compiled and hashed in `manny.lock` before coding begins.

### B. Single Source of Truth & Alignment (`sync` / `check`)
* Define project rules, protected paths, and verification commands once in `manny.toml`.
* Compile aligned outputs for all three agents: `AGENTS.md`, `CLAUDE.md` (with `@AGENTS.md`), `.claude/settings.json`, `.codex/config.toml`, and `.gemini/settings.json`.
* Track generated files in `manny.lock` to detect manual drift immediately.
* Simulate each agent's exact file-resolution rules to catch shadowing, byte-limit truncation, and missing mappings.

### C. Deterministic Policy Engine (`hook` / `verify` / `watch`)
* **Pre-Action Hooks (`manny hook`):** Wired into agent hooks (e.g., Claude Code `PreToolUse`). Evaluates target file globs, create-only rules, and blocked shell commands in milliseconds, exiting with a blocking code when violated.
* **Post-Turn Verification (`manny verify`):** Deterministic "done" gate that inspects `git diff` against protected paths, scans for secrets, and runs required build/lint/test commands.
* **Violation Telemetry:** Logs every allow/warn/block event as a JSON line to `~/.manny/events.jsonl` for live inspection in the dashboard.

### D. Updatable Provider & Security Healthcheck (`health` / `update`)
* **Versioned Rule Packs:** Provider and security guidelines (`anthropic.toml`, `codex.toml`, `gemini.toml`, `security.toml`) are stored as lightweight, updatable TOML packs fetched via `manny update`.
* **Tier 1 (Deterministic, Instant):** Checks context bloat, missing verification commands, advisory-only `"NEVER/MUST"` rules lacking hooks, deprecated prompt boilerplate, security hygiene, and config parity.
* **Tier 2 (Semantic, Optional `--deep`):** Sends `AGENTS.md` + current rule pack excerpts to the user's LLM with a strict JSON schema to flag contradictions, vague/over-brittle rules ("right altitude"), and missing concrete examples.

### Architecture model (`mcp` / `health`)
* **One model, in the repo:** `docs/architecture/model.json` lists the system's parts, the code paths that implement each, and how they connect. Brainstorm writes it (an applied proposal replaces it; an import starts it when there is none), and the dashboard's **Diagrams** tab edits it: add parts, connect them, group them, Save. Where you put the parts on the canvas is kept next to it in `docs/architecture/layout.json`, which agents never touch. `docs/diagrams/system.excalidraw` is an export redrawn from the model on every change, for excalidraw.com; hand edits to that file are replaced.
* **Agents work on the same model:** `manny mcp` is a small MCP server (stdio) with three tools: `architecture_get`, `architecture_update` (add, change or remove parts and connections; nothing is written unless the result is valid) and `architecture_check`. `manny sync` adds it to `.mcp.json`, `.codex/config.toml` and `.gemini/settings.json` as the server `manny` (define `[mcp.manny]` in `manny.toml` to replace it), and `AGENTS.md` tells agents to keep the model current.
* **Drift check:** `manny health`, the dashboard's Diagrams tab and `architecture_check` list where model and code part ways: code paths that don't exist, folders under `crates/`, `apps/`, `packages/`, `services/` or `src/` that no part claims, and connections to unknown parts. It compares paths only; it does not read the code.

### E. Project Templating (`init`)
* Define reusable stack templates (e.g., `rust-cli`, `nextjs-pnpm`, `python-api`) containing canonical `manny.toml` rules, `AGENTS.md` sections, and shared Agent Skills.
* Scaffold a fully aligned, hook-wired repo in one command.
* **Library** (dashboard sidebar): built-in templates plus your own in `~/.manny/templates/<name>.toml`, edited with forms (duplicate a built-in to change it). **+ New project** creates a folder (with `git init`) or sets up an existing one from a template, syncs every agent and opens it. `manny init --template <name>` uses the same library.
* **Global rules** in `~/.manny/global.toml` (Library → Global) are merged into every project on each `manny sync`: advisory rules, protected paths, blocked and verify commands, MCP servers and plugins. Editing it marks projects out of sync until they are synced. Because it lives on your machine, teammates without the same file get only the project's own `manny.toml`.
* **MCP servers and plugins** in `manny.toml` (or `global.toml`):

  ```toml
  [mcp.github]                 # a local command
  command = "npx"
  args = ["-y", "@modelcontextprotocol/server-github"]
  env = ["GITHUB_TOKEN"]       # names only; agents read the values at run time

  [mcp.docs]                   # a remote server (streamable HTTP)
  url = "https://docs.example.com/mcp"
  bearer_token_env = "DOCS_TOKEN"

  [plugins]
  claude = ["code-review@team"]                  # enabled in .claude/settings.json
  gemini = ["https://github.com/org/extension"]  # Gemini installs per user; manny prints the command
  [plugins.marketplaces]
  team = "acme/claude-plugins"                   # GitHub owner/repo or a git URL
  ```

  `manny sync` writes them to `.mcp.json` (Claude Code), `[mcp_servers]` in `.codex/config.toml` and `mcpServers` in `.gemini/settings.json`. Secret values are never stored: only environment variable names, expanded by each agent as `${NAME}`. Claude Code and Codex only load project MCP servers and plugins after you trust the folder.

### F. Desktop Dashboard (`manny ui`)
* **Tray Status Badge:** Live green/amber/red status in the system tray.
* **Rules:** Visual graph showing which files each agent loads, where shadowing/truncation occurs, and which rules are *Advisory* (amber) vs. *Enforced* (green).
* **Checks:** Per-provider scores (Claude / Codex / Gemini) and setup readiness checks with source links, dates, and one-click patches.
* **Activity:** Live feed of blocked or missed rules with a button to promote advisory rules into blocking hooks.

---

## 4. Architecture & Tech Stack

Single cross-platform Rust workspace compiling to one static binary (macOS, Linux, Windows):

```text
manny/
├── Cargo.toml
├── assets/                # Mascot icon (chef manatee) & branding assets
├── packs/                 # Default provider & security best-practice TOML packs
├── templates/             # Built-in starter project templates
└── crates/
    ├── manny-core/        # Config parser, agent resolvers, policy engine, lockfile, healthcheck, brainstorm compiler, BYO-LLM trait
    ├── manny-cli/         # `manny` binary (CLI commands, hook runner, file watcher)
    └── manny-app/         # Tauri v2 desktop dashboard with system tray (React + TS in ui/)
```

### Core Crates

* **CLI & Config:** `clap` (derive), `serde`, `serde_json`, `toml`
* **Filesystem & Matching:** `ignore`, `globset`, `notify`, `sha2`
* **Templating:** `minijinja`
* **Desktop UI:** `tauri` v2 with a system tray icon; React + TypeScript frontend built with Vite
* **HTTP:** `ureq` for OpenAI-compatible/Ollama endpoints and rule-pack updates

---

## 5. CLI Surface

| Command | Description |
| --- | --- |
| `manny brainstorm` | Interactive BYO-LLM architecture, DB, and security interview that compiles into `ARCHITECTURE.md` and `manny.toml`. |
| `manny init [--template <name>]` | Scaffold a new project with aligned agent configs and hooks. |
| `manny sync` | Compile `manny.toml` into agent-specific files and update `manny.lock`. |
| `manny check [path] [--setup]` | Fast, zero-token check for config drift, shadowing, lockfile mismatches, and setup readiness. |
| `manny health [--deep]` | Run provider & security healthcheck (Tier 1 deterministic + optional Tier 2 BYO-LLM). |
| `manny hook --agent <name>` | Deterministic hook evaluator reading tool payloads from `stdin`. |
| `manny verify` | Run post-turn deterministic verification (git diff boundaries, secrets, tests). |
| `manny watch` | Watch active repositories for protected-path changes and log violations. |
| `manny mcp` | MCP server on stdio: agents read, change and check the architecture model. `manny sync` registers it with every agent. |
| `manny ui` | Launch the `manny-app` desktop dashboard. |
| `manny update` | Fetch the latest provider and security rule packs. |

---

## 6. Roadmap

* **Phase 1 — Core & Alignment:** Cargo workspace, `manny.toml` + `manny.lock` schema, Claude/Codex/Gemini resolution simulator, `manny init`, `manny sync`, and `manny check [--setup]`.
* **Phase 2 — Deterministic Enforcement:** Policy engine (`globset` + command rules), `manny hook`, `manny verify`, and JSONL event logging.
* **Phase 3 — BYO-LLM, Brainstorm & Healthcheck:** `LlmProvider` trait (local CLI passthrough + HTTP), provider & security TOML rule packs, `manny health [--deep]`, and `manny brainstorm` (system, DB, and security compiler).
* **Phase 4 — Visual Desktop Dashboard (Tauri v2):** Cross-platform Tauri v2 desktop app with a React + TypeScript UI featuring the chef-manatee mascot, a live system tray status badge (green/amber/red), interactive Rule & Config Map, per-provider Health & Setup Readiness scorecard, and a live violation timeline with one-click hook promotion. `manny ui` launches `manny-app`; `manny ui --export <file.html>` writes a static report.

---

## License

[MIT](LICENSE)

The desktop app bundles these, unmodified, from npm: [React Flow](https://reactflow.dev)
(`@xyflow/react`, MIT) for the Diagrams canvas, [elkjs](https://github.com/kieler/elkjs)
(EPL-2.0) for its Smart Layout, and [Mermaid](https://mermaid.js.org) (MIT) for data models.
elkjs's source is at the link above.

### Project setup

Creating a project (one click from the app, or `manny init`) adds what manny needs and never
changes your existing files:

- `docs/PROJECT.md`: the project brief. AGENTS.md tells every agent to read it first
  (`[project] brief` in manny.toml). Edit or import it from the app's **Brief** tab.
- `.gitignore` lines that keep `.env` files out of git, and a README when the folder was empty.

Pick which global settings a project takes in the New project form. The pick is saved in
manny.toml and stays live:

```toml
[global]
rules = true
paths = true
commands = false
mcp = ["docs"]               # "*" = all global MCP servers
plugins = ["review@team"]    # Claude plugins and Gemini extensions
```

With no `[global]` table a project takes everything from global.toml.

### Brainstorm and diagrams

The app's **Brainstorm** tab is a chat with your own LLM (claude, codex, gemini or an HTTP
endpoint, as in Settings), seeded with docs/PROJECT.md. CLIs run in an empty folder: the LLM
sees only the brief and the chat, and changes nothing. **Propose architecture** drafts:

- ARCHITECTURE.md and rules, paths and commands for manny.toml;
- a system map: the architecture model, `docs/architecture/model.json`;
- a database diagram: Mermaid in `docs/diagrams/database.mmd`.

You edit or untick anything, then Apply. manny writes only what you kept: the LLM describes the
parts and their connections, and manny lays them out left to right. Importing an existing
project's code writes the current system to `docs/architecture/current.json` and
`current-database.mmd` instead, so a proposal never overwrites it.

The **Diagrams** tab shows both. The planned system opens in an editor: pick a kind of part on
the left (person, app, service, database, queue, storage, external system) or drag it onto the
canvas, drag from one part's handle to another to connect them, and select a part or connection
to edit it on the right (label, technology, group, boundary, description, code paths). **Smart
Layout** arranges everything left to right, **Focus** dims what the selection isn't connected to,
and Delete removes the selection. **Save** checks the model and writes it with your layout;
nothing is written if the model is invalid. The current system is shown read-only. It works
offline. Each save also redraws `docs/diagrams/system.excalidraw`, which opens at
[excalidraw.com](https://excalidraw.com) and in its VS Code extension.

## Monitoring and Ask manny

While the desktop app runs (in the tray when its window is closed), it checks every project in the explorer every 30 seconds:

- It runs the same check as `manny watch`, logging changes to protected paths as violations.
- It sends a system notification when an agent is blocked or breaks a rule.
- The tray dot shows the worst status across projects, and its tooltip names the projects that need attention.

The **Ask manny** tab is a chat with your LLM (picked like in Brainstorm). manny gives it the project's manny.toml, failed setup and health checks, and the latest agent activity, so you can ask what agents have been doing or why something was blocked.

**Suggest rule fixes** asks the LLM for changes to manny.toml: rules to add, reword or drop, paths to protect, commands to block or verify. Each one is shown as a `+` or `−` line you can untick. Nothing changes until you press Apply. manny then edits only those list entries, keeping your comments, and syncs every agent's files. If the result doesn't load, manny.toml is left as it was. Rules that come from global.toml can't be removed from a project.

## Signing in to Claude and Gemini

manny's LLM features run the `claude` and `gemini` CLIs with your own subscription. **Settings → Accounts** shows whether each one is installed and signed in, and its button starts the CLI's own sign-in in a terminal:

- **Claude** runs `claude auth login`, which opens your browser. The status comes from `claude auth status`.
- **Gemini** starts `gemini`: choose "Sign in with Google", finish in the browser, then type `/quit`. manny only checks that the cached login file exists; it never reads it.

manny never sees or stores your credentials. The status refreshes when you come back to the window.

## Existing projects and architecture options

In **Brainstorm**, a project that already has code first gets **Import current architecture**. manny collects the
file list and the files that describe the system (manifests, routes, schemas, CI, Docker and Terraform files; never
`.env` or key files, and lines that look like secrets are blanked) and your LLM describes the system as it is and
flags its issues. You review and save it as `docs/architecture/current.md`.

Then describe what you want to build and click **Propose 2 architectures**: two different options, built on the
knowledge base below, each with a diagram, pros, cons, effort and which imported issues it fixes. Choose one and it
is drafted in full (ARCHITECTURE.md, rules, diagrams) for you to review.

Every LLM picker takes an optional model (`opus`, `gemini-2.5-pro`, ...); on the CLI write it as `--llm claude:opus`.

## Architecture knowledge base

`manny kb update` (or **Architectures → Download** in the app) downloads openly licensed reference architectures and patterns into `~/.manny/kb`:

| Source | License |
|---|---|
| [The System Design Primer](https://github.com/donnemartin/system-design-primer) | CC BY 4.0 |
| [Cloud Design Patterns](https://github.com/mspnp/cloud-design-patterns) | MIT |
| [AWS Serverless Patterns](https://github.com/aws-samples/serverless-patterns) | MIT-0 |
| [Awesome Software Architecture](https://github.com/mehdihadeli/awesome-software-architecture) | CC0 |
| [Google Cloud Foundation Fabric, FAST stages](https://github.com/GoogleCloudPlatform/cloud-foundation-fabric) | Apache-2.0 |

Search runs on your machine (`manny kb search <words>`; no embeddings or external service). Brainstorm's **Propose architecture** adds the best matches to its prompt, and the LLM lists the ones it used under "References" in ARCHITECTURE.md. Add your own sources (a GitHub repo with globs, or any web page) in `~/.manny/kb-sources.toml`; see `assets/kb-sources.toml` for the format. Only licenses that allow reuse are accepted, since what the knowledge base returns ends up in your project's docs.
