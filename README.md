<p align="center">
  <img src="docs/img/icon.png" width="112" height="112" alt="Heron Focus icon">
</p>

<h1 align="center">Heron Focus</h1>

<p align="center">
  <b>A free, open-source focus timer that closes the apps you don't want open.</b><br>
  macOS · Windows · Linux
</p>

<p align="center">
  <a href="https://heron.stilldash.com"><b>Download</b></a> ·
  <a href="https://github.com/stilldash/heron-focus/releases/latest">Latest release</a> ·
  <a href="https://github.com/stilldash/heron-focus/issues/new/choose">Give feedback</a>
</p>

<p align="center">
  <a href="https://github.com/stilldash/heron-focus/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/stilldash/heron-focus?label=release&color=3E7C74"></a>
  <a href="https://github.com/stilldash/heron-focus/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/stilldash/heron-focus/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/github/license/stilldash/heron-focus?color=3E7C74"></a>
</p>

<table align="center">
  <tr>
    <td align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/img/panel-dark.png">
        <img src="docs/img/panel-light.png" width="280" alt="The panel when idle: Start, two countdowns, this week's focus as seven bars, today's total with a goal ring.">
      </picture>
      <br><sub>Click the heron. Press Start.</sub>
    </td>
    <td align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/img/running-dark.png">
        <img src="docs/img/running-light.png" width="280" alt="The panel during a session: the time, a Stop button and today's total.">
      </picture>
      <br><sub>One click to stop.</sub>
    </td>
  </tr>
</table>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/toast-dark.png">
    <img src="docs/img/toast-light.png" width="319" alt="A small note: Telegram closed — you're in focus · 23 min in.">
  </picture>
</p>

Press **Start** and a stopwatch begins counting your focus time from zero. While the
session runs, the apps you chose can't stay open: launch one and it closes right away,
with a short note: *you're in focus, 23 minutes in*. Stop whenever you want, with one click.

> **Status: early preview.** Every commit to `main` ships a new build. Try it and tell us
> what breaks: [open an issue](https://github.com/stilldash/heron-focus/issues/new/choose).

## Features

- **Stopwatch by default.** Focus time counts up from zero. No target to hit, no guilt.
- **Optional countdown.** Two one-click countdowns, 25 and 50 minutes by default. Set
  them to anything from 1 to 180 minutes in Settings.
- **Start/Stop from anywhere.** A global shortcut (⌥⌘F on macOS, Ctrl+Alt+F elsewhere)
  starts a stopwatch or stops the running session. Change it or turn it off in Settings.
- **App blocking, nothing else.** Pick the apps that pull you away. During a session
  they're closed politely (the way you'd quit them yourself) and never force-killed.
  On macOS and Windows an app that asks to save simply stays open (and is hidden or
  minimized). On Linux apps are asked to quit with SIGTERM: most save or prompt, but some
  quit without asking to save. Websites are deliberately out of scope.
- **No friction to stop.** End a session early at any time. No strict mode, no lock-in.
- **Today's total.** See how long you've been in focus today.
- **This week.** Seven small bars in the panel show your focus time for the last seven
  days.
- **A gentle daily goal.** A thin ring next to today's total fills up as you go (3 hours
  by default). No streaks, no nagging; set it to 0 to turn it off.
- **Quiet tray icon.** The timer lives behind the icon; click to see it.
- **Private.** No account, no cloud, no telemetry. Your data stays on your computer.
- **macOS, Windows and Linux.**

<details>
<summary><b>Settings</b></summary>
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/settings-dark.png">
    <img src="docs/img/settings-light.png" width="420" alt="Settings: apps to close, countdown lengths, daily goal, the Start/Stop shortcut and open at login.">
  </picture>
</p>
</details>

## How it works

Heron Focus is a [Tauri](https://tauri.app) app: a small Rust core with a web UI.
The core watches for launches of the apps on your list and asks them to quit while a
session is running. It needs no administrator rights, no system extension and no browser
extension. See [docs/design.md](docs/design.md) for the full design.

## Install

Every commit to `main` publishes a new build. Get the newest one from the website,
[heron.stilldash.com](https://heron.stilldash.com), or straight from the
[latest release](https://github.com/stilldash/heron-focus/releases/latest).

- **macOS:** universal DMG (Apple Silicon and Intel). Release builds are signed and
  notarized once Apple signing is configured; until then, try to open the app once,
  then go to System Settings, Privacy & Security, and click **Open Anyway**.
- **Windows:** NSIS installer. It is not code-signed yet, so SmartScreen may warn you:
  click **More info**, then **Run anyway**.
- **Linux:** AppImage or `.deb`.

## Where your data lives

Everything stays on your computer, in the app data folder for the identifier
`com.stilldash.heronfocus`:

| OS      | Folder                                              |
| ------- | --------------------------------------------------- |
| macOS   | `~/Library/Application Support/com.stilldash.heronfocus` |
| Windows | `%APPDATA%\com.stilldash.heronfocus`                |
| Linux   | `~/.local/share/com.stilldash.heronfocus`           |

Files: `settings.json`, `sessions.json` and `heartbeat.json`. Delete the folder to reset.

## Known limitations in v1

- **Linux:** apps launched via Flatpak can't be blocked yet.
- **Linux:** apps started through a wrapper script (for example some browsers) may not be
  detected, because the running program has a different name than the launcher.
- **Windows:** apps that minimize to the tray when closed keep running in the background.
- **Linux tray:** tray clicks are not delivered, so use the **Open Heron** item in the
  tray menu.
- **Windows:** the installer is unsigned for now (see Install).

## Build from source

You'll need Node.js 22, Rust (stable) and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform
(on Linux: `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).

```sh
npm ci
npm run tauri dev     # run in development
npm run tauri build   # produce installers in src-tauri/target/release/bundle
```

## Contributing

Bug reports, ideas and pull requests are welcome. Please read
[CONTRIBUTING.md](CONTRIBUTING.md) first, and note our [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Please report vulnerabilities privately, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) © Stilldash and the Heron Focus contributors.
