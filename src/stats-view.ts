// The Statistics view: its own window on macOS (stats.ts), a tab of the one
// Heron window on Windows and Linux (main.ts).
import { getStats, type Patterns, type StatsView } from "./api";
import {
  addDays,
  clockOfDay,
  dayTitle,
  wallClockRange,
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

const INITIALS = ["M", "T", "W", "T", "F", "S", "S"];

/** The selected day; the window shows its week and, under it, the day. */
const state: { selected: string; today: string } = {
  selected: localToday(),
  today: localToday(),
};
let week: StatsView | null = null;
let day: StatsView | null = null;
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

function atLatest(): boolean {
  return mondayOf(state.selected) >= mondayOf(state.today);
}

async function load(animate = false) {
  const mine = ++seq;
  if (animate) fade = true;
  try {
    const [w, d] = await Promise.all([
      getStats(state.selected, "week"),
      getStats(state.selected, "day"),
    ]);
    if (mine !== seq) return;
    week = w;
    day = d;
    error = "";
    state.today = w.today;
    if (state.selected > w.today) state.selected = w.today;
  } catch (e) {
    if (mine !== seq) return;
    error = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
  }
  render();
  if (animate) announce();
}

/** A week back or forward; the same weekday stays selected. */
function step(dir: -1 | 1) {
  if (dir === 1 && atLatest()) return;
  const next = addDays(state.selected, 7 * dir);
  state.selected = next > state.today ? state.today : next;
  void load(true);
}

/** Select a day of the shown week. */
function select(date: string) {
  if (date === state.selected || date > state.today) return;
  state.selected = date;
  void load();
}

/* ---------- shell: built once, updated in place ---------- */

const main = el("main", "stats");
const prevBtn = button("‹", "nav", () => step(-1));
prevBtn.dataset.key = "prev";
const nextBtn = button("›", "nav", () => step(1));
nextBtn.dataset.key = "next";
const titleEl = el("h1", "period");
/** Persistent live region: announces the new period on navigation only. */
const live = el("div", "visually-hidden");
live.setAttribute("aria-live", "polite");
live.setAttribute("aria-atomic", "true");
const body = el("div", "stats-body");
{
  const bar = el("header", "stats-top");
  const nav = el("div", "period-nav");
  nav.append(prevBtn, nextBtn, titleEl);
  bar.append(nav);
  main.append(bar, live, body);
}

/** Whether the view is on screen: always in its own window, only on its tab
 * in the tabbed one. Keys, swipes and the minute refresh act only then. */
let onScreen: () => boolean = () => true;

/** Put the view into `root` and load it. */
export function mountStats(root: HTMLElement, visible: () => boolean = () => true) {
  onScreen = visible;
  root.replaceChildren(main);
  render();
  void load();
}

/** Shown again: select `date` (a "YYYY-MM-DD" day), or today. */
export function showStatsDay(date: string | null) {
  state.selected = date ?? localToday();
  void load(true);
}

/** Refresh in place, e.g. when its tab is selected. */
export function refreshStats() {
  void load();
}

function periodTitle(): string {
  return weekTitle(mondayOf(state.selected));
}

function updateTopBar() {
  prevBtn.setAttribute("aria-label", "Previous week");
  nextBtn.setAttribute("aria-label", "Next week");
  const wasFocused = document.activeElement === nextBtn;
  nextBtn.disabled = atLatest();
  if (wasFocused && nextBtn.disabled) prevBtn.focus();
  titleEl.textContent = periodTitle();
}

function announce() {
  const total = week ? `, ${spokenDuration(week.totalSecs)}` : "";
  live.textContent = `Week of ${periodTitle()}${total}`;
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
    const isSel = d.date === state.selected;
    const future = d.date > v.today;
    const col = el("button", isSel ? "wk-col sel" : "wk-col");
    col.type = "button";
    col.disabled = future;
    col.dataset.key = `bar-${d.date}`;
    col.setAttribute("aria-label", `${longDay(d.date)}, ${spokenDuration(d.secs)}`);
    col.setAttribute("aria-pressed", String(isSel));
    col.addEventListener("click", () => select(d.date));
    const val = el("span", "wk-val", shortHours(d.secs));
    val.setAttribute("aria-hidden", "true");
    const bar = el("span", d.secs >= 60 ? "wk-bar" : "wk-bar zero");
    if (d.secs >= 60) bar.style.height = `${Math.max(2, (d.secs / max) * 100)}%`;
    bar.append(val);
    col.append(bar);
    plot.append(col);
    initials.append(el("span", isSel ? "sel" : "", INITIALS[weekdayIndex(d.date)]));
  }
  chart.append(plot, initials);
  card.append(chart);
  return card;
}

