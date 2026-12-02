# Heron Focus: design

Status: the original v1 design, approved 2026-11-30. Later features have their own
specs in [docs/specs](specs): site blocking, the statistics window and Do Not Disturb.

## Intent

A free, open-source tray app for focused work. The default mode is a **stopwatch**:
press Start and it counts focus time up from zero. While a session runs, the apps the user
picked are closed as soon as they are open, with a short note saying how long the user has
been in focus. Ending a session is always one click.

Why it exists: macOS Focus only silences notifications, Screen Time has no visible
timer, and the existing blockers are either paid, built around countdowns, or heavy
(hosts files, browser extensions, admin services). Nobody does "stopwatch by default +
close only chosen apps + zero setup + free".

## Goals

1. Stopwatch session, counting up from zero. Default mode.
2. Optional countdown session, 25 or 50 minutes.
3. While a session runs, chosen apps are closed: those already running at start, and
   any launched during the session.
4. A short, self-dismissing note when an app is closed: "You're in focus · 23 min in"
   (stopwatch) or "· 12 min left" (countdown).
5. Stop early at any time, one click, no confirmation.
6. Today's total focus time.
7. macOS, Windows and Linux from one codebase.
8. Free, MIT licensed, no account, no network, no telemetry.

## Non-goals

- Website blocking. (Changed 2026-12-02: added as an opt-in feature, see
  [specs/2026-12-02-site-blocking-design.md](specs/2026-12-02-site-blocking-design.md).)
- Strict mode, lock-in, cooldowns or any friction to stop.
- Accounts, sync, cloud, analytics.
- Pomodoro cycles with automatic breaks (maybe later; not v1).

## Anti-goals (a failure even if it "works")

- Losing the user's unsaved work. Apps are never force-killed.
- Needing admin rights, a system extension or a browser extension. (Site blocking, which is
  opt-in, asks for an administrator password once per session.)
- A timer that nags: the tray stays quiet.

## Approaches considered

| Approach | Trade-off | Verdict |
|---|---|---|
| **Tauri v2** (Rust core + small web UI) | One codebase for 3 OSes, ~10 MB bundle, native process APIs from Rust. Settings UI is web, not native widgets. | **Chosen** |
| Native Swift on macOS first, other OSes later | Best Mac feel, fastest first version, but every other platform is a rewrite. | Rejected: user wants all platforms from the start |
| Electron | Easy, but ~150 MB for a tray timer. | Rejected |

## Decisions

### Tray

- **Icon only, no text**, on every OS. (Windows can't show text in the tray, and GNOME
  needs an extension; one consistent behavior beats three.) The icon changes when a session
  is running, so state is visible at a glance.
- **Click** opens a small panel anchored to the tray:
  - idle: `Start` (stopwatch), `25 min`, `50 min`; today's total; `Settings…`
  - running: big elapsed/remaining time, `Stop`; today's total.
- Right-click/secondary menu: Start/Stop, Settings, Quit.

### Blocking

- The block list is per app identity:
  - macOS: bundle identifier (e.g. `com.apple.calculator`), picked from `/Applications`
    (`.app` file picker) or from currently running apps.
  - Windows: executable name (e.g. `Telegram.exe`), picked from running apps or a file picker.
  - Linux: executable name, picked from installed `.desktop` entries or running apps.
- On session start: close every running app on the list.
- During the session: detect launches and close them by polling running apps every
  300 ms on all OSes (macOS: `NSWorkspace.runningApplications` via `objc2`;
  Windows/Linux: `sysinfo`). One code path everywhere; 300 ms feels instant. A launch
  notification observer on macOS is a possible later optimization.
- **Closing is polite**: macOS `NSRunningApplication.terminate()`, Windows `WM_CLOSE`
  to the app's top-level windows, Linux `SIGTERM`.
- If the app is still running 2 s later (e.g. an unsaved-document prompt): macOS hides
  it (`hide()`) and hides it again whenever it's activated; Windows minimizes it and
  re-minimizes on foreground; Linux leaves the save dialog up and retries close on the next
  poll. **Never force-kill.**
- Heron Focus never closes itself, the OS shell, or system processes, even if listed.

### The note ("toast")

A small borderless always-on-top window near the tray, auto-dismissed after ~2 s:
`Calculator closed — you're in focus · 23 min in`. Not a system notification, because
Focus/Do Not Disturb modes would hide it.

### Sessions and stats

- A session = start time, end time, mode (stopwatch/countdown), planned length,
  how it ended (stopped / completed).
- Countdown completion: a short sound, the session ends and is recorded.
- Stored locally as JSON in the OS app-data dir (`~/Library/Application Support/Heron Focus`,
  `%APPDATA%\Heron Focus`, `~/.local/share/heron-focus`). Settings in the same place.
- "Today" = sessions overlapping the local calendar day; a session crossing midnight is
  split at midnight.
- If the app quits or crashes mid-session, the session is closed at the last heartbeat
  (written every 30 s) on next launch.
- If the computer sleeps for more than 5 minutes mid-session, the session ends at the
  moment it went to sleep (sleep is not focus).

### Other

- Launch at login: option in Settings, off by default, offered once on first run.
- UI language: English in v1.
- Branding: "Heron" in tray/Dock/menus, "Heron Focus" as the full product name.

## Distribution

- GitHub Releases, built by CI on tag.
- macOS: universal DMG, signed and notarized (Apple Developer account).
- Windows: NSIS installer; unsigned at first (SmartScreen "Run anyway"), signing later.
- Linux: AppImage and `.deb`.
- Landing page: heron.stilldash.com (and/or heronfocus.com) with download buttons.

## Left to the builder

- Frontend framework for the panel (plain TS or Svelte; keep it tiny).
- Icon: chosen concept is a heron standing on one leg (variant A). The tray version is
  simplified for 16–22 px; the running state adds a small filled dot.
- Panel layout details and copy.

## Done when (v1)

The app builds on all three OSes in CI; on a real Mac it runs from the menu bar;
stopwatch and countdown both work; a blocked app (e.g. Calculator) is actually closed
during a session, both when already running at start and when launched mid-session;
early stop works; today's total is correct.
