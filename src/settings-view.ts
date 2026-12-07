// The Settings view: its own window on macOS (settings.ts), a tab of the one
// Heron window on Windows and Linux (main.ts).
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  appFromPath,
  appIcon,
  comboFromEvent,
  DEFAULT_GOAL,
  DEFAULT_SHORTCUT,
  formatShortcut,
  getSettings,
  siteHelperOffer,
  getStatus,
  installSiteHelper,
  setBlockedSites,
  GOAL_MAX,
  heldModifiers,
  listCandidateApps,
  pauseShortcut,
  PRESET_MAX,
  PRESET_MIN,
  setBlocked,
  setDailyGoal,
  setDndDuringFocus,
  setLaunchAtLogin,
  setPresets,
  setShortcut,
  shortcutError,
  type BlockedApp,
  type CandidateApp,
  type Settings,
} from "./api";

/** Set by `mountSettings`. */
let root: HTMLElement;
/** Whether the view is on screen: always in its own window, only on its tab
 * in the tabbed one. */
let onScreen: () => boolean = () => true;

let settings: Settings = {
  blocked: [],
  blockedSites: [],
  launchAtLogin: false,
  onboardingDone: true,
  presets: [25, 50],
  shortcut: DEFAULT_SHORTCUT,
  dailyGoalMinutes: DEFAULT_GOAL,
  dndDuringFocus: false,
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

const sameId = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

function isBlocked(id: string): boolean {
  return settings.blocked.some((b) => sameId(b.id, id));
}

function byName(a: { name: string }, b: { name: string }): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
}

/* ---------- icons: letter tile now, real icon when it arrives ---------- */

/** Icons fetched this window lifetime: data URL, or null for "none". */
const iconCache = new Map<string, string | null>();
const iconWaiters = new Map<string, HTMLElement[]>();
const iconQueue: string[] = [];
let iconsInFlight = 0;
const ICON_CONCURRENCY = 4;

function showIcon(tile: HTMLElement, url: string) {
  if (tile.querySelector("img")) return;
  const img = el("img");
  img.alt = "";
  img.draggable = false;
  img.src = url;
  img.addEventListener("load", () => tile.classList.add("has-img"), { once: true });
  img.addEventListener("error", () => img.remove(), { once: true });
  tile.append(img);
}

function pumpIcons() {
  while (iconsInFlight < ICON_CONCURRENCY && iconQueue.length > 0) {
    const path = iconQueue.shift() as string;
    iconsInFlight++;
    appIcon(path)
      .catch(() => null)
      .then((url) => {
        iconCache.set(path, url);
        for (const tile of iconWaiters.get(path) ?? []) if (url) showIcon(tile, url);
        iconWaiters.delete(path);
      })
      .finally(() => {
        iconsInFlight--;
        pumpIcons();
      });
  }
}

/** Queue an icon fetch; `urgent` moves it to the front (rows on screen). */
function requestIcon(path: string, tile: HTMLElement, urgent = false) {
  const cached = iconCache.get(path);
  if (cached !== undefined) {
    if (cached) showIcon(tile, cached);
    return;
  }
  const waiting = iconWaiters.get(path);
  if (waiting) {
    if (!waiting.includes(tile)) waiting.push(tile);
    const queued = iconQueue.indexOf(path);
    if (urgent && queued > 0) iconQueue.unshift(...iconQueue.splice(queued, 1));
    return;
  }
  iconWaiters.set(path, [tile]);
  if (urgent) iconQueue.unshift(path);
  else iconQueue.push(path);
  pumpIcons();
}

/** Letter tile now; the real icon replaces it when (and if) it arrives. */
function iconTile(name: string, path: string | null | undefined): HTMLElement {
  const tile = el("span", "icon");
  tile.setAttribute("aria-hidden", "true");
  tile.append(el("span", "letter", (name.trim()[0] ?? "?").toUpperCase()));
  if (path) {
    tile.dataset.path = path;
    requestIcon(path, tile);
  }
  return tile;
}

/* ---------- picker state ---------- */

