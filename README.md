<p align="center">
  <img src="docs/img/icon.png" width="112" height="112" alt="Heron Focus icon">
</p>

<h1 align="center">Heron Focus</h1>

<p align="center">
  <b>A free, open-source focus timer that closes distracting apps, blocks sites<br>
  and silences notifications while you work.</b><br>
  macOS · Windows · Linux
</p>

<p align="center">
  <a href="https://heron.stilldash.com"><b>Download</b></a> ·
  <a href="https://github.com/stilldash/heron-focus/releases/latest">Latest release</a> ·
  <a href="https://github.com/stilldash/heron-focus/issues/new/choose">Give feedback</a>
</p>

<p align="center">
  <a href="https://github.com/stilldash/heron-focus/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/stilldash/heron-focus?label=release&color=3f6a8a"></a>
  <a href="https://github.com/stilldash/heron-focus/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/stilldash/heron-focus/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/github/license/stilldash/heron-focus?color=3f6a8a"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/demo-dark.gif">
    <img src="docs/img/demo-light.gif" width="720" alt="Click the heron in the menu bar and press Start. Telegram closes, Do Not Disturb turns on. Later Telegram is opened again and closes right away with a note: you're in focus, 23 min in. The statistics window shows the week.">
  </picture>
</p>

Click the heron, press **Start**, and a stopwatch counts your focus time up from zero.
While the session runs, the apps you picked can't stay open: launch one and it closes
right away, with a short note: *you're in focus, 23 minutes in*. The sites you picked
don't load, and on macOS Do Not Disturb is on. Press **Stop** whenever you want.

> **Status: early preview.** Every commit to `main` ships a new build. Try it and tell us
> what breaks: [open an issue](https://github.com/stilldash/heron-focus/issues/new/choose).

## Features

**During a session**

- **Closes distracting apps.** Pick the apps that pull you away. They're closed politely,
  the way you'd quit them yourself, and never force-killed. On macOS and Windows an app
  that asks to save simply stays open (and is hidden or minimized). On Linux apps are asked
  to quit with SIGTERM: most save or prompt, but some quit without asking to save.
- **Blocks sites.** Add sites like `youtube.com` and they stop loading in every browser for
  the length of the session. Your computer asks for permission once, when Heron is installed
  (the Windows installer, or Heron's first launch on macOS and Linux), and never again. The
  block is removed when the session ends, even if Heron crashes.
- **Do Not Disturb (macOS).** Optional. Heron turns Do Not Disturb on for the session and off
  when it ends. A Focus you turned on yourself is left alone. Setup is one click: Heron
  ships a ready shortcut and you press **Add Shortcut** once.
- **Stopwatch by default.** Focus time counts up from zero. No target to hit, no guilt.
  Two one-click countdowns, 25 and 50 minutes by default, if you want one.
- **No friction to stop.** End a session at any time, in one click. No strict mode, no
  lock-in.
- **Start/Stop from anywhere.** A global shortcut (⌥⌘F on macOS, Ctrl+Alt+F elsewhere).

**Afterwards**

- **Today and this week in the panel.** Today's total with a thin daily-goal ring (3 hours
  by default, set it to 0 to turn it off) and seven small bars for the last seven days.
- **A statistics window.** Your week against the goal, each day's sessions on a timeline,
  your busiest days and the hours you focus best. On macOS, Statistics and Settings are two
  windows; on Windows and Linux they are two tabs of one Heron window.
- **Private.** No account, no cloud, no telemetry. Your data stays on your computer; the
  only network request is an update check on GitHub. See the
  [privacy policy](https://heron.stilldash.com/privacy).

<table align="center">
  <tr>
    <td align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/img/stats-dark.png">
        <img src="docs/img/stats-light.png" width="420" alt="Statistics: 14 h 25 min this week with bars per day against a 3-hour goal, Wednesday's three sessions on a timeline, busiest days and a heatmap of the best hours.">
      </picture>
      <br><sub>Statistics</sub>
    </td>
    <td align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/img/settings-dark.png">
        <img src="docs/img/settings-light.png" width="300" alt="Settings: apps to close (Slack, Telegram, Steam), sites to block (youtube.com, reddit.com, x.com), countdowns, daily goal and the Start/Stop shortcut.">
      </picture>
      <br><sub>Settings</sub>
    </td>
  </tr>
</table>

## How is it different

|                         | Heron Focus | SelfControl | Cold Turkey Blocker | Freedom |
| ----------------------- | :---------: | :---------: | :-----------------: | :-----: |
| Free                    | ✓           | ✓           | Free tier, Pro paid | Free plan, Premium paid |
| Open source             | ✓           | ✓           |                     |         |
| Closes apps             | ✓           |             | Pro                 | ✓       |
| Blocks sites            | ✓           | ✓           | ✓                   | ✓       |
| Stop any time           | ✓           |             | Optional lock       | Optional lock |
| No account              | ✓           | ✓           | ✓                   |         |
| Linux                   | ✓           |             |                     | Chrome extension, sites only |

<sub>As of December 2026. Spotted something out of date? Open an issue.</sub>

Heron is for people who want a nudge, not a cage: it puts the distraction one step
further away and shows you how long you've been focused, but you can always stop.

## How it works

Heron Focus is a [Tauri](https://tauri.app) app: a small Rust core with a web UI.

- **Apps.** The core watches for launches of the apps on your list and asks them to quit
  while a session is running. This needs no administrator rights and no extensions.
- **Sites.** A small helper is installed once with administrator rights (a LaunchDaemon on
  macOS, a systemd service on Linux, a SYSTEM scheduled task on Windows), in a folder only
  administrators can change. At session start Heron, without any rights, drops a request
  file listing the sites; the helper adds them to the system hosts file and removes them
  as soon as the request is deleted at the end of the session or Heron's process
  disappears. The helper only ever writes `0.0.0.0`/`::` lines for valid host names inside
  Heron's own marked blocks. If you declined the permission, Settings shows **Allow…**;
  until then each session asks for it, as before. To remove the helper, run Heron's
  binary with `--uninstall-helper` (the Windows uninstaller and removing the `.deb` do it
  for you).
- **Do Not Disturb.** macOS has no public API to switch Focus, so Heron runs a bundled,
  signed shortcut named *Heron Focus*.

See [docs/design.md](docs/design.md) and [docs/specs](docs/specs)
for the full design.

## Install

Every commit to `main` publishes a new build. Heron checks for a newer one every few hours
and shows **Update to X** in the panel and the tray menu; nothing downloads until you click it. Get the newest one from the website,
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

## Known limitations

- **Sites:** tabs that are already open aren't closed or reloaded. Each site is blocked with
  its `www.` and `m.` forms; other subdomains (such as `music.youtube.com`) need their own
  entry.
- **Sites on Linux** need systemd for the helper, and `pkexec` (polkit) for the one-time
  prompt when Heron installs it itself (AppImage).
- **Do Not Disturb** is macOS only. If Focus is shared across your devices, your iPhone goes
  quiet too.
- **Linux:** apps launched via Flatpak can't be closed yet, and apps started through a
  wrapper script (for example some browsers) may not be detected.
- **Linux tray:** tray clicks are not delivered, so use the **Open Heron** item in the
  tray menu.
- **Windows:** apps that minimize to the tray when closed keep running in the background.
  The installer is unsigned for now (see Install).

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

If Heron helps you focus, a ⭐ helps other people find it.

## Security

Please report vulnerabilities privately, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) © Stilldash and the Heron Focus contributors.
