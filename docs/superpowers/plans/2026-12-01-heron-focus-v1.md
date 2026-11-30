# Heron Focus v1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tray app for macOS, Windows and Linux: stopwatch (default) or 25/50 min countdown focus sessions that politely close user-chosen apps while running, with today's total.

**Architecture:** Tauri v2. All logic lives in a Rust core made of pure, unit-tested modules (`format`, `session`, `stats`, `settings`, `blocker`) plus thin per-OS `ProcessControl` adapters. A 300 ms background loop drives session ticks, the blocker sweep and heartbeats, and emits events to three small vanilla-TS webview windows: `panel` (tray popover), `settings`, `toast`.

**Tech Stack:** Rust stable, Tauri 2 (+ plugins `positioner`, `autostart`, `single-instance`, `dialog`), `chrono`, `serde`/`serde_json`, `sysinfo`, `objc2` + `objc2-app-kit` + `objc2-foundation` (macOS), `windows` crate (Windows), `nix` (Linux), `plist`, `tempfile` (tests); Vite + TypeScript (no framework); `@resvg/resvg-js` for icon rasterizing.

**Spec:** `docs/design.md`

## Global Constraints

- Platforms: macOS, Windows, Linux from one codebase; CI builds all three.
- Never force-kill an app. Close = macOS `NSRunningApplication.terminate()`, Windows `WM_CLOSE` to top-level windows, Linux `SIGTERM`. Still running after 2 s → macOS `hide()`, Windows minimize, Linux retry close next sweep.
- Never close Heron Focus itself, the OS shell or system processes, even if listed.
- No network access, no telemetry, no accounts.
- Tray: icon only, no text; running state = icon with small filled dot. macOS: no Dock icon (`ActivationPolicy::Accessory`).
- Default session mode is stopwatch. Countdown presets: 25 and 50 minutes.
- Stop is one click, no confirmation.
- Toast copy: `{App} closed — you're in focus · {N} min in` (stopwatch) / `· {N} min left` (countdown). Auto-dismiss ~2 s. Not a system notification.
- Data: JSON in the OS app-data dir (Tauri `app_data_dir()`): `settings.json`, `sessions.json`, `heartbeat.json`.
- Launch at login: off by default; offered once on first run.
- UI language: English. Product name "Heron Focus"; tray tooltip, menus, Dock/Start entry "Heron".
- Bundle identifier: `com.stilldash.heronfocus`.
- Commits: author `brskn.lx@gmail.com` (global git config), trailer `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Push only when Aleksandr says so.

## Review Focus

1. **Blocked app with unsaved work** (TextEdit with a dirty document): it must end up hidden/minimized, never killed; document intact. → Task 6 test `suppresses_after_grace_without_killing`, Task 7 manual check.
2. **User lists a protected app** (Heron Focus itself, Finder, `explorer.exe`, `gnome-shell`): ignored silently. → Task 6 test `never_touches_protected_ids`.
3. **Laptop sleeps mid-session** (gap between ticks > 5 min): session ends at last tick, not inflated. → Task 3 test `long_gap_ends_session_at_last_tick`.
4. **App with many processes** (Chrome, Electron helpers): all closed, one toast per app per 5 s, not a toast storm. → Task 6 test `one_toast_per_app_per_window`.
5. **Process disappears between list and close** (pid gone / quit on its own): no error, no toast. → Task 6 test `vanished_process_is_not_an_error`.

---

## File structure

```
package.json, tsconfig.json, vite.config.ts
panel.html, settings.html, toast.html          # one webview each
src/panel.ts, src/settings.ts, src/toast.ts, src/api.ts (typed invoke/listen), src/style.css
assets/icon/heron.svg, heron-tray.svg, heron-tray-active.svg
scripts/gen-icons.mjs                          # SVG -> PNGs for tray + 1024 app icon
src-tauri/Cargo.toml, build.rs, tauri.conf.json, capabilities/default.json, icons/
src-tauri/src/main.rs        # calls heron_focus_lib::run()
src-tauri/src/lib.rs         # builder, plugins, setup, command registration
src-tauri/src/format.rs      # durations + copy (pure)
src-tauri/src/session.rs     # session state machine (pure, clock injected)
src-tauri/src/stats.rs       # sessions.json, today total, heartbeat recovery
src-tauri/src/settings.rs    # settings.json
src-tauri/src/blocker/mod.rs # ProcessControl trait, Enforcer (pure logic)
src-tauri/src/blocker/{macos,windows,linux}.rs
src-tauri/src/apps/mod.rs    # candidate app discovery for the picker
src-tauri/src/apps/{macos,windows,linux}.rs
src-tauri/src/runtime.rs     # AppState, 300 ms loop, events
src-tauri/src/commands.rs    # #[tauri::command]s
src-tauri/src/tray.rs        # tray icon, menu, panel positioning
src-tauri/src/toast.rs       # show toast window
.github/workflows/ci.yml, release.yml
```

---

### Task 1: Toolchain, Tauri scaffold, CI

**Files:**
- Create: everything under `src-tauri/` minimal, `package.json`, `vite.config.ts`, `tsconfig.json`, `panel.html`, `src/panel.ts`, `.github/workflows/ci.yml`
- Modify: `.github/dependabot.yml` (add `cargo` at `/src-tauri`, `npm` at `/`)

**Interfaces:**
- Produces: `heron_focus_lib::run()`; npm scripts `dev`, `build`, `tauri`, `lint` (`tsc --noEmit`); windows `panel` (hidden, 280×220, no decorations, always on top, skipTaskbar), `settings` (hidden, 420×520), `toast` (hidden, 360×56, transparent, no decorations, always on top, skipTaskbar, focus false).

- [ ] **Step 1:** Install Rust via Homebrew `rustup` (`brew install rustup && rustup-init -y --profile minimal && rustup component add clippy rustfmt`). Verify `cargo --version`.
- [ ] **Step 2:** Scaffold with `npm create tauri-app@latest` (vanilla-ts, npm) into a temp dir, move into repo keeping existing files; set identifier `com.stilldash.heronfocus`, productName `Heron Focus`. Replace the default window with the three windows above (all `visible: false`).
- [ ] **Step 3:** In `lib.rs` setup: on macOS `app.set_activation_policy(ActivationPolicy::Accessory)`; register `tauri-plugin-single-instance` (second launch → show panel).
- [ ] **Step 4:** `ci.yml`: matrix `macos-latest`, `windows-latest`, `ubuntu-22.04` (apt: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev`); steps: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `npm ci && npm run lint`, `npm run tauri build -- --no-bundle`.
- [ ] **Step 5:** Run locally: `cd src-tauri && cargo test && cargo clippy -- -D warnings` → green; `npm run tauri dev` → process runs, no Dock icon, no window.
- [ ] **Step 6:** Commit `chore: tauri scaffold and CI`.

