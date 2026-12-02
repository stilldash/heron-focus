import "./style.css";
import { followSystemAccent } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { closeStats, getStats, type Patterns, type Span, type StatsView } from "./api";
import {
  addDays,
  clockOfDay,
  dayTitle,
  duration,
  localToday,
  longDay,
  mondayOf,
  shortHours,
  spokenDuration,
  weekdayIndex,
  WEEKDAYS,
  weekTitle,
} from "./format";

followSystemAccent();

const root = document.getElementById("app") as HTMLElement;
const INITIALS = ["M", "T", "W", "T", "F", "S", "S"];

/** The view the window shows; `anchor` is a day inside the shown period. */
const state: { span: Span; anchor: string; today: string } = {
  span: "week",
  anchor: localToday(),
  today: localToday(),
};
let view: StatsView | null = null;
let error = "";
/** Bumped per request; older responses are dropped. */
let seq = 0;
/** Fade the content in on the next render (period or span changed). */
let fade = false;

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

/* ---------- state ---------- */

/** First day of the period that holds `anchor`. */
const periodStart = (span: Span, anchor: string) => (span === "week" ? mondayOf(anchor) : anchor);

function atLatest(): boolean {
  return periodStart(state.span, state.anchor) >= periodStart(state.span, state.today);
}

async function load(animate = false) {
  const mine = ++seq;
  if (animate) fade = true;
  try {
    const next = await getStats(state.anchor, state.span);
    if (mine !== seq) return;
    view = next;
    error = "";
    state.today = next.today;
    if (state.anchor > next.today) state.anchor = next.today;
  } catch (e) {
    if (mine !== seq) return;
    error = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
  }
  render();
}

function step(dir: -1 | 1) {
  if (dir === 1 && atLatest()) return;
  const next = addDays(state.anchor, state.span === "week" ? 7 * dir : dir);
  state.anchor = next > state.today ? state.today : next;
  void load(true);
}

function show(span: Span, anchor = state.anchor) {
  if (span === state.span && anchor === state.anchor) return;
  state.span = span;
  state.anchor = anchor > state.today ? state.today : anchor;
  void load(true);
}

/* ---------- top bar ---------- */

function topBar(): HTMLElement {
  const bar = el("header", "stats-top");
  const seg = el("div", "segmented");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", "Period");
  for (const [span, label] of [
    ["day", "Day"],
    ["week", "Week"],
  ] as const) {
    const b = button(label, state.span === span ? "seg on" : "seg", () => show(span));
    b.setAttribute("aria-pressed", String(state.span === span));
    seg.append(b);
  }

  const nav = el("div", "period-nav");
  const prev = button("‹", "nav", () => step(-1));
  prev.setAttribute("aria-label", state.span === "week" ? "Previous week" : "Previous day");
  const next = button("›", "nav", () => step(1));
  next.setAttribute("aria-label", state.span === "week" ? "Next week" : "Next day");
  next.disabled = atLatest();
  const start = periodStart(state.span, state.anchor);
  const title = el("h1", "period", state.span === "week" ? weekTitle(start) : dayTitle(start));
  title.setAttribute("aria-live", "polite");
  nav.append(prev, next, title);

  bar.append(seg, nav);
  return bar;
}

/* ---------- headline ---------- */

function headline(main: string, extras: string[]): HTMLElement {
  const h = el("p", "stats-head");
  h.append(el("span", "total", main));
  for (const x of extras) h.append(el("span", "extra", ` · ${x}`));
  return h;
}

function change(total: number, prev: number | null): string | null {
  if (!prev) return null;
  const pct = Math.round(((total - prev) / prev) * 100);
  if (pct === 0) return "same as last week";
  return `${pct > 0 ? "↑" : "↓"} ${Math.abs(pct)}% vs last week`;
}

/* ---------- week ---------- */

