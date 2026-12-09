import "./style.css";
import { followSystemAccent } from "./accent";
import { shortHours } from "./format";
import {
  clock,
  getStatus,
  getUpdate,
  installUpdate,
  minutesLabel,
  onStatus,
  onUpdate,
  openSettings,
  openStats,
  startSession,
  stopSession,
  type StatusPayload,
  type UpdateInfo,
} from "./api";

followSystemAccent();

const app = document.getElementById("app") as HTMLElement;

let current: StatusPayload = {
  status: { state: "idle" },
  today: "Today: 0 min",
  todaySecs: 0,
  goalMinutes: 0,
  presets: [25, 50],
  week: [],
};
let receivedAt = performance.now();
let update: UpdateInfo | null = null;
let timeEl: HTMLElement | null = null;
let barEl: HTMLElement | null = null;

const SVG_NS = "http://www.w3.org/2000/svg";

/** Builds a small inline SVG icon; shapes use currentColor so CSS sets the colour. */
function icon(cls: string, viewBox: string, markup: string): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", viewBox);
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", cls);
  svg.innerHTML = markup;
  return svg;
}

/** The app-icon heron (assets/icon/heron.svg), without the rounded square. */
const HERON =
  '<path d="M40 52 C46 42 62 42 71 50 C76 54 73 61 64 62 L46 62 C39 62 35 58 40 52 Z" fill="currentColor"/>' +
  '<path d="M43 50 C33 43 51 36 44 26" fill="none" stroke="currentColor" stroke-width="4.5" stroke-linecap="round"/>' +
  '<circle cx="44" cy="24" r="4" fill="currentColor"/>' +
  '<path d="M41 22 L22 25.5 L41 26.5 Z" fill="currentColor"/>' +
  '<path d="M70 52 L82 60 L68 57 Z" fill="currentColor"/>' +
  '<path d="M55 61 L55 88 M49 88 L62 88" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"/>';

const GEAR =
  '<circle cx="12" cy="12" r="3"/>' +
  '<path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>';

const CHART = '<path d="M4 4v16h16"/><path d="M7 15l4-4 3 3 5-6"/>';

const PLAY = '<path d="M5 3.2v9.6l7.6-4.8z" fill="currentColor"/>';
const STOP = '<rect x="4" y="4" width="8" height="8" rx="1.6" fill="currentColor"/>';

function button(
  label: string,
  cls: string,
  onClick: () => void,
  lead?: SVGSVGElement,
): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = cls;
  if (lead) b.append(lead);
  if (label) b.append(document.createTextNode(label));
  b.addEventListener("click", onClick);
  return b;
}

