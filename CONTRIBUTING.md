# Contributing to Heron Focus

Thanks for wanting to help. This is a small project with a deliberately narrow scope,
so a little coordination up front saves everyone time.

## Before you start

- **Bugs:** open an issue with the bug template. Include your OS and version, the
  Heron Focus version, and the steps to reproduce.
- **Features:** open an issue (or a Discussion) *before* writing code. Heron Focus
  intentionally does not block websites, has no strict/lock-in mode, and has no
  accounts or cloud sync. Proposals in those directions will likely be declined.
- **Small fixes** (typos, docs, obvious one-liners): just open a pull request.

## Development setup

You'll need:

- Rust, stable toolchain (`rustup`)
- Node.js 22
- The [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS

Then:

```sh
npm ci
npm run tauri dev      # run the app with hot reload
npm run lint           # frontend type check
npm run icons          # regenerate app and tray icons
cd src-tauri
cargo test
cargo clippy -- -D warnings
cargo fmt
```

## Never force-kill

Heron Focus only ever asks apps to close: macOS `terminate()`, Windows `WM_CLOSE`,
Linux `SIGTERM`. If an app is still running after 2 seconds, it is hidden or minimized,
or retried on the next sweep. Never add `SIGKILL`, `TerminateProcess` or `kill -9`
paths: users must not lose unsaved work. The app also never touches itself, the OS shell
or system processes.

## Releases

Releases are continuous. Every push to `main` (except docs-only changes: `*.md`, `docs/`,
`site/`, `LICENSE`, issue templates) runs the Release workflow, which builds macOS,
Windows and Linux with version `0.1.<run number>` and publishes GitHub Release
`v0.1.<run number>` as the latest one. The version is injected at build time, so no files
need a version bump. If any platform fails, nothing is published. The website reads the
latest release to offer downloads.

To build a specific version instead, push a `v*` tag (or run the workflow manually with a
tag); that build uses the tag's version.

## Pull requests

- Branch from `main`, keep each PR focused on one change.
- Run the formatters and tests before pushing (`cargo fmt`, `cargo clippy`, `cargo test`,
  plus `npm run lint`).
- Write commit messages in the [Conventional Commits](https://www.conventionalcommits.org)
  style, e.g. `fix(blocker): don't re-close an app the user just allowed`.
- Update `CHANGELOG.md` under **Unreleased** for anything user-visible.
- Platform-specific code must not break the other platforms: CI builds all three.

## Code of Conduct

By participating you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## License

By contributing, you agree that your contributions are licensed under the
[MIT License](LICENSE).