/* ---------- day ---------- */

function dayView(v: StatsView): HTMLElement {
  const card = el("section", "stats-card");
  const n = v.sessions.length;
  const head = el("p", "day-head");
  head.append(el("span", "day-name", dayTitle(v.start)));
  const extras = n === 0 ? [] : [duration(v.totalSecs), `${n} ${n === 1 ? "session" : "sessions"}`];
  for (const x of extras) head.append(el("span", "extra", ` · ${x}`));
  card.append(head);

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
  // Blocks sit at wall-clock positions, like the 00:00…24:00 labels.
  const rows = v.sessions.map((s) => wallClockRange(v.start, s.fromSecs, s.toSecs));
  for (const r of rows) {
    const block = el("span", "tl-block");
    const len = r.minutes < 1 ? "<1 min" : duration(r.minutes * 60);
    block.title = `${r.from} – ${r.to} · ${len}`;
    block.style.left = `${(r.fromMinute / 1440) * 100}%`;
    block.style.width = `${(Math.max(0, r.toMinute - r.fromMinute) / 1440) * 100}%`;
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

  if (n === 0) card.append(el("p", "stats-empty", "No focus this day."));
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

/** Period shown by the last render; scroll is kept while it stays the same. */
let renderedPeriod = "";

function render() {
  updateTopBar();
  const period = mondayOf(state.selected);
  const samePeriod = period === renderedPeriod;
  renderedPeriod = period;
  const active = document.activeElement as HTMLElement | null;
  const focusKey = active && body.contains(active) ? active.dataset.key : undefined;
  const mainScroll = main.scrollTop;

  const content: HTMLElement[] = [];
  if (error && !week) {
    content.push(el("p", "stats-empty", error));
  } else if (week && day) {
    content.push(weekView(week), dayView(day));
    const patterns = el("div", "patterns");
    patterns.append(busiestDays(week.patterns), bestTime(week.patterns));
    content.push(patterns);
  }
  body.replaceChildren(...content);
  if (fade) {
    body.classList.remove("fade");
    void body.offsetWidth; // restart the animation
    body.classList.add("fade");
  }
  fade = false;

  main.scrollTop = samePeriod ? mainScroll : 0;
  if (focusKey) {
    const again = body.querySelector<HTMLElement>(`[data-key="${focusKey}"]`);
    if (again && !again.hasAttribute("disabled")) again.focus();
  }
}

/* ---------- input ---------- */

window.addEventListener("keydown", (e) => {
  if (!onScreen() || e.defaultPrevented) return;
  // Arrows on the tab bar move between tabs, not weeks.
  if (e.target instanceof Element && e.target.closest('[role="tablist"]')) return;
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
    if (wheelLocked || !onScreen()) return;
    // Only horizontal swipes: a vertical scroll never flips the period.
    if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
    wheelSum += e.deltaX;
    if (Math.abs(wheelSum) >= 60) {
      step(wheelSum > 0 ? 1 : -1);
      wheelLocked = true;
      wheelSum = 0;
    }
  },
  { passive: true },
);

window.addEventListener("focus", () => {
  if (onScreen()) void load();
});
window.setInterval(() => {
  if (document.visibilityState === "visible" && onScreen()) void load();
}, 60_000);