### Task 2: `format` — durations and copy

**Files:** Create `src-tauri/src/format.rs` (tests in-module).

**Interfaces:**
- Produces: `fn clock(d: Duration) -> String` (`"0:00"`, `"9:05"`, `"1:02:03"`); `fn minutes_label(d: Duration) -> String` (`"less than a min"` for < 60 s, else `"{n} min"` floor, `"1 h 20 min"` ≥ 60 min, `"2 h"` exact); `fn toast_text(app: &str, status: &Running) -> String` (uses `Running` from Task 3; write Task 3 types first if executing out of order); `fn total_label(d: Duration) -> String` = `"Today: " + minutes_label` or `"Today: 0 min"`.

- [ ] **Step 1: Failing tests:** `clock(65s)=="1:05"`, `clock(3723s)=="1:02:03"`; `minutes_label(30s)=="less than a min"`, `(23m59s)=="23 min"`, `(80m)=="1 h 20 min"`, `(120m)=="2 h"`; `toast_text("Calculator", stopwatch elapsed 23m)=="Calculator closed — you're in focus · 23 min in"`; countdown remaining 12m30s → `"… · 12 min left"`; `total_label(0)=="Today: 0 min"`.
- [ ] **Step 2:** `cargo test format` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test format` → PASS.
- [ ] **Step 5:** Commit `feat(format): duration and toast copy`.

### Task 3: `session` — state machine

**Files:** Create `src-tauri/src/session.rs`.

**Interfaces:**
- Produces:
  - `enum Mode { Stopwatch, Countdown { minutes: u32 } }` (serde, tag `"kind"`)
  - `enum EndReason { Stopped, Completed, Interrupted }` (Interrupted = sleep/crash)
  - `struct Session { started_at: DateTime<Local>, ended_at: DateTime<Local>, mode: Mode, end_reason: EndReason }` (serde)
  - `struct Running { mode: Mode, started_at: DateTime<Local>, elapsed: Duration, remaining: Option<Duration> }`
  - `enum Status { Idle, Running(Running) }` (serde, for the frontend)
  - `struct SessionManager` with `new() -> Self`, `start(&mut self, mode: Mode, now) -> Result<(), AlreadyRunning>`, `stop(&mut self, now) -> Option<Session>`, `tick(&mut self, now) -> Option<Session>`, `status(&self, now) -> Status`, `is_running(&self) -> bool`.
- Rules: `tick` completes a countdown when `now >= start + minutes` (ended_at = exact deadline, reason Completed). `tick` with `now - last_tick > 5 min` ends the session at `last_tick` with `Interrupted`. `start`/`stop`/`tick` all update `last_tick`.

- [ ] **Step 1: Failing tests:** `start_then_status_counts_up_from_zero`; `stop_returns_session_with_stopped`; `stop_when_idle_is_none`; `start_twice_errors`; `countdown_completes_exactly_at_deadline` (tick at +25m01s → ended_at == +25m, Completed); `countdown_status_has_remaining`; `long_gap_ends_session_at_last_tick` (ticks at 0, +10 s, then +20 min → ended_at == +10 s, Interrupted); `short_gap_keeps_running` (gap 4 min).
- [ ] **Step 2:** `cargo test session` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test session` → PASS.
- [ ] **Step 5:** Commit `feat(session): stopwatch and countdown state machine`.