interface Entry {
  id: string;
  name: string;
  path: string | null;
  running: boolean;
}

/** Rows in display order, fixed between re-sorts so clicks don't shuffle them. */
let entries: Entry[] = [];
/** How many leading `entries` were selected at the last sort. */
let selectedAtSort = 0;
let pickerScroll = 0;
/** The app scan is in flight. */
let loadingApps = false;
/** Put the caret in the search field on the next render. */
let focusSearch = false;

function pathFor(id: string): string | null {
  return candidates.find((c) => sameId(c.id, id))?.path ?? null;
}

/** Selected apps first, then the rest; both alphabetical. Blocked apps the
 * scan didn't find (e.g. added with Browse) still get a row. */
function sortEntries() {
  const all: Entry[] = candidates.map((c) => ({ ...c }));
  for (const b of settings.blocked) {
    if (!all.some((e) => sameId(e.id, b.id))) {
      all.push({ id: b.id, name: b.name, path: b.path ?? null, running: false });
    }
  }
  const on = all.filter((e) => isBlocked(e.id)).sort(byName);
  const off = all.filter((e) => !isBlocked(e.id)).sort(byName);
  entries = [...on, ...off];
  selectedAtSort = on.length;
}

function setPickerError(text: string) {
  message = text;
  const p = root.querySelector<HTMLElement>(".picker .error");
  if (p) {
    p.textContent = text;
    p.hidden = !text;
  }
}

function setRowState(row: HTMLElement, on: boolean) {
  row.setAttribute("aria-checked", String(on));
  row.classList.toggle("on", on);
}

async function toggle(entry: Entry, row: HTMLElement) {
  const on = !isBlocked(entry.id);
  const app: BlockedApp = { id: entry.id, name: entry.name, path: entry.path };
  const removed = settings.blocked.find((b) => sameId(b.id, entry.id));
  const next = on
    ? [...settings.blocked, app]
    : settings.blocked.filter((b) => !sameId(b.id, entry.id));
  rev++;
  settings.blocked = next;
  setRowState(row, on);
  setPickerError("");
  try {
    await setBlocked(next);
  } catch (e) {
    // Undo just this row; later toggles may already have landed.
    settings.blocked = on
      ? settings.blocked.filter((b) => !sameId(b.id, entry.id))
      : [...settings.blocked, removed ?? app];
    setRowState(row, !on);
    setPickerError(errText(e));
  }
}

/** Save the new app and show it ticked at the top of the list. */
async function addApp(found: CandidateApp) {
  if (!isBlocked(found.id)) {
    if (!candidates.some((c) => sameId(c.id, found.id))) candidates.push(found);
    rev++;
    const previous = settings.blocked;
    settings.blocked = [...previous, { id: found.id, name: found.name, path: found.path }];
    try {
      await setBlocked(settings.blocked);
    } catch (e) {
      settings.blocked = previous;
      setPickerError(errText(e));
      return;
    }
  }
  if (picking) {
    sortEntries();
    pickerScroll = 0;
    fillPicker();
  } else {
    render();
  }
}

function defaultPathForOs(): { defaultPath?: string } {
  const ua = navigator.userAgent;
  if (ua.includes("Mac")) return { defaultPath: "/Applications" };
  if (ua.includes("Windows")) return {};
  return { defaultPath: "/usr/share/applications" };
}

async function browse() {
  setPickerError("");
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
      setPickerError("Not an app Heron can block.");
      return;
    }
    await addApp(found);
  } catch (e) {
    setPickerError(errText(e));
  }
}

async function openPicker() {
  message = "";
  query = "";
  picking = true;
  pickerScroll = 0;
  candidates = [];
  loadingApps = true;
  focusSearch = true;
  sortEntries();
  render();
  try {
    candidates = await listCandidateApps();
  } catch (e) {
    message = errText(e);
  }
  loadingApps = false;
  if (!picking) return;
  sortEntries();
  render();
}

/** Fill in paths the scan knows for apps saved before paths were kept. */
function withKnownPaths(apps: BlockedApp[]): BlockedApp[] {
  return apps.map((b) => (b.path ? b : { ...b, path: pathFor(b.id) ?? b.path ?? null }));
}