function weekView(v: StatsView): HTMLElement {
  const card = el("section", "stats-card");
  const extras: string[] = [];
  if (v.averageSecs !== null) extras.push(`${duration(v.averageSecs)} a day`);
  const delta = change(v.totalSecs, v.prevTotalSecs);
  if (delta) extras.push(delta);
  card.append(headline(duration(v.totalSecs), extras));
  if (v.goalMinutes > 0) {
    card.append(el("p", "stats-sub", `Goal met ${v.goalMetDays} of 7 days`));
  }

  const goalSecs = v.goalMinutes * 60;
  const max = Math.max(3600, goalSecs, ...v.days.map((d) => d.secs));
  const chart = el("div", "wk-chart");
  const plot = el("div", "wk-bars");
  if (goalSecs > 0) {
    const line = el("div", "wk-goal");
    line.style.bottom = `${(goalSecs / max) * 100}%`;
    line.append(el("span", "wk-goal-label", `Goal ${duration(goalSecs)}`));
    line.setAttribute("aria-hidden", "true");
    plot.append(line);
  }
  const initials = el("div", "wk-days");
  initials.setAttribute("aria-hidden", "true");
  for (const d of v.days) {
    const isToday = d.date === v.today;
    const future = d.date > v.today;
    const col = el("button", isToday ? "wk-col now" : "wk-col");
    col.type = "button";
    col.disabled = future;
    col.setAttribute("aria-label", `${longDay(d.date)}, ${spokenDuration(d.secs)}`);
    col.addEventListener("click", () => show("day", d.date));
    const val = el("span", "wk-val", shortHours(d.secs));
    val.setAttribute("aria-hidden", "true");
    const bar = el("span", d.secs >= 60 ? "wk-bar" : "wk-bar zero");
    if (d.secs >= 60) bar.style.height = `${Math.max(2, (d.secs / max) * 100)}%`;
    bar.append(val);
    col.append(bar);
    plot.append(col);
    initials.append(el("span", isToday ? "now" : "", INITIALS[weekdayIndex(d.date)]));
  }
  chart.append(plot, initials);
  card.append(chart);
  return card;
}

/* ---------- day ---------- */

function dayView(v: StatsView): HTMLElement {
  const card = el("section", "stats-card");
  const n = v.sessions.length;
  card.append(headline(duration(v.totalSecs), [`${n} ${n === 1 ? "session" : "sessions"}`]));

  const line = el("div", "timeline");
  line.setAttribute("role", "img");
  line.setAttribute(
    "aria-label",
    n === 0 ? "No focus this day" : `${n} ${n === 1 ? "session" : "sessions"} through the day`,
  );
  const track = el("div", "tl-track");
  for (let h = 0; h <= 24; h += 3) {
    const tick = el("span", "tl-tick");
    tick.style.left = `${(h / 24) * 100}%`;
    track.append(tick);
  }
  for (const s of v.sessions) {
    const block = el("span", "tl-block");
    block.style.left = `${(s.fromSecs / 86400) * 100}%`;
    block.style.width = `${((s.toSecs - s.fromSecs) / 86400) * 100}%`;
    track.append(block);
  }
  const labels = el("div", "tl-labels");
  labels.setAttribute("aria-hidden", "true");
  for (let h = 0; h <= 24; h += 3) {
    const lab = el("span", "", `${String(h).padStart(2, "0")}:00`);
    lab.style.left = `${(h / 24) * 100}%`;
    labels.append(lab);
  }
  line.append(track, labels);
  card.append(line);

  if (n === 0) {
    card.append(el("p", "stats-empty", "No focus this day."));
  } else {
    const list = el("ul", "sessions");
    for (const s of v.sessions) {
      const secs = s.toSecs - s.fromSecs;
      const len = secs < 60 ? "<1 min" : duration(secs);
      list.append(el("li", "", `${clockOfDay(s.fromSecs)} – ${clockOfDay(s.toSecs)} · ${len}`));
    }
    card.append(list);
  }
  return card;
}

/* ---------- patterns ---------- */

const NO_PATTERNS = "Patterns appear after a week of focus";

function patternCard(title: string): HTMLElement {
  const card = el("section", "stats-card pattern");
  card.append(el("h2", "pattern-title", title));
  return card;
}

function busiestDays(p: Patterns | null): HTMLElement {
  const card = patternCard("Busiest days");
  if (!p) {
    card.append(el("p", "stats-muted", NO_PATTERNS));
    return card;
  }
  const max = Math.max(...p.weekdayAvgSecs);
  const top = max > 0 ? p.weekdayAvgSecs.indexOf(max) : -1;
  const bars = el("div", "mini-bars");
  bars.setAttribute("aria-hidden", "true");
  p.weekdayAvgSecs.forEach((secs, i) => {
    const col = el("span", i === top ? "mini-col top" : "mini-col");
    const bar = el("span", secs >= 60 ? "mini-bar" : "mini-bar zero");
    if (secs >= 60) bar.style.height = `${Math.max(4, (secs / max) * 100)}%`;
    const plot = el("span", "mini-plot");
    plot.append(bar);
    col.append(plot, el("span", "mini-day", INITIALS[i]));
    bars.append(col);
  });
  card.append(bars);
  card.append(
    el(
      "p",
      "pattern-text",
      top < 0 ? "No focus in the last 4 weeks" : `${WEEKDAYS[top]} on average: ${duration(max)}`,
    ),
  );
  return card;
}

