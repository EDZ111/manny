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
export const addProject = () => invoke<string | null>("add_project");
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