function closePicker() {
  picking = false;
  query = "";
  const enriched = withKnownPaths(settings.blocked);
  if (enriched.some((b, i) => b.path !== settings.blocked[i].path)) {
    settings.blocked = enriched;
    void setBlocked(enriched).catch(() => {});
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
    const label = el("span", "app-label");
    label.append(iconTile(a.name, a.path ?? pathFor(a.id)), el("span", "name", a.name));
    li.append(label);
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

// Sites to block during focus.
let siteDraft = "";
let siteMessage = "";
let focusSiteInput = false;
let sessionRunning = false;

async function saveSites(next: string[], fromInput: boolean) {
  rev++;
  try {
    settings.blockedSites = await setBlockedSites(next);
    siteMessage = "";
    if (fromInput) siteDraft = "";
  } catch (e) {
    siteMessage = errText(e);
  }
  focusSiteInput = fromInput;
  render();
}

// The site helper: one system permission, then no dialog per session.
/** Show the one-time "Allow…" line. */
let offerHelper = false;
let askingHelper = false;

async function allowSiteHelper() {
  askingHelper = true;
  render();
  try {
    offerHelper = !(await installSiteHelper());
  } catch (e) {
    siteMessage = errText(e);
  }
  askingHelper = false;
  render();
}

/** Nothing when the helper is installed; otherwise the one-time ask. */
function siteHelperNote(): HTMLElement[] {
  if (!offerHelper) return [];
  const p = el("p", "hint", "Site blocking needs a one-time permission. ");
  const allow = button("Allow…", "link inline", () => void allowSiteHelper());
  allow.disabled = askingHelper;
  p.append(allow);
  return [p];
}

function sitesSection(): HTMLElement {
  const section = el("section", "sites");
  section.append(el("h2", "section-title", "Sites to block during focus"), ...siteHelperNote());
  if (settings.blockedSites.length > 0) {
    const ul = el("ul", "apps");
    for (const site of settings.blockedSites) {
      const li = el("li");
      li.append(el("span", "name", site));
      const x = button("×", "remove", () =>
        void saveSites(settings.blockedSites.filter((s) => s !== site), false),
      );
      x.setAttribute("aria-label", `Remove ${site}`);
      li.append(x);
      ul.append(li);
    }
    section.append(ul);
  }
  const row = el("form", "site-add");
  const input = el("input", "search");
  input.type = "text";
  input.placeholder = "youtube.com";
  input.setAttribute("aria-label", "Website");
  input.autocapitalize = "off";
  input.spellcheck = false;
  input.value = siteDraft;
  input.addEventListener("input", () => {
    siteDraft = input.value;
  });
  const add = el("button", "", "Add");
  add.type = "submit";
  row.append(input, add);
  row.addEventListener("submit", (e) => {
    e.preventDefault();
    const v = input.value.trim();
    if (v) void saveSites([...settings.blockedSites, v], true);
  });
  section.append(row);
  if (siteMessage) section.append(el("p", "error", siteMessage));
  if (sessionRunning) section.append(el("p", "hint", "Applies from the next focus session"));
  if (focusSiteInput) {
    focusSiteInput = false;
    requestAnimationFrame(() => input.focus());
  }
  return section;
}

// Do Not Disturb during focus (macOS only).
const isMac = navigator.userAgent.includes("Mac");
/** The Add Shortcut sheet was opened; check again when the window is back. */
let dndPending = false;
let dndMessage = "";

async function saveDnd(want: boolean, offer: boolean) {
  rev++;
  try {
    const res = await setDndDuringFocus(want, offer);
    settings.dndDuringFocus = res === "on";
    dndPending = res === "needsShortcut";
    dndMessage = dndPending ? "Add the shortcut in Shortcuts, then come back here." : "";
  } catch (e) {
    dndPending = false;
    dndMessage = errText(e);
  }
  render();
}

/** The Do Not Disturb checkbox for the footer, with its hint and note. */
function dndToggle(): HTMLElement[] {
  const label = el("label", "opt");
  const box = el("input");
  box.type = "checkbox";
  box.checked = settings.dndDuringFocus;
  box.addEventListener("change", () => void saveDnd(box.checked, true));
  label.title = "Also silences your iPhone if Focus is shared across devices.";
  label.append(box, el("span", undefined, "Do Not Disturb during focus"));
  const out: HTMLElement[] = [label];
  if (dndMessage) out.push(el("p", dndPending ? "hint" : "error", dndMessage));
  return out;
}

function pickRow(entry: Entry): HTMLLIElement {
  const li = el("li", "pick-row");
  const row = el("button", "row");
  row.type = "button";
  row.setAttribute("role", "checkbox");
  setRowState(row, isBlocked(entry.id));
  row.append(
    el("span", "check"),
    iconTile(entry.name, entry.path),
    el("span", "name", entry.name),
  );
  if (entry.running) row.append(el("span", "tag", "running"));
  row.addEventListener("click", () => void toggle(entry, row));
  li.append(row);
  li.dataset.name = entry.name.toLowerCase();
  return li;
}

/** Rebuild the rows in the current sort order (open, Enter, Browse). */
function fillPicker() {
  const list = root.querySelector<HTMLUListElement>(".picker .apps.pick");
  if (!list) return;
  list.replaceChildren();
  entries.forEach((entry, i) => {
    if (i === selectedAtSort && i > 0) {
      const sep = el("li", "sep", "Other apps");
      sep.setAttribute("role", "presentation");
      list.append(sep);
    }
    list.append(pickRow(entry));
  });
  applyFilter();
  list.scrollTop = pickerScroll;
}

/** Show rows whose name matches the query, without rebuilding them. */
function applyFilter() {
  const list = root.querySelector<HTMLUListElement>(".picker .apps.pick");
  const none = root.querySelector<HTMLElement>(".picker .no-match");
  if (!list || !none) return;
  const q = query.trim().toLowerCase();
  let before = 0;
  let after = 0;
  let sep: HTMLElement | null = null;
  for (const li of Array.from(list.children) as HTMLElement[]) {
    if (li.classList.contains("sep")) {
      sep = li;
      continue;
    }
    const show = (li.dataset.name ?? "").includes(q);
    li.hidden = !show;
    if (show) {
      if (sep) after++;
      else before++;
    }
  }
  if (sep) sep.hidden = before === 0 || after === 0;
  // Fetch the icons of the first rows now on screen before the rest.
  const shown = Array.from(list.querySelectorAll<HTMLElement>(".pick-row:not([hidden]) .icon"));
  for (const tile of shown.slice(0, 12).reverse()) {
    if (tile.dataset.path) requestIcon(tile.dataset.path, tile, true);
  }
  none.hidden = loadingApps || before + after > 0;
  list.hidden = before + after === 0;
}

function pickerSection(): HTMLElement {
  const section = el("section", "picker");
  const input = el("input", "search");
  input.type = "search";
  input.placeholder = "Search apps";
  input.spellcheck = false;
  input.autocomplete = "off";
  input.setAttribute("autocorrect", "off");
  input.setAttribute("autocapitalize", "off");
  input.setAttribute("aria-label", "Search apps");
  input.value = query;
  input.addEventListener("input", () => {
    query = input.value;
    applyFilter();
  });
  input.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    const first = root.querySelector<HTMLElement>(".picker .pick-row:not([hidden]) .row");
    const index = first
      ? Array.from(root.querySelectorAll(".picker .pick-row .row")).indexOf(first)
      : -1;
    const entry = entries[index];
    if (!query.trim() || !entry || !first) return;
    query = "";
    input.value = "";
    void (async () => {
      if (!isBlocked(entry.id)) await toggle(entry, first);
      sortEntries();
      pickerScroll = 0;
      fillPicker();
    })();
  });

  const list = el("ul", "apps pick");
  list.setAttribute("aria-label", "Apps");
  list.addEventListener("scroll", () => {
    pickerScroll = list.scrollTop;
  });
  const none = el("p", "no-match");
  none.append("No matches. Try ", button("Browse…", "link inline", () => void browse()));
  none.hidden = true;
  const loading = loadingApps && entries.length === 0;
  if (loading) list.append(el("li", "loading", "Looking for apps…"));

  const error = el("p", "error", message);
  error.hidden = !message;
  const done = button("Done", "", closePicker);
  const other = button("Not in the list? Browse…", "link", () => void browse());
  const foot = el("div", "picker-foot");
  foot.append(other, done);
  section.append(input, list, none, error, foot);
  const focus = focusSearch;
  focusSearch = false;
  queueMicrotask(() => {
    if (!loading) fillPicker();
    if (focus) {
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
    }
  });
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
    row(
      "Countdowns",
      p0,
      el("span", "unit", "min"),
      p1,
      el("span", "unit", "min"),
      el("span", "switch-slot"),
    ),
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
    goalControls.push(el("span", "off span4", "Off"));
  }
  goalControls.push(
    switchInput(goalOn, "Daily goal", (on) => void saveGoal(on ? lastGoal : 0)),
  );
  list.append(row("Daily goal", ...goalControls));

  // Global shortcut
  const shortcutControls: Node[] = [];
  if (recording) {
    const keys = el("kbd", "keys recording span2", recording.held || "Press…");
    keys.setAttribute("aria-live", "polite");
    shortcutControls.push(keys, button("Cancel", "small span2", stopRecording));
  } else {
    if (settings.shortcut) {
      shortcutControls.push(el("kbd", "keys span2", formatShortcut(settings.shortcut)));
    } else {
      shortcutControls.push(el("span", "off span2", "Off"));
    }
    shortcutControls.push(button("Change", "small span2", startRecording));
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
  const active = document.activeElement;
  if (picking && active instanceof HTMLInputElement && active.classList.contains("search")) {
    focusSearch = true;
  }
  root.replaceChildren();
  const main = el("main", "settings");
  if (!settings.onboardingDone) {
    main.append(el("p", "intro", "Pick the apps that pull you away."));
  } else {
    main.append(el("h2", "section-title", "Apps to close during focus"));
  }
  if (picking) {
    // The checklist replaces the compact list while it is open.
    main.append(pickerSection());
  } else {
    main.append(blockedSection());
    const actions = el("div", "actions");
    actions.append(button("Add app…", "", () => void openPicker()));
    main.append(actions);
    if (message) main.append(el("p", "error", message));
    main.append(sitesSection());
  }
  main.append(timerSection());

  const footer = el("div", "login");
  const label = el("label", "opt");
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
  footer.append(label);
  if (isMac) footer.append(...dndToggle());
  main.append(footer);
  root.append(main);
}

