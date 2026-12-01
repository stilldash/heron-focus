import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Mode = { kind: "stopwatch" } | { kind: "countdown"; minutes: number };

export type Status =
  | { state: "idle" }
  | {
      state: "running";
      mode: Mode;
      startedAt: string;
      elapsedSecs: number;
      remainingSecs: number | null;
    };

export interface StatusPayload {
  status: Status;
  today: string;
}

export const getStatus = () => invoke<StatusPayload>("get_status");
export const startSession = (mode: Mode) => invoke<void>("start_session", { mode });
export const stopSession = () => invoke<void>("stop_session");
export const openSettings = () => invoke<void>("open_settings");

export interface BlockedApp {
  id: string;
  name: string;
}
export interface Settings {
  blocked: BlockedApp[];
  launchAtLogin: boolean;
  onboardingDone: boolean;
}
export interface CandidateApp {
  id: string;
  name: string;
  path: string | null;
  running: boolean;
}

export const getSettings = () => invoke<Settings>("get_settings");
export const setBlocked = (apps: BlockedApp[]) => invoke<void>("set_blocked", { apps });
export const listCandidateApps = () => invoke<CandidateApp[]>("list_candidate_apps");
export const appFromPath = (path: string) =>
  invoke<CandidateApp | null>("app_from_path", { path });
export const setLaunchAtLogin = (enabled: boolean) =>
  invoke<void>("set_launch_at_login", { enabled });

export const onStatus = (cb: (p: StatusPayload) => void): Promise<UnlistenFn> =>
  listen<StatusPayload>("status", (e) => cb(e.payload));

/** Mirrors `format::clock` in Rust: "M:SS" or "H:MM:SS". */
export function clock(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(sec)}` : `${m}:${pad(sec)}`;
}
