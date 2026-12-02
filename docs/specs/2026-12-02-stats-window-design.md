# Heron Statistics window: design

Status: draft for Aleksandr's approval, 2026-12-02.

## Why
Today the panel shows only today's total in words. The seven week bars carry a native
`title` tooltip that appears after about a second, so in practice nobody sees it. Aleksandr wants
to see how many hours went into every day, to move between weeks and days, and to learn his
patterns: which days and which hours he focuses most. He also wants a place where the
app's statistics can grow into proper dashboards later.

## Goals
- The panel shows hours for each day of the week at a glance, not only today.
- A separate **Statistics** window, opened from a button placed right next to Settings in
  the panel footer: two buttons in a row.
- Week and Day views with back/forward navigation, plus two "patterns" cards: busiest
  weekdays and best time of day.

## Non-goals (for now)
- Month view or calendar heat map. Patterns over all time. Export, goals history, per-app stats.
- Any new data collection. Everything comes from `sessions.json`: each session already has
  `started_at` and `ended_at`, so all history since install is available.

## Anti-goals
- **No hover text.** Hovering shows no tooltip, popover or wordy label like "Wed 25 Nov · …" in
  the panel or the window. Numbers that matter are printed on the chart. Hover may only
  tint the bar.
- No dense dashboard. Every element must say something true in one look, in the
  native-Mac design code (neutral grays, one accent that follows the system).

## Panel changes
- Above each of the 7 week bars, a small tabular label shows that day's focus: `1.5h`, `40m`,
  or nothing for zero. Today's label uses `--fg` at weight 600, the others `--muted`. The goal
  line stays as is.
- Remove the delayed `title` tooltips on the bars and initials. Keep the `aria-label`, which
  carries the full text for VoiceOver.
- Clicking a bar opens the Statistics window on that day in Day view.
- Footer, right side: **Statistics** button, then the **Settings** gear. Same size and style
  as the gear. The icon is a line trend on x/y axes, in the spirit of SF Symbol
  `chart.line.uptrend.xyaxis`, drawn as a 24×24 stroke SVG like `GEAR`. Option A from the
  mockups. `aria-label` "Statistics".

## Statistics window
- New Tauri window `stats` (`stats.html` + `src/stats.ts`), created hidden like `settings`
  and shown with show + focus. Title "Heron Statistics". About 560×640, not resizable, not
  minimizable or maximizable, the same chrome as Settings. Opening it while it is open only
  focuses it and switches to the requested day or week.
- Top bar: segmented control **Day | Week** (Week is the default), then ‹ and › buttons and
  the period title: "23 – 29 Nov" for a week, "Wed 25 Nov" for a day. › is disabled on the
  current period. Navigation:
  - arrow keys ← →;
  - horizontal two-finger trackpad swipe (wheel `deltaX` with a threshold, one step per
    gesture);
  - ⌘W closes the window.
- Weeks start on Monday. That is the builder's call to confirm; locale-aware is a later option.

### Week view
- Headline: total focus for the week ("14 h 20 min"), then muted: average per day for the days
  elapsed so far, and the change against the previous week (↑/↓ n%). The change is hidden
  when the previous week is zero.
- A line "Goal met n of 7 days" appears only when a daily goal is set.
- A chart of 7 bars:
  - the value is printed above each bar;
  - weekday initials sit below;
  - the dashed goal line is labeled "Goal 3 h";
  - today's bar uses the accent, other bars use the track gray.
- Clicking a bar switches to Day view for that day.

### Day view
- Headline: the day's total and the number of sessions.
- A 24-hour timeline from 00:00 to 24:00, with hour ticks every 3 h:
  - every session that overlaps the day is drawn as an accent block from start to end;
  - a session crossing midnight is clipped to the day;
  - the running session is drawn up to now.
- Below the timeline, a plain list of sessions: "10:05 – 10:55 · 50 min". Countdown and
  stopwatch sessions look the same.

