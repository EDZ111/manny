// Sample data for `npm run dev` in a plain browser (no Tauri). Only loaded in dev builds; see api.ts.
import type { Level, ProjectConfig, ProjectEntry, RuleSet, Settings, Snapshot } from "./api";

let mockCurrent = "";
let mockDb = "";
let mockCurrentDb = "";
// A two-part map in the shape manny writes, for the Diagrams tab.
const box = (id: string, x: number, label: string, fill: string) => [
  { type: "rectangle", id, x, y: 0, width: 180, height: 80, backgroundColor: fill, fillStyle: "solid", roundness: { type: 3 }, boundElements: [{ type: "text", id: `${id}t` }] },
  { type: "text", id: `${id}t`, x: x + 40, y: 28, width: 100, height: 24, text: label, originalText: label, fontSize: 16, fontFamily: 5, textAlign: "center", verticalAlign: "middle", containerId: id },
];
const mockSketch = {
  type: "excalidraw",
  version: 2,
  source: "manny",
  elements: [
    ...box("web", 0, "Shop\nReact", "#a5d8ff"),
    ...box("api", 300, "API\nNode", "#b2f2bb"),
    { type: "arrow", id: "e0", x: 180, y: 40, width: 120, height: 0, points: [[0, 0], [120, 0]], endArrowhead: "arrow", startBinding: { elementId: "web", focus: 0, gap: 4 }, endBinding: { elementId: "api", focus: 0, gap: 4 } },
  ],
  appState: { viewBackgroundColor: "#ffffff" },
  files: {},
};
let brief = "# Project brief\n\n## What are we building?\n\nAn online shop for a small bakery.\n\n## Who is it for?\n\n## Goals\n";

let globalRules: RuleSet = {
  rules: { advisory: ["Answer in English.", "Never commit secrets."] },
  paths: { protected: [".env", ".env.*"], create_only: [] },
  commands: { blocked: ["git push --force"], verify: [] },
  mcp: { docs: { url: "https://docs.example.com/mcp", bearer_token_env: "DOCS_TOKEN" } },
  plugins: { claude: ["code-review@anthropic"], marketplaces: { anthropic: "anthropics/claude-code-plugins" }, gemini: [] },
};

const tpl = (description: string, verify: string[]): ProjectConfig => ({
  project: { name: "", description },
  agents: { claude: true, codex: true, gemini: true },
  rules: { advisory: ["Keep changes small and focused on the task.", "Run the verify commands before saying you are done."] },
  paths: { protected: ["manny.toml", "manny.lock", "AGENTS.md", ".mcp.json", ".env"], create_only: [] },
  commands: { blocked: ["git push --force", "rm -rf /"], verify },
  plugins: { claude: [], gemini: [] },
});

let settings: Settings = { llm: "", llm_model: "", llm_url: "", packs_url: "" };

const now = () => Math.floor(Date.now() / 1000);

const projectList: { path: string; status: Level }[] = [
  { path: "/Users/dev/code/billing-api", status: "error" },
  { path: "/Users/dev/code/docs-site", status: "ok" },
  { path: "/Users/dev/code/mobile-app", status: "warn" },
];
let current = projectList[0].path;

const statusText: Record<Level, string> = { ok: "All clear", warn: "Needs attention", error: "Out of alignment" };

