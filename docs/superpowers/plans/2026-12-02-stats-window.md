# Heron Statistics Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a Statistics window (Week/Day views plus 4-week patterns) and per-day hour labels and a Statistics button in the panel.

**Architecture:**
- Aggregation is pure Rust in `stats.rs`, producing one `StatsView`; it is unit-tested with in-memory sessions.
- The command `get_stats`, a hidden `stats` window, and `open_stats` / `close_stats` follow the settings window pattern.
- The frontend is a new Vite entry, `stats.html` + `src/stats.ts`, drawn with plain DOM/SVG in the native-Mac tokens.

**Tech Stack:** Tauri 2, Rust (chrono, serde), TypeScript + Vite, no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-02-stats-window-design.md`

## Global Constraints
- No hover text anywhere:
  - no `title` tooltips or hover popovers on bars, days or grid cells;
  - hover may only tint a bar;
  - `aria-label` stays.
- Weeks are calendar Mon–Sun in the window. The panel stays a rolling 7 days, with today rightmost.
- Patterns are always the 28 local days ending today. They are shown only when the first-ever session started ≥ 7 days ago; otherwise show "Patterns appear after a week of focus".
- Goal met is counted against the current `daily_goal_minutes`, and only when that is > 0.
- Average per day:
  - current week: total ÷ days elapsed, including today;
  - past week: total ÷ 7.
- Change vs last week:
  - current week: the previous week is cut at the same weekday and time;
  - past week: full week vs full week;
  - hidden when the previous total is 0.
- Best time: a sliding 2-hour window on whole hours (start 0..=22), summed over all days. On a tie the earlier window wins. Shown as `HH:00 – HH+2:00`.
- Sessions crossing midnight are split at local midnight. A running session counts up to `now`. Reuse `local_midnight` and the overlap logic from `focus_between`.
- Stats window:
  - 560×640, title "Heron Statistics";
  - not resizable, minimizable or maximizable; hidden at start;
  - the close button and ⌘W hide it rather than destroy it.
- Panel:
  - height 268 → 282;
  - value label above each bar: `""` for < 1 min, `"40m"` under 1 h, `"1.5h"` otherwise (one decimal, a trailing `.0` dropped: `"2h"`).
- Design code: use the tokens in `src/style.css` and call `followSystemAccent()` in the new entry. Text contrast must be ≥ 4.5:1; numbers use `tabular-nums`.
- Under `prefers-reduced-motion`, period changes switch instantly. Otherwise they fade for ≤ 150 ms.
- Work on branch `feature/stats-window`, cut from `design/native-mac`, which is needed for the tokens and `accent.ts`. Rebase it onto `main` once PR #15 merges.
- Commits use `brskn.lx@gmail.com` and end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never push without Aleksandr's "го".

## Review Focus
1. **DST day.** A 23 h or 25 h local day must not panic or double-count. Test: `stats_view_dst_day_does_not_panic` in Task 1. The machine TZ may not have DST, so assert only that it runs and totals equal the sum of the overlaps.
2. **Empty history.** The window must render zeros and the "Patterns appear…" text, with no `NaN` or division by zero. Test: `stats_view_empty_history` in Task 1.
3. **Anchor in the future, or far in the past (years ago).** The command must clamp a future anchor to today, and a past anchor must return zeros. Test: `stats_view_future_anchor_clamps_to_today` in Task 1.
4. **Window opened across midnight.** The minute refresh must move "today" forward and re-enable ›. This lives in Task 3 (refresh re-requests and uses `today` from the payload) and is checked manually in Task 5.
5. **Long session spanning several hours across midnight.** It must land in the right hour cells on both days. Test: `hour_matrix_splits_across_midnight` in Task 1.

---

### Task 1: Aggregation in `stats.rs`

**Files:**
- Modify: `src-tauri/src/stats.rs` (new types, plus `impl Stats` methods and tests in the existing `mod tests`)

**Interfaces:**
- Produces (all `#[derive(Debug, Clone, PartialEq, Serialize)]`, `#[serde(rename_all = "camelCase")]`):
  - `#[derive(Deserialize, Copy)] #[serde(rename_all = "lowercase")] pub enum Span { Day, Week }`
  - `pub struct DayStat { pub date: NaiveDate, pub secs: u64 }`
  - `pub struct Interval { pub from_secs: u32, pub to_secs: u32 }`: offsets from that day's local midnight, clipped to the day.
  - `pub struct Patterns { pub weekday_avg_secs: [u64; 7], pub hour_secs: [[u64; 24]; 7], pub best_start_hour: Option<u32> }`: index 0 = Monday; `best_start_hour` is `None` when all are zero.
  - `pub struct StatsView { pub today: NaiveDate, pub span: Span, pub start: NaiveDate, pub days: Vec<DayStat>, pub total_secs: u64, pub prev_total_secs: Option<u64>, pub average_secs: Option<u64>, pub goal_minutes: u32, pub goal_met_days: u32, pub sessions: Vec<Interval>, pub patterns: Option<Patterns> }`
    - `days`: 7 entries for Week (Mon..Sun), 1 for Day.
    - `prev_total_secs` and `average_secs` are `Some` only for Week.
    - `sessions` is filled only for Day.
  - `impl Stats { pub fn view(&self, anchor: NaiveDate, span: Span, now: DateTime<Local>, running: Option<&Running>, goal_minutes: u32) -> StatsView }`. An `anchor` after `now`'s date is clamped to today. A Week anchor is moved to its Monday.

