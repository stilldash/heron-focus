import "./style.css";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  appFromPath,
  comboFromEvent,
  DEFAULT_GOAL,
  DEFAULT_SHORTCUT,
  formatShortcut,
  getSettings,
  GOAL_MAX,
  heldModifiers,
  listCandidateApps,
  pauseShortcut,
  PRESET_MAX,
  PRESET_MIN,
  setBlocked,
  setDailyGoal,
  setLaunchAtLogin,
  setPresets,
  setShortcut,
  shortcutError,
  type BlockedApp,
  type CandidateApp,
  type Settings,
} from "./api";

const root = document.getElementById("app") as HTMLElement;

let settings: Settings = {
  blocked: [],
  launchAtLogin: false,
  onboardingDone: true,
  presets: [25, 50],
  shortcut: DEFAULT_SHORTCUT,
  dailyGoalMinutes: DEFAULT_GOAL,
};
/** Message under the timer card (presets, goal, shortcut). */
let timerMessage = "";
/** Recording a new shortcut: the live preview of held modifiers. */
let recording: { held: string } | null = null;
/** Last shortcut and goal that were on, restored when switched back on. */
let lastShortcut = DEFAULT_SHORTCUT;
let lastGoal = DEFAULT_GOAL;
let picking = false;
let candidates: CandidateApp[] = [];
let query = "";
let message = "";
/** Bumped on every local change; stale loads are discarded. */
let rev = 0;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function button(label: string, cls: string, onClick: () => void): HTMLButtonElement {
  const b = el("button", cls, label);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}

function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

async function persist(apps: BlockedApp[]) {
  rev++;
  const previous = settings.blocked;
  settings.blocked = apps;
  render();
  try {
    await setBlocked(apps);
  } catch (e) {
    settings.blocked = previous;
    message = errText(e);
    render();
  }
}

function isBlocked(id: string): boolean {
  return settings.blocked.some((b) => b.id.toLowerCase() === id.toLowerCase());
}

function addApp(app: { id: string; name: string }) {
  if (isBlocked(app.id)) return;
  message = "";
  void persist([...settings.blocked, { id: app.id, name: app.name }]);
}

function defaultPathForOs(): { defaultPath?: string } {
  const ua = navigator.userAgent;
  if (ua.includes("Mac")) return { defaultPath: "/Applications" };
  if (ua.includes("Windows")) return {};
  return { defaultPath: "/usr/share/applications" };
}

async function browse() {
  message = "";
  try {
    const picked = await open({
      multiple: false,
      directory: false,
      ...defaultPathForOs(),
      filters: [{ name: "Applications", extensions: ["app", "exe", "desktop"] }],
    });
    if (typeof picked !== "string") return;
    const found = await appFromPath(picked);
    if (!found) {
      message = "Not an app Heron can block.";
      render();
      return;
    }
    addApp(found);
  } catch (e) {
    message = errText(e);
    render();
  }
}

async function openPicker() {
  message = "";
  query = "";
  picking = true;
  candidates = [];
  render();
  try {
    candidates = await listCandidateApps();
  } catch (e) {
    message = errText(e);
  }
  render();
}

function blockedSection(): HTMLElement {
  const section = el("section", "blocked");
  if (settings.blocked.length === 0) {
    section.append(el("p", "empty", "No apps yet."));
    return section;
  }
  const ul = el("ul", "apps");
  for (const a of settings.blocked) {
    const li = el("li");
    li.append(el("span", "name", a.name));
    const x = button("×", "remove", () =>
      void persist(settings.blocked.filter((b) => b.id !== a.id)),
    );
    x.setAttribute("aria-label", `Remove ${a.name}`);
    li.append(x);
    ul.append(li);
  }
  section.append(ul);
  return section;
}

function closePicker() {
  picking = false;
  query = "";
  render();
}

function pickerSection(): HTMLElement {
  const section = el("section", "picker");
  const input = el("input", "search");
  input.type = "search";
  input.placeholder = "Search apps";
  input.value = query;
  const list = el("ul", "apps pick");
  const fill = () => {
    list.replaceChildren();
    const q = query.trim().toLowerCase();
    const shown = candidates.filter((c) => c.name.toLowerCase().includes(q));
    for (const c of shown) {
      const li = el("li");
      const added = isBlocked(c.id);
      const b = el("button", "row");
      b.type = "button";
      b.disabled = added;
      b.append(el("span", "name", c.name));
      if (c.running) b.append(el("span", "tag", "running"));
      if (added) b.append(el("span", "tag", "added"));
      b.addEventListener("click", () => {
        addApp(c);
        fill();
      });
      li.append(b);
      list.append(li);
    }
  };
  input.addEventListener("input", () => {
    query = input.value;
    fill();
  });
  fill();
  const done = button("Done", "", closePicker);
  const other = button("Not in the list? Browse…", "link", () => void browse());
  const foot = el("div", "picker-foot");
  foot.append(other, done);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closePicker();
  });
  section.append(input, list, foot);
  queueMicrotask(() => input.focus());
  return section;
}