### Task 4: `stats` — persistence and today's total

**Files:** Create `src-tauri/src/stats.rs`.

**Interfaces:**
- Consumes: `Session`, `EndReason` (Task 3).
- Produces: `struct Stats { dir: PathBuf, sessions: Vec<Session> }` with `load(dir: &Path) -> Result<Self>` (missing file → empty; corrupt file → renamed to `sessions.json.bak-<unix>` and empty), `append(&mut self, s: Session) -> Result<()>` (atomic write: temp file + rename), `today_total(&self, now, running: Option<&Running>) -> Duration`, `write_heartbeat(dir, started_at, mode, now) -> Result<()>`, `clear_heartbeat(dir)`, `recover(dir) -> Option<Session>` (heartbeat present → Session ended at heartbeat time, Interrupted; deletes heartbeat).
- Rule: today_total sums the overlap of each session (and the running one) with `[local midnight today, now]`.

- [ ] **Step 1: Failing tests** (use `tempfile::TempDir`): `empty_dir_loads_empty`; `append_persists_across_load`; `today_total_counts_running_session`; `session_across_midnight_is_split` (23:50→00:20, now 00:30 → 20 min); `yesterday_not_counted`; `recover_closes_session_at_heartbeat`; `corrupt_file_is_backed_up`.
- [ ] **Step 2:** `cargo test stats` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test stats` → PASS.
- [ ] **Step 5:** Commit `feat(stats): sessions store and today's total`.

### Task 5: `settings`

**Files:** Create `src-tauri/src/settings.rs`.

**Interfaces:**
- Produces: `struct BlockedApp { id: String, name: String }` (id = macOS bundle id, Windows exe name lowercase e.g. `telegram.exe`, Linux executable basename); `struct Settings { blocked: Vec<BlockedApp>, launch_at_login: bool, onboarding_done: bool }` (Default: empty, false, false); `Settings::load(dir) -> Self` (missing/corrupt → default, corrupt backed up), `save(&self, dir) -> Result<()>` (atomic), `set_blocked(&mut self, apps: Vec<BlockedApp>)` (dedupe by id, keep order).

- [ ] **Step 1: Failing tests:** `default_when_missing`; `roundtrip`; `set_blocked_dedupes`; `corrupt_falls_back_to_default`.
- [ ] **Step 2–4:** fail → implement → pass (`cargo test settings`).
- [ ] **Step 5:** Commit `feat(settings): blocklist and prefs`.

### Task 6: `blocker` — enforcement logic

**Files:** Create `src-tauri/src/blocker/mod.rs`.

