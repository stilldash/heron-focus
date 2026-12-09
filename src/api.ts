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

export interface DayTotal {
  /** Local calendar day, "YYYY-MM-DD". */
  date: string;
  /** One-letter weekday, e.g. "M". */
  initial: string;
  /** Accessible label (aria-label), e.g. "Mon 30 Nov · 1 h 20 min". */
  label: string;
  secs: number;
}

export interface StatusPayload {
  status: Status;
  today: string;
  todaySecs: number;
  /** 0 = no goal. */
  goalMinutes: number;
  presets: [number, number];
  /** Last 7 local days, oldest first, today last. */
  week: DayTotal[];
}

export const getStatus = () => invoke<StatusPayload>("get_status");
export const startSession = (mode: Mode) => invoke<void>("start_session", { mode });
export const stopSession = () => invoke<void>("stop_session");
export const openSettings = () => invoke<void>("open_settings");

/* ---------- Statistics window (mirrors `stats::StatsView` in Rust) ---------- */

export type Span = "day" | "week";

export interface DayStat {
  /** "YYYY-MM-DD". */
  date: string;
  secs: number;
}

/** Focus interval as offsets from that day's local midnight, clipped to the day. */
export interface Interval {
  fromSecs: number;
  toSecs: number;
}

/** Last 28 days. Index 0 is Monday. */
export interface Patterns {
  weekdayAvgSecs: number[];
  /** [weekday][hour] */
  hourSecs: number[][];
  /** Start of the best 2-hour window; null when there is no focus at all. */
  bestStartHour: number | null;
}

export interface StatsView {
  today: string;
  span: Span;
  /** The day itself, or the Monday of the week. */
  start: string;
  days: DayStat[];
  totalSecs: number;
  /** Week only; for the current week, cut at the same weekday and time. */
  prevTotalSecs: number | null;
  /** Week only. */
  averageSecs: number | null;
  goalMinutes: number;
  goalMetDays: number;
  /** Day only. */
  sessions: Interval[];
  /** null until the first session is a week old. */
  patterns: Patterns | null;
}

export const getStats = (anchor: string, span: Span) =>
  invoke<StatsView>("get_stats", { anchor, span });
export const openStats = (date?: string) => invoke<void>("open_stats", { date: date ?? null });
export const closeStats = () => invoke<void>("close_stats");

export interface BlockedApp {
  id: string;
  name: string;
  /** Where the app lives, for its icon; missing in older settings. */
  path?: string | null;
}
export interface Settings {
  blocked: BlockedApp[];
  /** Host names blocked in the hosts file during focus. */
  blockedSites: string[];
  launchAtLogin: boolean;
  onboardingDone: boolean;
  presets: [number, number];
  /** e.g. "CommandOrControl+Alt+F"; null = off. */
  shortcut: string | null;
  dailyGoalMinutes: number;
  /** macOS: Do Not Disturb on while a session runs. */
  dndDuringFocus: boolean;
}
export interface CandidateApp {
  id: string;
  name: string;
  path: string | null;
  running: boolean;
}

export const getSettings = () => invoke<Settings>("get_settings");
export const setBlocked = (apps: BlockedApp[]) => invoke<void>("set_blocked", { apps });
/** Normalized and saved in Rust; resolves to the stored list. */
export const setBlockedSites = (sites: string[]) =>
  invoke<string[]>("set_blocked_sites", { sites });
/** Offer "Allow…": the site helper can run here but isn't installed (or is
 *  older than this build's). */
export const siteHelperOffer = () => invoke<boolean>("site_helper_offer");
/** One system dialog; false when the user declines. */
export const installSiteHelper = () => invoke<boolean>("install_site_helper");
/** "needsShortcut": the Heron Focus shortcut isn't added yet; with `offer`,
 *  the system's Add Shortcut sheet was opened and the setting stays off. */
export const setDndDuringFocus = (enabled: boolean, offer: boolean) =>
  invoke<"on" | "off" | "needsShortcut">("set_dnd_during_focus", { enabled, offer });
export const listCandidateApps = () => invoke<CandidateApp[]>("list_candidate_apps");
export const appFromPath = (path: string) =>
  invoke<CandidateApp | null>("app_from_path", { path });
/** The app's icon as a `data:` URL, or null when there is none. */
export const appIcon = (path: string) => invoke<string | null>("app_icon", { path });
export const setLaunchAtLogin = (enabled: boolean) =>
  invoke<void>("set_launch_at_login", { enabled });

export const setPresets = (presets: [number, number]) =>
  invoke<void>("set_presets", { presets });
export const setDailyGoal = (minutes: number) => invoke<void>("set_daily_goal", { minutes });
export const setShortcut = (shortcut: string | null) =>
  invoke<void>("set_shortcut", { shortcut });
export const pauseShortcut = (paused: boolean) => invoke<void>("pause_shortcut", { paused });
export const shortcutError = () => invoke<string | null>("shortcut_error");

export const PRESET_MIN = 1;
export const PRESET_MAX = 180;
export const GOAL_MAX = 960;
export const DEFAULT_SHORTCUT = "CommandOrControl+Alt+F";
export const DEFAULT_GOAL = 180;

export interface UpdateInfo {
  version: string;
  updating: boolean;
}