function snapshotFor(path: string): Snapshot {
  const status = projectList.find((p) => p.path === path)?.status ?? "ok";
  return {
    name: path.split("/").pop() ?? path,
    root: path,
    status,
    status_text: statusText[status],
    setup: [
      { level: "ok", message: ".claude/settings.json matches manny.lock" },
      { level: "ok", message: ".codex/config.toml matches manny.lock" },
      status === "error"
        ? { level: "error", message: "AGENTS.md was edited by hand (drift); move the change into manny.toml" }
        : { level: "ok", message: "AGENTS.md matches manny.lock" },
      { level: status === "ok" ? "ok" : "warn", message: ".env is not gitignored" },
    ],
    health: [
      {
        pack: "anthropic",
        version: "2026-12-20",
        score: 66,
        score_class: "warn",
        results: [
          {
            id: "anthropic.no-shouting",
            level: "error",
            message: "Shouted rules can cause overcorrection. State them plainly.",
            source: "https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices",
          },
          { id: "anthropic.concise-instructions", level: "ok", message: "AGENTS.md is short.", source: "" },
          { id: "anthropic.no-boilerplate", level: "ok", message: "No generic boilerplate.", source: "" },
        ],
      },
      {
        pack: "codex",
        version: "2026-12-20",
        score: 100,
        score_class: "ok",
        results: [{ id: "codex.doc-size", level: "ok", message: "AGENTS.md is under 32 KiB.", source: "" }],
      },
      {
        pack: "security",
        version: "2026-12-20",
        score: 80,
        score_class: "warn",
        results: [
          { id: "security.protect-governance", level: "ok", message: "Rules and hooks are protected.", source: "" },
          { id: "security.env-gitignored", level: "error", message: "Secret files must be gitignored.", source: "manny recommendation" },
        ],
      },
    ],
    agents: [
      { name: "Claude", enabled: true, files: [["CLAUDE.md", true], ["AGENTS.md", true], [".claude/settings.json", true]], issues: [] },
      { name: "Codex", enabled: true, files: [["AGENTS.md", true], [".codex/config.toml", true]], issues: [] },
      {
        name: "Gemini",
        enabled: false,
        files: [[".gemini/settings.json", false], ["AGENTS.md", true]],
        issues: [{ level: "warn", message: "Gemini is disabled in manny.toml" }],
      },
    ],
    advisory: ["Keep changes small and focused on the task.", "IMPORTANT: never touch the billing module."],
    enforced: [
      ["protected", "manny.toml"],
      ["protected", "AGENTS.md"],
      ["protected", ".env"],
      ["blocked", "git push --force"],
    ],
    events: [
      { ts: now() - 40, kind: "hook", agent: "claude", tool: "Bash", target: "git push -f origin main", decision: "block", blocked: true, shell: true },
      { ts: now() - 300, kind: "watch", tool: "watch", target: "AGENTS.md", decision: "violation", blocked: true, shell: false },
      { ts: now() - 900, kind: "hook", agent: "codex", tool: "shell", target: "terraform destroy", decision: "allow", blocked: false, shell: true },
      { ts: now() - 1800, kind: "hook", agent: "claude", tool: "Edit", target: "src/billing/rates.ts", decision: "allow", blocked: false, shell: false },
      { ts: now() - 3600, kind: "verify", decision: "allow", blocked: false, shell: false },
    ],
  };
}

// The LLM jobs take a moment here too, so the preview shows their progress notice.
const SLOW = new Set(["brainstorm_chat", "brainstorm_options", "brainstorm_propose", "brainstorm_apply", "review_architecture", "save_architecture_review"]);
export const mockInvoke = (cmd: string, args: Record<string, unknown> = {}): unknown =>
  SLOW.has(cmd) ? new Promise((done) => setTimeout(() => done(respond(cmd, args)), 2500)) : respond(cmd, args);

