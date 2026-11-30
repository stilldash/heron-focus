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
- Node.js LTS
- The [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS

Build and run instructions will land here with the first code drop.

## Pull requests

- Branch from `main`, keep each PR focused on one change.
- Run the formatters and tests before pushing (`cargo fmt`, `cargo clippy`, `cargo test`,
  plus the frontend lint/test scripts once they exist).
- Write commit messages in the [Conventional Commits](https://www.conventionalcommits.org)
  style, e.g. `fix(blocker): don't re-close an app the user just allowed`.
- Update `CHANGELOG.md` under **Unreleased** for anything user-visible.
- Platform-specific code must not break the other platforms: CI builds all three.

## Code of Conduct

By participating you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## License

By contributing, you agree that your contributions are licensed under the
[MIT License](LICENSE).