- [ ] **Step 1: Write the failing tests** in `stats.rs` `mod tests`. Use the existing `at`, `sess`, `running`, `mem` helpers and a fixed `now`, a Wednesday. Pick a date whose weekday you assert.
  - `stats_view_week_starts_monday`: anchor = that Wednesday → `start` is the Monday, `days.len() == 7`, `days[0].date` is Monday.
  - `stats_view_week_totals_and_average`: sessions of 60 min Mon and 30 min Wed, `now` = Wed 12:00 → `total_secs == 5400`, `average_secs == Some(1800)` (3 elapsed days).
  - `stats_view_past_week_average_divides_by_7`: a past week with 70 min total → `average_secs == Some(600)`.
  - `stats_view_prev_week_like_for_like`: previous week has 60 min Mon and 60 min Thu, `now` = Wed → `prev_total_secs == Some(3600)`.
  - `stats_view_goal_met_days`: goal 30, days with 45/10/30 min → `goal_met_days == 2`; goal 0 → `0`.
  - `stats_view_day_sessions_clipped`: a session 23:00 prev day → 01:00 anchor day, plus a running one from 10:00 with `now` 10:30 → `sessions == [Interval{from_secs:0,to_secs:3600}, Interval{from_secs:36000,to_secs:37800}]`, `total_secs == 5400`.
  - `stats_view_empty_history`: no sessions → `total_secs == 0`, `average_secs == Some(0)`, `patterns == None`.
  - `stats_view_future_anchor_clamps_to_today`: anchor = today + 30 days, span Day → `start == today`.
  - `patterns_need_a_week_of_history`: first session 6 days ago → `None`; 7 days ago → `Some`.
  - `patterns_weekday_average_divides_by_4`: 120 min on one Tuesday in the window → `weekday_avg_secs[1] == 1800`.
  - `hour_matrix_splits_across_midnight`: session Mon 23:30 → Tue 01:15 → `hour_secs[0][23] == 1800`, `hour_secs[1][0] == 3600`, `hour_secs[1][1] == 900`.
  - `best_window_slides_and_prefers_earlier`:
    - 60 min at 10:00 and 60 min at 11:00 → `Some(10)`;
    - equal totals at 9–11 and 14–16 → `Some(9)`;
    - no focus → `None`.
  - `stats_view_dst_day_does_not_panic`: anchor = the last Sunday of March and of October (Day span), with a session over 01:00–04:00 → returns; `total_secs` equals the sum of `days[0]`.
- [ ] **Step 2: Run tests and see them fail.** Run `cd src-tauri && cargo test stats::` and expect compile errors (`Span`, `view` not found).
- [ ] **Step 3: Implement the types and `Stats::view`.**
  - Day bounds come from `local_midnight(day)` and `local_midnight(day.succ)`, each `min(now)`.
  - Per-day secs come from `focus_between`.
  - For intervals and the hour matrix, iterate over finished sessions plus the running one (`started_at..now`), clip to each day or hour. Hour bounds are `midnight + h hours`, computed with `Local.from_local_datetime(...).earliest()`. Skip hours that don't exist.
  - The history check uses the earliest `started_at` among sessions and the running one.