function respond(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "snapshot":
      return snapshotFor(current);
    case "projects":
      return projectList.map(
        (p): ProjectEntry => ({ path: p.path, name: p.path.split("/").pop() ?? p.path, status: p.status, current: p.path === current }),
      );
    case "select_project":
      current = String(args.path);
      return null;
    case "remove_project":
      projectList.splice(projectList.findIndex((p) => p.path === args.path), 1);
      return null;
    case "get_settings":
      return {
        settings,
        llms: ["claude", "codex", "gemini", "http"],
        default_llm_url: "http://localhost:11434/v1",
        default_packs_url: "https://raw.githubusercontent.com/EDZ111/manny/main/packs",
      };
    case "save_settings":
      settings = { ...(args.settings as Settings) };
      return settings;
    case "library":
      return {
        global_path: "/Users/dev/.manny/global.toml",
        global: globalRules,
        templates: [
          { name: "default", builtin: true, config: tpl("Default", []) },
          { name: "rust-cli", builtin: true, config: tpl("Rust CLI", ["cargo test", "cargo clippy -- -D warnings"]) },
          { name: "web-app", builtin: false, config: { ...tpl("Next.js app", ["npm test"]), mcp: { playwright: { command: "npx", args: ["-y", "@playwright/mcp"] } } } },
        ],
      };
    case "save_global":
      globalRules = args.global as RuleSet;
      return null;
    case "save_template":
    case "delete_template":
      return null;
    case "pick_folder":
      return "/Users/dev/code";
    case "create_project": {
      const path = args.name ? `${args.path}/${args.name}` : String(args.path);
      projectList.push({ path, status: "ok" });
      current = path;
      return { path, gemini_install: [] };
    }
    case "brainstorm_chat":
      return "Browser preview reply. In the desktop app your LLM answers here. Who signs in: only customers, or staff too?";
    case "brainstorm_propose":
      return {
        architecture_md: "# Bakery shop\n\n## Overview\n\nA React site and a Node API over Postgres.\n",
        advisory: ["All database access goes through api/src/db.ts.", "Prices are stored in cents."],
        protected: [".env"],
        create_only: ["api/migrations/**"],
        blocked: ["dropdb"],
        verify: ["npm test"],
system: {
          nodes: [
            { id: "customer", label: "Customer", kind: "user", tech: "" },
            { id: "web", label: "Shop", kind: "client", tech: "React" },
            { id: "api", label: "API", kind: "service", tech: "Node" },
            { id: "db", label: "Database", kind: "database", tech: "Postgres" },
          ],
          edges: [
            { from: "customer", to: "web", label: "browses" },
            { from: "web", to: "api", label: "REST/JSON" },
            { from: "api", to: "db", label: "SQL" },
          ],
        },
        database: "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER ||--|{ ORDER_LINE : contains\n  CAKE ||--o{ ORDER_LINE : \"sold in\"",
      };
    case "current_architecture":
      return { has_code: true, current: mockCurrent };
    case "review_architecture":
      return {
        summary: "## Overview\n\nA Laravel monolith with Blade views over MySQL.\n\n## Unknowns\n\nHow it is deployed.",
        issues: [
          { severity: "high", title: "No rate limit on login", detail: "routes/web.php exposes /login without throttling; add throttle middleware.", files: ["routes/web.php"] },
          { severity: "medium", title: "Queue runs on the sync driver", detail: "Mail is sent inside requests; use a database or Redis queue.", files: ["config/queue.php"] },
        ],
system: {
          nodes: [
            { id: "customer", label: "Customer", kind: "user", tech: "" },
            { id: "web", label: "Shop", kind: "client", tech: "React" },
            { id: "api", label: "API", kind: "service", tech: "Node" },
            { id: "db", label: "Database", kind: "database", tech: "Postgres" },
          ],
          edges: [
            { from: "customer", to: "web", label: "browses" },
            { from: "web", to: "api", label: "REST/JSON" },
            { from: "api", to: "db", label: "SQL" },
          ],
        },
        database: "erDiagram\n  USER ||--o{ ORDER : places",
      };
    case "save_architecture_review":
      mockCurrent = "# Current architecture\n\nA Laravel monolith.\n\n## Issues\n\n- **[high] No rate limit on login**";
      mockCurrentDb = (args.review as { database: string }).database;
      return ["docs/architecture/current.md", "docs/diagrams/current.excalidraw", "docs/diagrams/current-database.mmd"];
    case "brainstorm_options":
      return [
        {
          name: "Modular monolith",
          summary: "Keep Laravel, split the code into shop, orders and accounts modules, and move mail to a Redis queue.",
          components: ["Laravel 12 app", "MySQL", "Redis queue + Horizon"],
          pros: ["Small change from today", "One deploy"],
          cons: ["Scales as one unit"],
          effort: "small: mostly moving code",
          fixes: ["No rate limit on login", "Queue runs on the sync driver"],
          diagram: "flowchart LR\n  Browser --> App[Laravel app]\n  App --> DB[(MySQL)]\n  App --> Q[Redis queue]",
          references: ["https://github.com/donnemartin/system-design-primer"],
        },
        {
          name: "API + SPA",
          summary: "Laravel becomes a JSON API behind a React front end, with jobs on SQS.",
          components: ["React SPA", "Laravel API", "MySQL", "SQS workers"],
          pros: ["Front end and API scale apart"],
          cons: ["Two deploys", "Rewrite of the views"],
          effort: "large: the views are rewritten",
          fixes: ["Queue runs on the sync driver"],
          diagram: "flowchart LR\n  SPA --> API[Laravel API]\n  API --> DB[(MySQL)]\n  API --> SQS --> W[Workers]",
          references: [],
        },
      ];
    case "brainstorm_apply":
      if ((args.plan as { database: string }).database) mockDb = (args.plan as { database: string }).database;
      return ["manny.toml", "ARCHITECTURE.md", "docs/diagrams/system.excalidraw", "docs/diagrams/database.mmd"];
    case "diagrams":
      return { system: mockDb ? 1 : null, current: mockCurrentDb ? 1 : null, database: mockDb, current_database: mockCurrentDb };
    case "architecture_drift":
      return mockDb ? ["part `api`: code path `apps/api` does not exist", "`apps/worker` is claimed by no part; add it to a part's code paths, or add a part for it"] : [];
    case "read_diagram":
      return JSON.stringify(mockSketch);
    case "save_diagram":
      return null;
    case "kb_info":
    case "kb_update":
      return {
        updated: now(),
        chunks: 2447,
        sources: [
          { id: "system-design-primer", title: "The System Design Primer", license: "CC-BY-4.0", home: "https://github.com/donnemartin/system-design-primer", chunks: 268, error: "" },
          { id: "serverless-patterns", title: "AWS Serverless Patterns", license: "MIT-0", home: "https://github.com/aws-samples/serverless-patterns", chunks: 1108, error: "" },
        ],
      };
    case "kb_search":
      return [
        { source: "serverless-patterns", source_title: "AWS Serverless Patterns", license: "MIT-0", title: "Amazon API Gateway to Amazon SQS FIFO Queue to AWS Lambda to Amazon SNS", url: "https://github.com/aws-samples/serverless-patterns", text: "Creates an HTTP API that sends orders to an SQS FIFO queue; a Lambda function processes them in order and publishes results to SNS.", score: 9.1 },
        { source: "system-design-primer", source_title: "The System Design Primer", license: "CC-BY-4.0", title: "pastebin › Use case: User enters a block of text and gets a randomly generated link", url: "https://github.com/donnemartin/system-design-primer", text: "We could use a relational database as a large hash table, mapping the generated url to a file server and path containing the paste file.", score: 7.4 },
      ];
    case "open_link":
      return null;
    case "accounts":
      return [
        { name: "claude", installed: true, signed_in: true, detail: "Signed in as you@example.com (max plan)." },
        { name: "gemini", installed: true, signed_in: false, detail: "Not signed in." },
      ];
    case "login":
      return null;
    case "ask_manny":
      return "Browser preview reply. In the desktop app your LLM answers from this project's rules and events. Claude was blocked twice editing .env today.";
    case "suggest_fixes":
      return {
        summary: "Claude keeps trying to edit .env files; protect them all and say where secrets go.",
        add: { ...{ advisory: [], protected: [], create_only: [], blocked: [], verify: [] }, advisory: ["Read secrets from environment variables, never from .env files."], protected: [".env.*"] },
        remove: { ...{ advisory: [], protected: [], create_only: [], blocked: [], verify: [] }, advisory: ["Be careful with secrets."] },
      };
    case "apply_fixes":
      return null;
    case "read_brief":
      return { path: "docs/PROJECT.md", text: brief };
    case "save_brief":
      brief = String(args.text);
      return "docs/PROJECT.md";
    case "import_brief":
      return "# Imported brief\n\n(Browser preview: the desktop app opens a file picker here.)\n";
    case "promote":
      return `${String(args.value)} would be enforced (browser preview: nothing was changed)`;
    default:
      throw `unknown command ${cmd}`;
  }
}