**Interfaces:**
- Consumes: `BlockedApp` (Task 5).
- Produces:
  - `struct RunningApp { pid: u32, id: String, name: String }`
  - `trait ProcessControl: Send { fn running(&self) -> Vec<RunningApp>; fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError>; fn suppress(&self, app: &RunningApp) -> Result<(), CloseError>; }` — `CloseError::Gone` for vanished processes, `CloseError::Other(String)`.
  - `struct Enforcer<C: ProcessControl>` with `new(control: C) -> Self`, `sweep(&mut self, blocked: &[BlockedApp], now: Instant) -> Vec<Closed>`, `reset(&mut self)` (called on session end).
  - `struct Closed { id: String, name: String }` — one entry means "show a toast".
  - `const GRACE: Duration = 2s`, `const TOAST_WINDOW: Duration = 5s`, `fn is_protected(id: &str) -> bool` covering `com.stilldash.heronfocus`, `com.apple.finder`, `com.apple.dock`, `com.apple.systemuiserver`, `com.apple.loginwindow`, `explorer.exe`, `heron focus.exe`, `heron-focus`, `gnome-shell`, `plasmashell`, `systemd`, `xorg`, `xwayland`.
- Logic: match by `id` (case-insensitive on Windows/Linux, exact on macOS — implement as `eq_ignore_ascii_case` everywhere; bundle ids are lowercase-insensitive in practice). First sight of a pid → `request_quit`, remember `(pid, first_seen)`. Still running after `GRACE` → `suppress` on every sweep. `Gone` → forget silently. Emit `Closed` at most once per app id per `TOAST_WINDOW`.

- [ ] **Step 1: Failing tests** with a `FakeControl` (Rc/RefCell or Arc/Mutex; records calls, scripted process list): `quits_listed_app_already_running`; `quits_app_launched_mid_session`; `ignores_unlisted_apps`; `suppresses_after_grace_without_killing` (pid stays after 2.1 s → `suppress` called, never anything else); `never_touches_protected_ids`; `one_toast_per_app_per_window` (3 pids of same id → one `Closed`; again after 6 s → another); `vanished_process_is_not_an_error`; `reset_forgets_pending`.
- [ ] **Step 2:** `cargo test blocker` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test blocker` → PASS.
- [ ] **Step 5:** Commit `feat(blocker): polite enforcement loop`.

### Task 7: macOS adapters (process control + app discovery)

**Files:** Create `src-tauri/src/blocker/macos.rs`, `src-tauri/src/apps/mod.rs`, `src-tauri/src/apps/macos.rs`; `#[cfg(target_os = "macos")]`.

**Interfaces:**
- Produces: `struct MacControl;` implementing `ProcessControl` via `NSWorkspace::sharedWorkspace().runningApplications()` (id = `bundleIdentifier`, skip nil; name = `localizedName`), `terminate()`, `hide()`; `NSRunningApplication::runningApplicationWithProcessIdentifier` returning nil → `Gone`.
- Produces: `struct CandidateApp { id: String, name: String, path: Option<String>, running: bool }`; `fn candidate_apps() -> Vec<CandidateApp>` scanning `/Applications`, `/System/Applications`, `~/Applications` (one level + one subfolder level) reading `Contents/Info.plist` (`CFBundleIdentifier`, `CFBundleDisplayName` || `CFBundleName` || file stem), merged with running apps, sorted by name, deduped by id; `fn app_from_path(path) -> Option<CandidateApp>` for the file picker.