async function init() {
  const seen = rev;
  try {
    const [loaded, shortcutProblem, status, helper] = await Promise.all([
      getSettings(),
      shortcutError(),
      getStatus(),
      siteHelperOffer(),
    ]);
    if (seen !== rev) return;
    settings = loaded;
    offerHelper = helper;
    sessionRunning = status.status.state === "running";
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
    else if (e.key === "Escape" && picking && onScreen()) closePicker();
  },
  true,
);
window.addEventListener("keyup", onRecordKeyUp, true);
window.addEventListener("focus", () => {
  if (dndPending) void saveDnd(true, false);
});
window.addEventListener("blur", stopRecording);

/** Put the view into `root` and load it. */
export function mountSettings(el: HTMLElement, visible: () => boolean = () => true) {
  root = el;
  onScreen = visible;
  // The site helper was installed (first launch or "Allow…").
  void listen("site-helper", () => {
    offerHelper = false;
    render();
  });
  void init();
}

/** Shown again after being hidden: start over, as a newly opened window. */
export function settingsShown() {
  if (recording) stopRecording();
  picking = false;
  query = "";
  message = "";
  siteMessage = "";
  void init();
}

/** Left on screen but no longer visible (another tab): drop a recording. */
export function settingsHidden() {
  stopRecording();
}