function el(tag: string, cls: string, text?: string): HTMLElement {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function run<T>(p: Promise<T>) {
  p.catch((e) => console.error(e));
}

function displayedSecs(): number {
  const s = current.status;
  if (s.state !== "running") return 0;
  const offset = Math.floor((performance.now() - receivedAt) / 1000);
  if (s.remainingSecs !== null) return s.remainingSecs - offset;
  return s.elapsedSecs + offset;
}

function tick() {
  const secs = displayedSecs();
  if (timeEl) timeEl.textContent = clock(secs);
  const s = current.status;
  if (barEl && s.state === "running" && s.mode.kind === "countdown") {
    const total = s.mode.minutes * 60;
    const done = total > 0 ? 1 - Math.max(0, secs) / total : 0;
    barEl.style.transform = `scaleX(${Math.min(1, Math.max(0, done))})`;
  }
}

function header(): HTMLElement {
  const h = el("header", "brand");
  h.append(icon("heron", "18 18 70 74", HERON), el("span", "wordmark", "Heron"));
  if (update) {
    const b = button(
      update.updating ? "Updating…" : `Update to ${update.version}`,
      "update",
      () => run(installUpdate()),
    );
    b.disabled = update.updating;
    h.append(b);
  }
  return h;
}

function applyUpdate(u: UpdateInfo | null) {
  update = u;
  const old = app.querySelector("header.brand");
  if (old) old.replaceWith(header());
}

function idleView(main: HTMLElement) {
  main.classList.add("idle");
  const start = button(
    "Start",
    "primary start",
    () => run(startSession({ kind: "stopwatch" })),
    icon("glyph", "0 0 16 16", PLAY),
  );
  const presets = el("div", "presets");
  if (import.meta.env.DEV) {
    presets.append(button("1 min", "pill", () => run(startSession({ kind: "countdown", minutes: 1 }))));
  }
  for (const minutes of current.presets) {
    presets.append(
      button(`${minutes} min`, "pill", () => run(startSession({ kind: "countdown", minutes }))),
    );
  }
  main.append(start, presets);
  if (current.week.length === 7) main.append(weekChart());
}

const svg = (tag: string, attrs: Record<string, string | number>): SVGElement => {
  const e = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  return e;
};

/** Seven quiet bars, today rightmost; the goal (if any) as a faint line. */
function weekChart(): HTMLElement {
  const wrap = el("section", "week");
  // A visible title, so the bars read as history rather than settings.
  const title = el("h2", "week-title", "Last 7 days");
  title.id = "week-title";
  wrap.setAttribute("aria-labelledby", "week-title");
  const goalSecs = current.goalMinutes * 60;
  const max = Math.max(3600, goalSecs, ...current.week.map((d) => d.secs));
  const bars = el("div", "bars");
  if (goalSecs > 0) {
    const line = el("div", "goal-line");
    line.style.bottom = `${(goalSecs / max) * 100}%`;
    bars.append(line);
  }
  const days = el("div", "days");
  current.week.forEach((d, i) => {
    const today = i === current.week.length - 1;
    const col = el("button", today ? "col now" : "col");
    col.setAttribute("type", "button");
    col.setAttribute("aria-label", d.label);
    col.addEventListener("click", () => run(openStats(d.date)));
    const bar = el("div", d.secs >= 60 ? "bar-v" : "bar-v zero");
    const val = el("span", "val", shortHours(d.secs));
    if (d.secs >= 60) {
      const h = Math.max(6, (d.secs / max) * 100);
      bar.style.height = `${h}%`;
      val.style.bottom = `calc(${h}% + 2px)`;
    }
    col.append(val, bar);
    bars.append(col);
    const initial = el("span", today ? "now" : "", d.initial);
    days.append(initial);
  });
  wrap.append(title, bars, days);
  return wrap;
}

/** A thin ring showing today against the daily goal; filled once reached. */
function goalRing(): SVGSVGElement | null {
  const goal = current.goalMinutes * 60;
  if (goal <= 0) return null;
  const frac = Math.min(1, current.todaySecs / goal);
  const done = frac >= 1;
  const r = 6;
  const c = 2 * Math.PI * r;
  const ring = document.createElementNS(SVG_NS, "svg");
  ring.setAttribute("viewBox", "0 0 16 16");
  ring.setAttribute("class", done ? "ring done" : "ring");
  ring.setAttribute("aria-hidden", "true");
  ring.append(svg("circle", { class: "ring-track", cx: 8, cy: 8, r }));
  if (done) {
    ring.append(
      svg("circle", { class: "ring-fill", cx: 8, cy: 8, r: r + 1 }),
      svg("path", { class: "ring-check", d: "M5.4 8.2l1.8 1.8 3.4-3.6" }),
    );
  } else if (frac > 0) {
    ring.append(
      svg("circle", {
        class: "ring-progress",
        cx: 8,
        cy: 8,
        r,
        "stroke-dasharray": `${(frac * c).toFixed(2)} ${c.toFixed(2)}`,
        transform: "rotate(-90 8 8)",
      }),
    );
  }
  return ring;
}

function runningView(main: HTMLElement) {
  const s = current.status;
  if (s.state !== "running") return;
  main.classList.add("running");
  const time = el("div", "time");
  time.setAttribute("role", "timer");
  timeEl = time;

  const meta = el("div", "meta");
  if (s.mode.kind === "countdown") {
    const track = el("div", "track");
    const bar = el("div", "bar");
    track.append(bar);
    barEl = bar;
    meta.append(track, el("span", "caption", `of ${s.mode.minutes} min`));
  } else {
    meta.classList.add("live");
    meta.append(el("span", "pulse"), el("span", "caption", "In focus"));
  }

  const stop = button("Stop", "stop", () => run(stopSession()), icon("glyph", "0 0 16 16", STOP));
  main.append(time, meta, stop);
  tick();
}

function footer(): HTMLElement {
  const f = document.createElement("footer");
  const today = el("span", "today");
  const ring = goalRing();
  if (ring) {
    today.append(ring);
    const goal = minutesLabel(current.goalMinutes);
    today.setAttribute("role", "group");
    today.setAttribute(
      "aria-label",
      current.todaySecs >= current.goalMinutes * 60
        ? `Daily goal of ${goal} reached`
        : `${minutesLabel(current.todaySecs / 60)} of ${goal} goal`,
    );
  }
  const m = /^Today:\s*(.*)$/.exec(current.today);
  if (m) today.append(el("span", "label", "Today"), el("span", "value", m[1]));
  else today.append(document.createTextNode(current.today));
  const gear = button("", "gear", () => run(openSettings()), icon("glyph", "0 0 24 24", GEAR));
  gear.setAttribute("aria-label", "Settings");
  const stats = button("", "gear", () => run(openStats()), icon("glyph", "0 0 24 24", CHART));
  stats.setAttribute("aria-label", "Statistics");
  f.append(today, stats, gear);
  return f;
}

function render() {
  const main = document.createElement("main");
  timeEl = null;
  barEl = null;
  if (current.status.state === "running") runningView(main);
  else idleView(main);
  app.replaceChildren(header(), main, footer());
}

/** Everything that changes the layout; running seconds only tick. */
function shapeKey(p: StatusPayload): string {
  const s = p.status;
  const run = s.state === "running" ? `running|${JSON.stringify(s.mode)}` : "idle";
  const week = p.week.map((d) => Math.floor(d.secs / 60)).join(",");
  return `${run}|${p.today}|${p.presets.join(",")}|${p.goalMinutes}|${week}`;
}

function apply(p: StatusPayload) {
  const changed = shapeKey(p) !== shapeKey(current);
  current = p;
  receivedAt = performance.now();
  if (changed) render();
  else tick();
}

async function refresh() {
  try {
    apply(await getStatus());
  } catch (e) {
    console.error(e);
  }
}

render();
void refresh();
void onStatus(apply);
void getUpdate().then(applyUpdate, (e) => console.error(e));
void onUpdate(applyUpdate);
window.addEventListener("focus", () => void refresh());
setInterval(tick, 1000);