- [ ] **Step 1: Failing test:** `apps::macos::finds_calculator` (`candidate_apps()` contains `com.apple.calculator`). Ignored integration test `blocker::macos::quits_calculator` (`#[ignore]`): `open -a Calculator`, wait 1.5 s, `MacControl.running()` has it, `request_quit`, wait 1 s, gone.
- [ ] **Step 2:** `cargo test apps` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test apps && cargo test -- --ignored quits_calculator` → PASS.
- [ ] **Step 5:** Commit `feat(macos): process control and app discovery`.

### Task 8: Windows and Linux adapters

**Files:** Create `src-tauri/src/blocker/{windows,linux}.rs`, `src-tauri/src/apps/{windows,linux}.rs`.

**Interfaces:**
- Produces: `WinControl` / `LinuxControl` implementing `ProcessControl`. Both list via `sysinfo` (refresh processes only); id = lowercase exe file name (Windows) / exe basename falling back to process name (Linux); skip pids of the current user's session leader and our own pid.
  - Windows: `request_quit` = `EnumWindows`, for top-level visible windows whose `GetWindowThreadProcessId` == pid → `PostMessageW(WM_CLOSE)`; `suppress` = `ShowWindow(SW_MINIMIZE)` on the same windows.
  - Linux: `request_quit` = `nix::sys::signal::kill(pid, SIGTERM)` (`ESRCH` → `Gone`); `suppress` = SIGTERM again.
- Produces: `candidate_apps()`: Windows = running processes with a visible top-level window (+ file picker `.exe` via `app_from_path`); Linux = parse `.desktop` files in `/usr/share/applications`, `~/.local/share/applications`, `/var/lib/flatpak/exports/share/applications` (`Name`, `Exec` first token basename, skip `NoDisplay=true`), merged with running.
- Pure helper in `apps/linux.rs`: `fn parse_desktop_entry(text: &str) -> Option<CandidateApp>`.

- [ ] **Step 1: Failing tests** (run on all OSes, pure): `parse_desktop_entry` for `Exec=/usr/bin/telegram-desktop -- %u` → id `telegram-desktop`; `NoDisplay=true` → None; `Exec=env FOO=1 code %F` → id `code`.
- [ ] **Step 2–4:** fail → implement → pass; CI must build on windows-latest and ubuntu-22.04.
- [ ] **Step 5:** Commit `feat(win,linux): process control and app discovery`.

### Task 9: Runtime loop and commands

**Files:** Create `src-tauri/src/runtime.rs`, `src-tauri/src/commands.rs`; modify `lib.rs`.

**Interfaces:**
- Consumes: Tasks 2–8.
- Produces: `struct AppState { session: Mutex<SessionManager>, stats: Mutex<Stats>, settings: Mutex<Settings>, dir: PathBuf }`. Loop thread every 300 ms: `session.tick` (if a Session comes back → `stats.append`, `enforcer.reset`, clear heartbeat, emit `session-ended` with `Session`); if running → `enforcer.sweep` → for each `Closed` call `toast::show(app, toast_text(...))`; every 30 s while running → `write_heartbeat`; every tick emit `status` `{ status: Status, today: String /* total_label */ }` only if panel visible or state changed. On startup: `stats::recover` → append if Some.
- Commands (all return `Result<_, String>`): `get_status() -> StatusPayload`, `start_session(mode: Mode)`, `stop_session()`, `get_settings() -> Settings`, `set_blocked(apps: Vec<BlockedApp>)`, `list_candidate_apps() -> Vec<CandidateApp>`, `app_from_path(path: String) -> Option<CandidateApp>`, `set_launch_at_login(enabled: bool)` (autostart plugin + persist), `open_settings()`.
- Session start/stop also updates the tray icon via `tray::set_running(bool)` (Task 10).

- [ ] **Step 1: Failing test** (pure part): extract `fn step(state, enforcer, now_local, now_instant) -> StepOutput { ended: Option<Session>, closed: Vec<Closed>, heartbeat_due: bool }` and test `step_appends_completed_countdown` and `step_sweeps_only_while_running` with `FakeControl`.
- [ ] **Step 2–4:** fail → implement → pass.
- [ ] **Step 5:** Commit `feat(runtime): background loop and commands`.

### Task 10: Tray and panel

**Files:** Create `src-tauri/src/tray.rs`, `src/panel.ts`, `src/api.ts`, `src/style.css`; modify `panel.html`.

**Interfaces:**
- Consumes: commands + `status` event (Task 9); tray PNGs from Task 12 (use placeholder PNGs until then).
- Produces: `tray::init(app)`, `tray::set_running(app, bool)`. Left click → toggle `panel` positioned with `tauri-plugin-positioner` `Position::TrayCenter` (macOS/Windows; Linux: `TopRight`); panel hides on blur. Right-click menu: `Start stopwatch`, `Stop` (enabled per state), `Settings…`, `Quit Heron`. Tooltip `Heron`. macOS icons set `icon_as_template(true)`.
- Panel (vanilla TS): idle → buttons `Start` (primary), `25 min`, `50 min`; running → big `clock()` time (elapsed, or remaining for countdown) + `Stop`; footer `Today: …` and a gear → `open_settings`. Monochrome styling, follows OS light/dark (`prefers-color-scheme`).

- [ ] **Step 1:** Implement tray + panel.
- [ ] **Step 2:** `npm run lint` and `cargo clippy -- -D warnings` → clean.
- [ ] **Step 3:** Manual: `npm run tauri dev` → click tray → panel; Start → time counts up; Stop → idle, today total grows; 25 min shows remaining.
- [ ] **Step 4:** Commit `feat(ui): tray and panel`.

### Task 11: Settings window and first run

**Files:** Modify `settings.html`, create `src/settings.ts`.

**Interfaces:**
- Consumes: `get_settings`, `set_blocked`, `list_candidate_apps`, `app_from_path`, `set_launch_at_login`; `tauri-plugin-dialog` `open({ filters })` (`.app` on macOS with `directory: true` semantics handled by `app_from_path`, `.exe` on Windows).
- Produces: list of blocked apps with remove (×); `Add app…` opens a searchable list from `list_candidate_apps` (running ones marked) plus `Browse…`; checkbox `Open Heron at login`. First run (`onboarding_done == false`): settings window opens once with a short line "Pick the apps that pull you away." and the login checkbox; closing sets `onboarding_done = true`.

- [ ] **Step 1:** Implement.
- [ ] **Step 2:** Manual: add Calculator via list and via Browse; remove; restart app → list persists; login toggle persists.
- [ ] **Step 3:** Commit `feat(ui): settings and onboarding`.

### Task 12: Toast and countdown completion

**Files:** Create `src-tauri/src/toast.rs`, `src/toast.ts`, `public/done.wav` (short CC0 chime generated locally, e.g. a 0.4 s sine with fade written by a tiny script — no downloaded assets); modify `toast.html`.

**Interfaces:**
- Produces: `toast::show(app: &AppHandle, text: String)` → positions `toast` window under the tray (positioner `TrayBottomCenter`, Linux `TopRight`), emits `toast` `{ text, sound: bool }`, shows without focus; frontend hides itself after 2000 ms (restart timer on new text). Countdown completion → `toast::show("Session complete · 25 min", sound = true)`.

- [ ] **Step 1:** Implement.
- [ ] **Step 2:** Manual: blocked app launch → toast with correct copy, disappears ~2 s, never steals focus; countdown of 1 min (temporary debug preset behind `cfg(debug_assertions)`) → chime + toast.
- [ ] **Step 3:** Commit `feat(ui): toast and completion chime`.

### Task 13: Icons

**Files:** Create `assets/icon/heron.svg` (app icon, variant A: heron on one leg, light glyph on `#2C2C2A` rounded square), `assets/icon/heron-tray.svg`, `assets/icon/heron-tray-active.svg` (simplified black glyph on transparent, active adds filled dot bottom-right), `scripts/gen-icons.mjs`; regenerate `src-tauri/icons/*`.

