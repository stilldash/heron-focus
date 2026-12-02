import "./style.css";
import { followSystemAccent } from "./accent";
import { listen } from "@tauri-apps/api/event";
import { closeStats, getStats, type Patterns, type Span, type StatsView } from "./api";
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
  if (animate) announce();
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

/* ---------- shell: built once, updated in place ---------- */

const main = el("main", "stats");
const segButtons = (["day", "week"] as const).map((span) => {
  const b = button(span === "day" ? "Day" : "Week", "seg", () => show(span));
  b.dataset.key = `seg-${span}`;
  return { span, b };
});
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
  const seg = el("div", "segmented");
  seg.setAttribute("role", "group");
  seg.setAttribute("aria-label", "Period");
  seg.append(...segButtons.map((x) => x.b));
  const nav = el("div", "period-nav");
  nav.append(prevBtn, nextBtn, titleEl);
  bar.append(seg, nav);
  main.append(bar, live, body);
  root.replaceChildren(main);
}

function periodTitle(): string {
  const start = periodStart(state.span, state.anchor);
  return state.span === "week" ? weekTitle(start) : dayTitle(start);
}

function updateTopBar() {
  for (const { span, b } of segButtons) {
    b.classList.toggle("on", state.span === span);
    b.setAttribute("aria-pressed", String(state.span === span));
  }
  const week = state.span === "week";
  prevBtn.setAttribute("aria-label", week ? "Previous week" : "Previous day");
  nextBtn.setAttribute("aria-label", week ? "Next week" : "Next day");
  const wasFocused = document.activeElement === nextBtn;
  nextBtn.disabled = atLatest();
  if (wasFocused && nextBtn.disabled) prevBtn.focus();
  titleEl.textContent = periodTitle();
}

function announce() {
  const v = view;
  const total = v ? `, ${spokenDuration(v.totalSecs)}` : "";
  live.textContent = `${state.span === "week" ? "Week of" : ""} ${periodTitle()}${total}`.trim();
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
    col.dataset.key = `bar-${d.date}`;
    col.setAttribute("aria-label", `${longDay(d.date)}, ${spokenDuration(d.secs)}`);
    col.addEventListener("click", () => {
      show("day", d.date);
      // The bar is replaced by the re-render; keep keyboard focus in the toolbar.
      segButtons[0].b.focus();
    });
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
  // Blocks sit at wall-clock positions, like the 00:00…24:00 labels.
  const rows = v.sessions.map((s) => wallClockRange(v.start, s.fromSecs, s.toSecs));
  for (const r of rows) {
    const block = el("span", "tl-block");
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

  if (n === 0) {
    card.append(el("p", "stats-empty", "No focus this day."));
  } else {
    const list = el("ul", "sessions");
    for (const r of rows) {
      const len = r.minutes < 1 ? "<1 min" : duration(r.minutes * 60);
      list.append(el("li", "", `${r.from} – ${r.to} · ${len}`));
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

/** Period shown by the last render; scroll is kept while it stays the same. */
let renderedPeriod = "";

function render() {
  updateTopBar();
  const period = `${state.span}:${periodStart(state.span, state.anchor)}`;
  const samePeriod = period === renderedPeriod;
  renderedPeriod = period;
  const active = document.activeElement as HTMLElement | null;
  const focusKey = active && body.contains(active) ? active.dataset.key : undefined;
  const mainScroll = main.scrollTop;

  const content: HTMLElement[] = [];
  if (error && !view) {
    content.push(el("p", "stats-empty", error));
  } else if (view) {
    content.push(view.span === "week" ? weekView(view) : dayView(view));
    const patterns = el("div", "patterns");
    patterns.append(busiestDays(view.patterns), bestTime(view.patterns));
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

// Rust emits this each time it shows the window; a date opens Day view on it.
void listen<string | null>("stats-open", (e) => {
  if (e.payload) {
    state.span = "day";
    state.anchor = e.payload;
  } else {
    state.span = "week";
    state.anchor = localToday();
  }
  void load(true);
});

window.addEventListener("focus", () => void load());
window.setInterval(() => {
  if (document.visibilityState === "visible") void load();
}, 60_000);

render();
void load();