- [ ] **Step 4: Run tests and see them pass.** Run `cargo test` and expect all tests to pass (95 existing + new), then `cargo clippy -- -D warnings` and `cargo fmt --check`.
- [ ] **Step 5: Commit** with `git commit -m "stats: aggregate week, day and 4-week patterns"`.

### Task 2: Command, window and lifecycle

**Files:**
- Modify: `src-tauri/src/commands.rs`, `src-tauri/src/runtime.rs`, `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`

**Interfaces:**
- Consumes: `Stats::view`, `Span`, `StatsView` (Task 1).
- Produces:
  - `#[tauri::command] pub fn get_stats(state: State<'_, AppState>, anchor: NaiveDate, span: Span) -> Res<StatsView>`: same locking as `payload_now`, goal from settings, `now = Local::now()`.
  - `pub fn show_stats(app: &AppHandle, date: Option<NaiveDate>) -> Res<()>`: show, focus, then `emit_to("stats", "stats-open", date)`.
  - `#[tauri::command] pub fn open_stats(app: AppHandle, date: Option<NaiveDate>) -> Res<()>`
  - `#[tauri::command] pub fn close_stats(app: AppHandle) -> Res<()>`: hides the `stats` window.
  - `runtime::DayTotal` gets `pub date: NaiveDate` (serialized `"YYYY-MM-DD"`), filled in `week_days`.

- [ ] **Step 1: Write the failing test.** In `runtime.rs` tests, extend `payload_carries_week_goal_and_presets` (or add `week_days_carry_dates`): `p.week.last().unwrap().date == now.date_naive()` and `p.week[0].date == now.date_naive() - 6 days`.
- [ ] **Step 2: Run** `cargo test runtime::` and expect FAIL (no field `date`).
- [ ] **Step 3: Implement.**
  - Add the `date` field.
  - Add the three commands and register them in `generate_handler!`.
  - In `tauri.conf.json`, add a window: `"label": "stats", "url": "stats.html", "title": "Heron Statistics", "width": 560, "height": 640, "resizable": false, "maximizable": false, "minimizable": false, "visible": false`. Set the panel `"height": 282`.
  - Add `"stats"` to `capabilities/default.json` `windows`.
  - In `lib.rs` `on_window_event`, for label `"stats"` on `CloseRequested`, call `prevent_close()` and `hide()`. Do not call `finish_onboarding`.
- [ ] **Step 4: Run** `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check` and expect a pass.
- [ ] **Step 5: Commit** with `git commit -m "stats: get_stats command and hidden stats window"`.

### Task 3: Statistics window frontend

**Files:**
- Create: `stats.html` (copy the `settings.html` shell, script `/src/stats.ts`), `src/stats.ts`
- Modify: `vite.config.ts` (add `stats` to `rollupOptions.input`), `src/api.ts`, `src/style.css` (a `/* stats window */` section)

**Interfaces:**
- Consumes: commands `get_stats`, `close_stats`; the `stats-open` event (payload `string | null`, ISO date) from Task 2.
- Produces in `api.ts`:
  - TS mirrors of `StatsView`, `DayStat`, `Interval`, `Patterns`, using the camelCase field names from Task 1;
  - `getStats(anchor: string, span: "day" | "week")`, `openStats(date?: string)`, `closeStats()`;
  - `DayTotal` gains `date: string`.

- [ ] **Step 1: Build the view state.** `state = { span: "week", anchor: <today from first payload> }`.
  - On load: `followSystemAccent()`, then fetch `getStats(todayIso, "week")`.
  - On `stats-open`: if a date was given, use `span = "day"` and `anchor = date`; otherwise keep the current view. Refetch.
  - On window `focus`, and every 60 s while `document.visibilityState === "visible"`: refetch, and take `today` from the payload.
- [ ] **Step 2: Render the top bar.**
  - Segmented control `Day | Week`.
  - ‹ and › buttons. › is disabled when the period contains `today`.
  - Period title: `"23 – 29 Nov"` (`"28 Nov – 4 Dec"` across months) or `"Wed 25 Nov"`.
  - Keys: ←/→ move the period; ⌘W calls `closeStats()`.
  - Wheel: accumulate `deltaX`; at |sum| ≥ 60, step once in the direction of the swipe, then ignore wheel events until 400 ms pass with none.