**Interfaces:**
- Produces: `src-tauri/icons/tray.png` + `tray@2x.png` (22/44 px), `tray-active.png` + `@2x`; app icons via `npx tauri icon assets/icon/heron-1024.png`.

- [ ] **Step 1:** Draw SVGs from the approved sketch; check legibility rendering at 16, 22, 32 px side by side.
- [ ] **Step 2:** `node scripts/gen-icons.mjs && npx tauri icon assets/icon/heron-1024.png`.
- [ ] **Step 3:** Manual: tray icon crisp in light and dark menu bar; app icon in Finder/Dock-less Launchpad.
- [ ] **Step 4:** Commit `feat(brand): heron icons`.

### Task 14: Release pipeline and docs

**Files:** Create `.github/workflows/release.yml`; modify `README.md` (build from source), `CONTRIBUTING.md` (dev commands), `CHANGELOG.md`.

**Interfaces:**
- Produces: on tag `v*`: `tauri-apps/tauri-action` matrix (macOS universal `--target universal-apple-darwin`, Windows NSIS, Linux AppImage + deb), draft GitHub Release. macOS signing/notarization driven by secrets `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`; when absent the job still builds unsigned.

- [ ] **Step 1:** Write workflow + docs.
- [ ] **Step 2:** `actionlint` (via `brew install actionlint`) → clean.
- [ ] **Step 3:** Commit `ci: release pipeline`. (Do not push tags.)

### Task 15: Live verification on macOS

- [ ] **Step 1:** `npm run tauri build -- --bundles app` and launch the `.app`.
- [ ] **Step 2:** Settings → add Calculator. Open Calculator. Start stopwatch → Calculator closes within ~0.5 s, toast shows `Calculator closed — you're in focus · less than a min in`.
- [ ] **Step 3:** Mid-session `open -a Calculator` → closes again, toast.
- [ ] **Step 4:** Add TextEdit, type unsaved text, start session → TextEdit shows save prompt then hides after 2 s; text intact after stop.
- [ ] **Step 5:** Stop → Calculator opens normally; panel `Today` increased.
- [ ] **Step 6:** Start 25 min → panel shows remaining counting down.
- [ ] **Step 7:** Record results (screenshots) in the PR/handoff notes. Done when every step passes.