function switchInput(checked: boolean, label: string, onChange: (on: boolean) => void): HTMLInputElement {
  const box = el("input", "switch");
  box.type = "checkbox";
  box.setAttribute("role", "switch");
  box.checked = checked;
  box.setAttribute("aria-label", label);
  box.addEventListener("change", () => onChange(box.checked));
  return box;
}

function numberInput(value: number, min: number, max: number, label: string): HTMLInputElement {
  const input = el("input", "num");
  input.type = "number";
  input.inputMode = "numeric";
  input.min = String(min);
  input.max = String(max);
  input.step = "1";
  input.value = String(value);
  input.setAttribute("aria-label", label);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") input.blur();
  });
  return input;
}

function row(label: string, ...controls: Node[]): HTMLElement {
  const li = el("li", "row-setting");
  const right = el("div", "controls");
  right.append(...controls);
  li.append(el("span", "name", label), right);
  return li;
}

function parseWhole(v: string): number | null {
  return /^\s*\d+\s*$/.test(v) ? Number(v) : null;
}

async function savePresets(next: [number, number]) {
  const bad = next.find((m) => !Number.isInteger(m) || m < PRESET_MIN || m > PRESET_MAX);
  if (bad !== undefined) {
    timerMessage = `Countdowns can be ${PRESET_MIN} to ${PRESET_MAX} minutes.`;
    render();
    return;
  }
  rev++;
  const previous = settings.presets;
  const hadMessage = timerMessage !== "";
  settings.presets = next;
  timerMessage = "";
  try {
    await setPresets(next);
    // The inputs already show the new values; re-rendering would drop focus.
    if (hadMessage) render();
  } catch (e) {
    settings.presets = previous;
    timerMessage = errText(e);
    render();
  }
}

/** `rerender` is false when the hour/minute inputs already show the value. */
async function saveGoal(minutes: number, rerender = true) {
  if (!Number.isInteger(minutes) || minutes < 0 || minutes > GOAL_MAX) {
    timerMessage = `The daily goal can be at most ${GOAL_MAX / 60} hours.`;
    render();
    return;
  }
  rev++;
  const previous = settings.dailyGoalMinutes;
  const hadMessage = timerMessage !== "";
  settings.dailyGoalMinutes = minutes;
  timerMessage = "";
  try {
    await setDailyGoal(minutes);
    if (minutes > 0) lastGoal = minutes;
    // Reaching 0 from the inputs swaps them for "Off", so that re-renders too.
    if (rerender || hadMessage || minutes === 0) render();
  } catch (e) {
    settings.dailyGoalMinutes = previous;
    timerMessage = errText(e);
    render();
  }
}

async function saveShortcut(next: string | null) {
  rev++;
  try {
    await setShortcut(next);
    settings.shortcut = next;
    if (next) lastShortcut = next;
    timerMessage = "";
  } catch (e) {
    timerMessage = errText(e);
  }
  render();
}

function startRecording() {
  if (recording) return;
  timerMessage = "";
  recording = { held: "" };
  render();
  void pauseShortcut(true).catch(() => {});
}

function stopRecording() {
  if (!recording) return;
  recording = null;
  render();
  void pauseShortcut(false).catch(() => {});
}

function onRecordKey(e: KeyboardEvent) {
  if (!recording) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey) {
    stopRecording();
    return;
  }
  const combo = comboFromEvent(e);
  if (combo === null) {
    recording.held = heldModifiers(e);
    render();
    return;
  }
  if (typeof combo === "object") {
    recording.held = "";
    timerMessage = combo.error;
    render();
    return;
  }
  recording = null;
  void saveShortcut(combo).finally(() => void pauseShortcut(false).catch(() => {}));
}

function onRecordKeyUp(e: KeyboardEvent) {
  if (!recording) return;
  e.preventDefault();
  recording.held = heldModifiers(e);
  render();
}