### Patterns
Two cards under the main card, always computed over the **last 4 weeks** (28 days ending
today), whatever period the view shows.
- **Busiest days:** average focus per weekday (Mon–Sun) as 7 small bars. The top weekday uses
  the accent. A line below reads "Tuesday on average: 2 h 50 min".
- **Best time:** a 7×24 grid (weekday × hour). Cell intensity is the focus minutes in that slot
  over the 4 weeks, drawn as an accent at varying opacity, with empty slots in neutral gray. A
  line below names the best 2-hour window: "Most focus: 10:00 – 12:00".
- If there is less than one week of history, both cards show a short muted line instead:
  "Patterns appear after a week of focus".

## Data and backend
- One new command, `get_stats(anchor: NaiveDate, span: "day" | "week")`. It returns
  everything the window needs in one payload, computed in Rust from `Stats` plus the running
  session:
  - the period's day totals;
  - for Day view, the session intervals;
  - the previous week's total;
  - goal-met count;
  - the weekday averages and the 7×24 minute matrix for the last 28 days.
- Reuse the existing overlap logic (`focus_between`, `local_midnight`): sessions are split at
  midnight and DST is handled the same way as `week_totals`.
- Unit tests cover:
  - a week across a month boundary;
  - sessions across midnight in the hour matrix;
  - a running session;
  - empty history;
  - a DST day.
- The window refreshes on show and once a minute while visible, so a running session moves.

## Constraints
- Native-Mac design code: tokens in `src/style.css`, accent via `src/accent.ts`
  (`followSystemAccent()` in the new entry). Contrast is ≥4.5:1 for text; numbers use
  tabular-nums.
- Keyboard and VoiceOver:
  - each bar is a button with an aria-label ("Wednesday 25 November, 1 hour 10 minutes");
  - the grid has a text summary.
- No new dependencies. Charts are plain DOM/SVG, like the panel.
- Respect `prefers-reduced-motion`. Avoid animated transitions between periods beyond a
  short fade.

## Approaches considered
1. **Separate window (chosen by Aleksandr).** Room for the week, the day and the patterns. The
   panel stays small and fast.
2. Inside the panel (swipe the bars, expand a day): everything is in one place, but 280 px is
   too tight for patterns and comparisons.

## Decisions from the builder check
These are my calls (Claude). Aleksandr can override any of them.
- **Two kinds of week.** The panel keeps its rolling last 7 days, with today rightmost, as now.
  The window's Week view is the calendar week Mon–Sun. Clicking a panel bar opens Day view on that
  date; ‹ › then move through days, and switching to Week shows that date's calendar week.
- **Goal met n of 7** is counted against the current daily goal. Goal history isn't stored.
- **Average per day:**
  - for the current week, the total divided by the days elapsed, including today;
  - for past weeks, divided by 7.
  - Days before the first session still count as zero days.
- **Change vs last week** compares like with like: the previous week is cut at the same weekday and
  time as now. For past weeks the comparison is full week vs full week.
- **Patterns:**
  - Window: the 28 local days ending with today.
  - "Less than a week of history" means the first-ever session started less than 7 days ago.
  - The weekday average divides by the number of times that weekday occurs in the window, which
    is 4.
  - Best time is a sliding 2-hour window on whole hours, summed over all days. On a tie the
    earlier window wins.
- **Today comes from Rust.** `get_stats` returns `today`. The frontend holds the anchor and
  disables › when the period contains `today`; it re-asks on the minute refresh, so midnight
  rollover is handled.
- **Lifecycle:** like `settings`, the close button and ⌘W hide the stats window; it is not
  destroyed. Settings-only logic (onboarding, shortcut pause) doesn't apply.
- **Panel height** may grow by the height of the value labels, about 14 px, so 268 → ~282. No other
  panel layout changes.

## Left to the builder
- Exact pixel layout, spacing, and how the 7×24 grid is drawn: SVG or CSS grid.
- Swipe threshold tuning; how the clicked day is handed to the window (event vs command arg).
- File split between `stats.rs` (aggregation) and `commands.rs` (command).
