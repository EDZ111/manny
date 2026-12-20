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
export type PromoteKind = "protect" | "block";

export const snapshot = () => invoke<Snapshot>("snapshot");
export const promote = (kind: PromoteKind, value: string) => invoke<string>("promote", { kind, value });
export const projects = () => invoke<ProjectEntry[]>("projects");
export const selectProject = (path: string) => invoke<void>("select_project", { path });
/** Opens a folder picker; resolves to the added project's path, or null if cancelled. */
export const addProject = () => invoke<string | null>("add_project");
