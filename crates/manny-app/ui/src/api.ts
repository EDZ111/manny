// Shapes returned by the Rust commands in src/main.rs (serialized from manny_core::dashboard).
import { invoke as tauriInvoke, isTauri } from "@tauri-apps/api/core";

// In a plain browser (`npm run dev`, no Tauri) there is no Rust backend, so dev builds answer
// from sample data instead. Production builds always use Tauri; the mock is not bundled.
const invoke = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> =>
  import.meta.env.DEV && !isTauri()
    ? ((await import("./mock")).mockInvoke(cmd, args) as T)
    : tauriInvoke<T>(cmd, args);

export type Level = "ok" | "warn" | "error";
export interface Finding { level: Level; message: string }
export interface CheckResult { id: string; level: Level; message: string; source: string }
export interface Pack { pack: string; version: string; results: CheckResult[]; score: number; score_class: Level }
export interface Agent { name: string; enabled: boolean; files: [string, boolean][]; issues: Finding[] }
export interface ManEvent {
  ts?: number;
  kind?: string;
  agent?: string;
  tool?: string;
  target?: string;
  decision?: string;
  blocked: boolean;
  shell: boolean;
}
export interface Snapshot {
  name: string;
  root: string;
  status: Level;
  status_text: string;
  setup: Finding[];
  health: Pack[];
  agents: Agent[];
  advisory: string[];
  enforced: [string, string][];
  events: ManEvent[];
}
export interface ProjectEntry { path: string; name: string; status: Level; current: boolean }
/** Global defaults in ~/.manny/config.toml; empty means not set. */
export interface Settings { llm: string; llm_model: string; llm_url: string; packs_url: string }
export interface SettingsInfo { settings: Settings; llms: string[]; default_llm_url: string; default_packs_url: string }
export type PromoteKind = "protect" | "block";

export const snapshot = () => invoke<Snapshot>("snapshot");
export const promote = (kind: PromoteKind, value: string) => invoke<string>("promote", { kind, value });
export const projects = () => invoke<ProjectEntry[]>("projects");
export const selectProject = (path: string) => invoke<void>("select_project", { path });
/** Opens a folder picker; resolves to the added project's path, or null if cancelled. */
export const removeProject = (path: string) => invoke<void>("remove_project", { path });
export const getSettings = () => invoke<SettingsInfo>("get_settings");
/** Resolves to the settings as saved (trimmed); rejects with a validation message. */
export const saveSettings = (settings: Settings) => invoke<Settings>("save_settings", { settings });

// Template library and one-click projects.
export interface McpServer { command?: string; args?: string[]; env?: string[]; url?: string; bearer_token_env?: string }
export interface Plugins { claude: string[]; marketplaces?: Record<string, string>; gemini: string[] }
/** The shared, project-independent part of manny.toml (also the shape of ~/.manny/global.toml). */
export interface RuleSet {
  rules: { advisory: string[] };
  paths: { protected: string[]; create_only: string[] };
  commands: { blocked: string[]; verify: string[] };
  mcp?: Record<string, McpServer>;
  plugins: Plugins;
}
export interface ProjectConfig extends RuleSet {
  project: { name: string; description: string };
  agents: { claude: boolean; codex: boolean; gemini: boolean };
}
export interface Template { name: string; builtin: boolean; config: ProjectConfig }
export interface Library { templates: Template[]; global: RuleSet; global_path: string | null }
export interface Created { path: string; gemini_install: string[] }

export const library = () => invoke<Library>("library");
export const saveTemplate = (name: string, config: ProjectConfig) => invoke<void>("save_template", { name, config });
export const deleteTemplate = (name: string) => invoke<void>("delete_template", { name });
export const saveGlobal = (global: RuleSet) => invoke<void>("save_global", { global });
export const pickFolder = (title: string) => invoke<string | null>("pick_folder", { title });
/** `name` set: create `path/name` (with git init). Unset: set up the existing folder `path`. */
/** Which parts of the global config a project takes; "*" in a list means all. */
export interface GlobalImport { rules: boolean; paths: boolean; commands: boolean; mcp: string[]; plugins: string[] }
export const createProject = (template: string, path: string, name: string | undefined, imports: GlobalImport) =>
  invoke<Created>("create_project", { template, path, name: name ?? null, import: imports });

export interface Brief { path: string; text: string }
export const readBrief = () => invoke<Brief>("read_brief");
/** Resolves to the brief's path in the project. */
export const saveBrief = (text: string) => invoke<string>("save_brief", { text });
/** Opens a file picker; resolves to the file's text (not saved yet), or null if cancelled. */
export const importBrief = () => invoke<string | null>("import_brief");