- [ ] **Step 3: Render Week.**
  - Headline: the total as `"14 h 20 min"`, then muted `· 2 h 3 min a day`, then `· ↑ 18% vs last week` (↓ when lower; hidden when `prevTotalSecs` is 0 or null).
  - `Goal met n of 7 days` appears only when `goalMinutes > 0`.
  - 7 bars, each a `<button>` with `aria-label` like "Wednesday 25 November, 1 hour 10 minutes". Above each bar a value label in the panel's short format; below it the weekday initial. Today's bar uses `--accent`; the others use the track gray.
  - Dashed goal line with the text label `Goal 3 h`.
  - Clicking a bar switches to Day with that date.
- [ ] **Step 4: Render Day.**
  - Headline: total plus `· n sessions`.
  - A 24 h timeline: ticks and labels at 0, 3, …, 21, 24; an accent block per `Interval` (`left = fromSecs/86400`).
  - A list of rows `"10:05 – 10:55 · 50 min"`.
- [ ] **Step 5: Render Patterns.** These are two cards that appear in both views.
  - **Busiest days:** 7 small bars; the max weekday uses the accent. Text: `"<Weekday> on average: 2 h 50 min"`.
  - **Best time:** a 7×24 grid. Cell opacity is `secs / max`, painted with `--accent`; empty cells use `--hover`. Text: `"Most focus: 10:00 – 12:00"`. The grid carries an `aria-label` with that same sentence.
  - When `patterns === null`, both cards show `Patterns appear after a week of focus`.
  - No `title` attributes anywhere.
- [ ] **Step 6: Verify.** Run `npm run lint && npm run build` and expect a clean build with a `stats-*.js` chunk in `dist/assets`.
- [ ] **Step 7: Commit** with `git commit -m "stats: statistics window (week, day, patterns)"`.

### Task 4: Panel changes

**Files:**
- Modify: `src/panel.ts` (`weekChart`, `footer`, icon consts), `src/style.css` (`.week`, footer buttons)

**Interfaces:**
- Consumes: `openStats(date?)` and `DayTotal.date` (Tasks 2–3).

- [ ] **Step 1: Change the week chart.**
  - Remove `col.title`, `initial.title` and `line.title`.
  - Add a value label `el("span", "val", shortHours(d.secs))` above each bar, inside the column. Today's label uses `--fg` at weight 600.
  - Each column becomes clickable and calls `run(openStats(d.date))`. Hover tints the bar only.
  - `shortHours(secs: number): string` follows the Global Constraints format.
- [ ] **Step 2: Change the footer.**
  - Add the constant `CHART = '<path d="M4 4v16h16"/><path d="M7 15l4-4 3 3 5-6"/>'`.
  - Add a button `stats` with the same class and size as `gear`: `aria-label` "Statistics", no `title`, and it calls `run(openStats())`.
  - Order: `today`, `stats`, `gear`. Remove `gear.title` as well.
- [ ] **Step 3: Verify.** Run `npm run lint && npm run build` and expect a pass. Check that `grep -n "\.title" src/panel.ts src/stats.ts` prints nothing new for bars, days or icons.
- [ ] **Step 4: Commit** with `git commit -m "panel: daily hour labels and Statistics button"`.

### Task 5: End-to-end check and screenshots

- [ ] **Step 1: Run the full suite.** Run `npm run lint && npm run build && cd src-tauri && cargo fmt --check && cargo clippy -- -D warnings && cargo test` and expect everything to pass.
- [ ] **Step 2: Take screenshots** with the mocked-bridge headless Chrome renderer used for the panel, mocking `get_stats` with a realistic `StatsView`.
  - Panel: light and dark.
  - Stats Week: light and dark.
  - Stats Day: light.
  - Stats with no patterns: light.
  - Confirm visually: nothing overflows the panel at 282 px; no tooltip text appears; the accent follows a purple mock.
- [ ] **Step 3: Check manually in `npm run tauri dev`** (Aleksandr, or Claude if the dev build can run):
  - the bar click opens the right day;
  - ⌘W and the close button hide the window;
  - a two-finger swipe moves one week.
- [ ] **Step 4: Report.** Send the screenshots to Aleksandr. Push or open a PR only after his "го".
