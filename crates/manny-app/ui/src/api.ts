// Shapes returned by the Rust commands in src/main.rs (serialized from manny_core::dashboard).
import { invoke } from "@tauri-apps/api/core";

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
export type PromoteKind = "protect" | "block";

export const snapshot = () => invoke<Snapshot>("snapshot");
export const promote = (kind: PromoteKind, value: string) => invoke<string>("promote", { kind, value });