// Brainstorm and diagrams.
export interface Msg { role: "user" | "assistant"; text: string }
/** The LLM's proposal; send back only what the user accepted. */
export interface Proposal {
  architecture_md: string;
  advisory: string[];
  protected: string[];
  create_only: string[];
  blocked: string[];
  verify: string[];
  system: SystemGraph;
  database: string;
}
/** The system as the LLM describes it; it becomes the architecture model. */
export interface SystemGraph {
  nodes: { id: string; label: string; kind: string; tech: string; description?: string; code?: string[] }[];
  edges: { from: string; to: string; label: string }[];
}
/** The data models, as Mermaid text; empty if missing. */
export interface Diagrams { database: string; current_database: string }
export const brainstormChat = (llmName: string, history: Msg[]) => invoke<string>("brainstorm_chat", { llmName, history });
export const brainstormPropose = (llmName: string, history: Msg[], choice: Choice | null) =>
  invoke<Proposal>("brainstorm_propose", { llmName, history, choice });
export interface Choice {
  name: string;
  summary: string;
  components: string[];
  pros: string[];
  cons: string[];
  effort: string;
  fixes: string[];
  diagram: string;
  references: string[];
}
export const brainstormOptions = (llmName: string, history: Msg[]) => invoke<Choice[]>("brainstorm_options", { llmName, history });
export interface Issue { severity: string; title: string; detail: string; files: string[] }
export interface Review { summary: string; issues: Issue[]; system: SystemGraph; database: string }
export const currentArchitecture = () => invoke<{ has_code: boolean; current: string }>("current_architecture");
export const reviewArchitecture = (llmName: string) => invoke<Review>("review_architecture", { llmName });
/** Both resolve to the files written. */
export const saveArchitectureReview = (review: Review) => invoke<string[]>("save_architecture_review", { review });
export const brainstormApply = (plan: Proposal) => invoke<string[]>("brainstorm_apply", { plan });
export const diagrams = () => invoke<Diagrams>("diagrams");
/** The architecture model: docs/architecture/model.json, or the imported current system. */
export interface ModelNode { id: string; label: string; kind: string; tech: string; group: string; boundary: string; description: string; code: string[] }
export interface ModelEdge { from: string; to: string; label: string }
export interface Model { nodes: ModelNode[]; edges: ModelEdge[] }
/** Canvas positions by part id (docs/architecture/layout.json). */
export type Layout = Record<string, { x: number; y: number }>;
/** `model` is null when there is none. The current system has no saved layout and no drift. */
export interface ArchitectureView { model: Model | null; layout: Layout; drift: string[] }
export const architectureModel = (which: "system" | "current") => invoke<ArchitectureView>("architecture_model", { which });
/** Resolves to the drift of the saved model; rejects with what makes the model invalid, and then nothing was saved. */
export const saveArchitecture = (model: Model, layout: Layout) => invoke<string[]>("save_architecture", { model, layout });

// Ask manny.
export interface RuleLists { advisory: string[]; protected: string[]; create_only: string[]; blocked: string[]; verify: string[] }
/** A suggested manny.toml change; send back only what the user approved. */
export interface Changes { summary: string; add: RuleLists; remove: RuleLists }
export const askManny = (llmName: string, history: Msg[]) => invoke<string>("ask_manny", { llmName, history });
export const suggestFixes = (llmName: string, history: Msg[]) => invoke<Changes>("suggest_fixes", { llmName, history });
export const applyFixes = (changes: Changes) => invoke<void>("apply_fixes", { changes });

// Sign-in state of the LLM CLIs; signing in runs the CLI's own flow in a terminal.
export interface Account { name: string; installed: boolean; signed_in: boolean; detail: string }
export const accounts = () => invoke<Account[]>("accounts");
export const login = (name: string) => invoke<void>("login", { name });

// Architecture knowledge base (openly licensed sources, searched locally).
export interface KbSource { id: string; title: string; license: string; home: string; chunks: number; error: string }
export interface KbInfo { updated: number; chunks: number; sources: KbSource[] }
export interface KbHit { source: string; source_title: string; license: string; title: string; url: string; text: string; score: number }
export const kbInfo = () => invoke<KbInfo>("kb_info");
export const kbUpdate = () => invoke<KbInfo>("kb_update");
export const kbSearch = (query: string) => invoke<KbHit[]>("kb_search", { query });
export const openLink = (url: string) => invoke<void>("open_link", { url });