function timerSection(): HTMLElement {
  const section = el("section", "timer");
  section.append(el("h2", "section-title", "Timer"));
  const list = el("ul", "apps rows");

  // Countdown presets
  const [a, b] = settings.presets;
  const p0 = numberInput(a, PRESET_MIN, PRESET_MAX, "First countdown, minutes");
  const p1 = numberInput(b, PRESET_MIN, PRESET_MAX, "Second countdown, minutes");
  const commitPresets = () => {
    const x = parseWhole(p0.value);
    const y = parseWhole(p1.value);
    if (x === settings.presets[0] && y === settings.presets[1]) return;
    void savePresets([x ?? -1, y ?? -1]);
  };
  p0.addEventListener("change", commitPresets);
  p1.addEventListener("change", commitPresets);
  list.append(
    row("Countdowns", p0, el("span", "unit", "min"), p1, el("span", "unit", "min")),
  );

  // Daily goal
  const goal = settings.dailyGoalMinutes;
  const goalOn = goal > 0;
  const goalControls: Node[] = [];
  if (goalOn) {
    const h = numberInput(Math.floor(goal / 60), 0, GOAL_MAX / 60, "Daily goal, hours");
    const m = numberInput(goal % 60, 0, 59, "Daily goal, minutes");
    const commitGoal = () => {
      const hh = parseWhole(h.value);
      const mm = parseWhole(m.value);
      if (hh === null || mm === null || mm > 59) {
        timerMessage = "Enter whole hours and 0 to 59 minutes.";
        render();
        return;
      }
      const total = hh * 60 + mm;
      if (total !== settings.dailyGoalMinutes) void saveGoal(total, false);
    };
    h.addEventListener("change", commitGoal);
    m.addEventListener("change", commitGoal);
    goalControls.push(h, el("span", "unit", "h"), m, el("span", "unit", "min"));
  } else {
    goalControls.push(el("span", "off", "Off"));
  }
  goalControls.push(
    switchInput(goalOn, "Daily goal", (on) => void saveGoal(on ? lastGoal : 0)),
  );
  list.append(row("Daily goal", ...goalControls));

  // Global shortcut
  const shortcutControls: Node[] = [];
  if (recording) {
    const keys = el("kbd", "keys recording", recording.held || "Press keys…");
    keys.setAttribute("aria-live", "polite");
    shortcutControls.push(keys, button("Cancel", "small", stopRecording));
  } else {
    if (settings.shortcut) {
      shortcutControls.push(el("kbd", "keys", formatShortcut(settings.shortcut)));
    } else {
      shortcutControls.push(el("span", "off", "Off"));
    }
    shortcutControls.push(button("Change", "small", startRecording));
  }
  shortcutControls.push(
    switchInput(settings.shortcut !== null, "Start/Stop shortcut", (on) => {
      if (recording) stopRecording();
      void saveShortcut(on ? lastShortcut : null);
    }),
  );
  list.append(row("Start/Stop shortcut", ...shortcutControls));

  section.append(list);
  if (recording) {
    section.append(el("p", "hint", "Press the new combo. Esc cancels."));
  }
  if (timerMessage) section.append(el("p", "error", timerMessage));
  return section;
}

function render() {
  root.replaceChildren();
  const main = el("main", "settings");
  if (!settings.onboardingDone) {
    main.append(el("p", "intro", "Pick the apps that pull you away."));
  } else {
    main.append(el("h2", "section-title", "Apps to close during focus"));
  }
  main.append(blockedSection());

  if (picking) {
    main.append(pickerSection());
  } else {
    const actions = el("div", "actions");
    actions.append(button("Add app…", "", () => void openPicker()));
    main.append(actions);
  }
  if (message) main.append(el("p", "error", message));
  main.append(timerSection());

  const label = el("label", "login");
  const box = el("input");
  box.type = "checkbox";
  box.checked = settings.launchAtLogin;
  box.addEventListener("change", async () => {
    const want = box.checked;
    rev++;
    try {
      await setLaunchAtLogin(want);
      settings.launchAtLogin = want;
      message = "";
    } catch (e) {
      box.checked = !want;
      message = errText(e);
      render();
    }
  });
  label.append(box, el("span", undefined, "Open Heron at login"));
  main.append(label);
  root.append(main);
}

async function init() {
  const seen = rev;
  try {
    const [loaded, shortcutProblem] = await Promise.all([getSettings(), shortcutError()]);
    if (seen !== rev) return;
    settings = loaded;
    if (loaded.shortcut) lastShortcut = loaded.shortcut;
    if (loaded.dailyGoalMinutes > 0) lastGoal = loaded.dailyGoalMinutes;
    timerMessage =
      shortcutProblem && loaded.shortcut
        ? `${formatShortcut(loaded.shortcut)}: ${shortcutProblem}`
        : "";
  } catch (e) {
    if (seen !== rev) return;
    message = errText(e);
  }
  render();
}

window.addEventListener(
  "keydown",
  (e) => {
    if (recording) onRecordKey(e);
    else if (e.key === "Escape" && picking) closePicker();
  },
  true,
);
window.addEventListener("keyup", onRecordKeyUp, true);
window.addEventListener("blur", stopRecording);

// The window is hidden and reused: Rust emits this each time it shows it.
void listen("settings-shown", () => {
  if (recording) stopRecording();
  picking = false;
  query = "";
  message = "";
  void init();
});

void init();
