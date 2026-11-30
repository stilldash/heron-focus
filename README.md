# Heron Focus

**A free, open-source focus timer that closes the apps you don't want open.**

Press **Start** and a stopwatch begins counting your focus time from zero. While the
session runs, the apps you chose can't stay open: launch one and it closes right away,
with a short note: *you're in focus, 23 minutes in*. Stop whenever you want, with one click.

> **Status: pre-alpha.** Nothing to download yet. Follow the repository or watch
> releases to hear when the first build ships.

## Features

- **Stopwatch by default.** Focus time counts up from zero. No target to hit, no guilt.
- **Optional countdown.** 25 or 50 minute sessions when you want a fixed block.
- **App blocking, nothing else.** Pick the apps that pull you away. During a session
  they're closed politely (the way you'd quit them yourself), never force-killed, so you
  don't lose unsaved work. Websites are deliberately out of scope.
- **No friction to stop.** End a session early at any time. No strict mode, no lock-in.
- **Today's total.** See how long you've been in focus today.
- **Quiet tray icon.** The timer lives behind the icon; click to see it.
- **Private.** No account, no cloud, no telemetry. Your data stays on your computer.
- **macOS, Windows and Linux.**

## How it works

Heron Focus is a [Tauri](https://tauri.app) app: a small Rust core with a web UI.
The core watches for launches of the apps on your list and asks them to quit while a
session is running. It needs no administrator rights, no system extension and no browser
extension. See [docs/design.md](docs/design.md) for the full design.

## Install

Builds will be published on the [Releases](https://github.com/stilldash/heron-focus/releases)
page: a signed DMG for macOS, an installer for Windows, and AppImage/deb for Linux.

## Build from source

Coming with the first code drop. You'll need Rust (stable) and Node.js LTS, plus the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform.

## Contributing

Bug reports, ideas and pull requests are welcome. Please read
[CONTRIBUTING.md](CONTRIBUTING.md) first, and note our [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Please report vulnerabilities privately, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) © Stilldash and the Heron Focus contributors.
