import "./style.css";
import {
  clock,
  getStatus,
  onStatus,
  openSettings,
  startSession,
  stopSession,
  type StatusPayload,
} from "./api";

const app = document.getElementById("app") as HTMLElement;

let current: StatusPayload = { status: { state: "idle" }, today: "Today: 0 min" };
let receivedAt = performance.now();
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
  return h;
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
  presets.append(
    button("25 min", "pill", () => run(startSession({ kind: "countdown", minutes: 25 }))),
    button("50 min", "pill", () => run(startSession({ kind: "countdown", minutes: 50 }))),
  );
  main.append(start, presets);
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
  const m = /^Today:\s*(.*)$/.exec(current.today);
  if (m) today.append(el("span", "label", "Today"), el("span", "value", m[1]));
  else today.textContent = current.today;
  const gear = button("", "gear", () => run(openSettings()), icon("glyph", "0 0 24 24", GEAR));
  gear.setAttribute("aria-label", "Settings");
  gear.title = "Settings";
  f.append(today, gear);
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

function shapeKey(p: StatusPayload): string {
  const s = p.status;
  return s.state === "running" ? `running|${JSON.stringify(s.mode)}|${p.today}` : `idle|${p.today}`;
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
window.addEventListener("focus", () => void refresh());
setInterval(tick, 1000);