function bestTime(p: Patterns | null): HTMLElement {
  const card = patternCard("Best time");
  if (!p) {
    card.append(el("p", "stats-muted", NO_PATTERNS));
    return card;
  }
  const text =
    p.bestStartHour === null
      ? "No focus in the last 4 weeks"
      : `Most focus: ${clockOfDay(p.bestStartHour * 3600)} – ${clockOfDay((p.bestStartHour + 2) * 3600)}`;
  const max = Math.max(0, ...p.hourSecs.flat());
  const wrap = el("div", "heat");
  const rows = el("div", "heat-rows");
  rows.setAttribute("aria-hidden", "true");
  INITIALS.forEach((d) => rows.append(el("span", "", d)));
  const grid = el("div", "heat-grid");
  grid.setAttribute("role", "img");
  grid.setAttribute("aria-label", text);
  for (const row of p.hourSecs) {
    for (const secs of row) {
      const cell = el("span", secs > 0 ? "heat-cell on" : "heat-cell");
      if (secs > 0 && max > 0) cell.style.opacity = String(Math.max(0.15, secs / max));
      grid.append(cell);
    }
  }
  const hours = el("div", "heat-hours");
  hours.setAttribute("aria-hidden", "true");
  for (const h of [0, 6, 12, 18, 24]) {
    const lab = el("span", "", String(h));
    lab.style.left = `${(h / 24) * 100}%`;
    hours.append(lab);
  }
  wrap.append(rows, grid, el("span"), hours);
  card.append(wrap, el("p", "pattern-text", text));
  return card;
}

/* ---------- render ---------- */

function render() {
  const main = el("main", "stats");
  main.append(topBar());
  const body = el("div", fade ? "stats-body fade" : "stats-body");
  fade = false;
  if (error && !view) {
    body.append(el("p", "stats-empty", error));
  } else if (view) {
    body.append(view.span === "week" ? weekView(view) : dayView(view));
    const patterns = el("div", "patterns");
    patterns.append(busiestDays(view.patterns), bestTime(view.patterns));
    body.append(patterns);
  }
  main.append(body);
  // Keep keyboard focus on the same control across re-renders.
  const focused = document.activeElement as HTMLElement | null;
  const key = focused?.getAttribute("aria-label") ?? focused?.textContent ?? null;
  root.replaceChildren(main);
  if (focused && focused !== document.body && key) {
    const again = [...root.querySelectorAll<HTMLElement>("button")].find(
      (b) => (b.getAttribute("aria-label") ?? b.textContent) === key && !b.hasAttribute("disabled"),
    );
    again?.focus();
  }
}

/* ---------- input ---------- */

window.addEventListener("keydown", (e) => {
  if (e.metaKey && !e.altKey && !e.ctrlKey && e.key.toLowerCase() === "w") {
    e.preventDefault();
    void closeStats();
    return;
  }
  if (e.metaKey || e.altKey || e.ctrlKey || e.shiftKey) return;
  if (e.key === "ArrowLeft") {
    e.preventDefault();
    step(-1);
  } else if (e.key === "ArrowRight") {
    e.preventDefault();
    step(1);
  }
});

// Two-finger horizontal swipe: one step per gesture.
let wheelSum = 0;
let wheelLocked = false;
let wheelQuiet: number | undefined;
window.addEventListener(
  "wheel",
  (e) => {
    window.clearTimeout(wheelQuiet);
    wheelQuiet = window.setTimeout(() => {
      wheelLocked = false;
      wheelSum = 0;
    }, 400);
    if (wheelLocked) return;
    wheelSum += e.deltaX;
    if (Math.abs(wheelSum) >= 60) {
      step(wheelSum > 0 ? 1 : -1);
      wheelLocked = true;
      wheelSum = 0;
    }
  },
  { passive: true },
);

// Rust emits this each time it shows the window; a date opens Day view on it.
void listen<string | null>("stats-open", (e) => {
  if (e.payload) {
    state.span = "day";
    state.anchor = e.payload;
  }
  void load(true);
});

window.addEventListener("focus", () => void load());
window.setInterval(() => {
  if (document.visibilityState === "visible") void load();
}, 60_000);

render();
void load();