/** The newer version on offer, if any. Nothing downloads until installUpdate. */
export const getUpdate = () => invoke<UpdateInfo | null>("get_update");
export const installUpdate = () => invoke<void>("install_update");
export const onUpdate = (cb: (u: UpdateInfo | null) => void): Promise<UnlistenFn> =>
  listen<UpdateInfo | null>("update", (e) => cb(e.payload));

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

/** Mirrors `format::minutes_label` in Rust for whole minutes: "45 min", "3 h", "2 h 30 min". */
export function minutesLabel(mins: number): string {
  const m = Math.max(0, Math.floor(mins));
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 === 0 ? `${h} h` : `${h} h ${m % 60} min`;
}

export const isMac = navigator.userAgent.includes("Mac");

const MAC_MODS: Record<string, string> = {
  CONTROL: "⌃",
  CTRL: "⌃",
  ALT: "⌥",
  OPTION: "⌥",
  SHIFT: "⇧",
  COMMANDORCONTROL: "⌘",
  CMDORCTRL: "⌘",
  COMMAND: "⌘",
  CMD: "⌘",
  SUPER: "⌘",
};
const PC_MODS: Record<string, string> = {
  CONTROL: "Ctrl",
  CTRL: "Ctrl",
  COMMANDORCONTROL: "Ctrl",
  CMDORCTRL: "Ctrl",
  ALT: "Alt",
  OPTION: "Alt",
  SHIFT: "Shift",
  SUPER: "Super",
  COMMAND: "Super",
  CMD: "Super",
};
const MAC_ORDER = ["⌃", "⌥", "⇧", "⌘"];
const PC_ORDER = ["Ctrl", "Alt", "Shift", "Super"];
const KEY_NAMES: Record<string, [string, string]> = {
  ARROWUP: ["↑", "Up"],
  ARROWDOWN: ["↓", "Down"],
  ARROWLEFT: ["←", "Left"],
  ARROWRIGHT: ["→", "Right"],
  ENTER: ["↩", "Enter"],
  BACKSPACE: ["⌫", "Backspace"],
  DELETE: ["⌦", "Delete"],
  ESCAPE: ["⎋", "Esc"],
  TAB: ["⇥", "Tab"],
  SPACE: ["Space", "Space"],
  MINUS: ["-", "-"],
  EQUAL: ["=", "="],
  BRACKETLEFT: ["[", "["],
  BRACKETRIGHT: ["]", "]"],
  BACKSLASH: ["\\", "\\"],
  SEMICOLON: [";", ";"],
  QUOTE: ["'", "'"],
  COMMA: [",", ","],
  PERIOD: [".", "."],
  SLASH: ["/", "/"],
  BACKQUOTE: ["`", "`"],
};

function keyName(token: string): string {
  const up = token.toUpperCase();
  const named = KEY_NAMES[up];
  if (named) return isMac ? named[0] : named[1];
  const m = /^(?:KEY|DIGIT)(.)$/.exec(up);
  if (m) return m[1];
  if (up.startsWith("NUMPAD")) return `Num ${token.slice(6)}`;
  return token;
}

/** "CommandOrControl+Alt+F" -> "⌘⌥F" on macOS, "Ctrl+Alt+F" elsewhere. */
export function formatShortcut(combo: string): string {
  const mods = isMac ? MAC_MODS : PC_MODS;
  const order = isMac ? MAC_ORDER : PC_ORDER;
  const held = new Set<string>();
  let key = "";
  for (const t of combo.split("+").map((x) => x.trim())) {
    const mod = mods[t.toUpperCase()];
    if (mod) held.add(mod);
    else key = keyName(t);
  }
  const parts = [...order.filter((m) => held.has(m)), key].filter(Boolean);
  return parts.join(isMac ? "" : "+");
}

const MODIFIER_CODES = /^(Shift|Control|Alt|Meta|OS|Fn|CapsLock)/;

/**
 * Turns a key press into a stored combo. `null` while only modifiers are held;
 * `{ error }` when no Ctrl, Alt or Cmd/Super is held.
 */
export function comboFromEvent(e: KeyboardEvent): string | null | { error: string } {
  if (MODIFIER_CODES.test(e.code) || !e.code) return null;
  const mods: string[] = [];
  if (isMac) {
    if (e.ctrlKey) mods.push("Control");
    if (e.metaKey) mods.push("CommandOrControl");
  } else {
    if (e.ctrlKey) mods.push("CommandOrControl");
    if (e.metaKey) mods.push("Super");
  }
  if (e.altKey) mods.push("Alt");
  if (mods.length === 0) {
    return { error: isMac ? "Hold ⌘, ⌥ or ⌃ together with the key." : "Hold Ctrl or Alt together with the key." };
  }
  if (e.shiftKey) mods.push("Shift");
  return [...mods, e.code].join("+");
}

/** Live preview of held modifiers while recording, e.g. "⌘⌥". */
export function heldModifiers(e: KeyboardEvent): string {
  const parts: string[] = [];
  if (isMac) {
    if (e.ctrlKey) parts.push("⌃");
    if (e.altKey) parts.push("⌥");
    if (e.shiftKey) parts.push("⇧");
    if (e.metaKey) parts.push("⌘");
    return parts.join("");
  }
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Super");
  return parts.join("+");
}
