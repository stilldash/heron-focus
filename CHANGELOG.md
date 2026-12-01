# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - Unreleased

### Added

- Project scaffolding: license, contribution guidelines, design document.
- Stopwatch focus sessions by default, with optional 25 and 50 minute countdowns.
- App blocking: chosen apps are closed politely and never force-killed; apps that
  ignore the request are hidden or minimized.
- One toast per app when something is closed, with the minutes in focus.
- Today's total and session history, stored locally as JSON.
- Tray icon with a running-state dot; no Dock icon on macOS.
- Optional launch at login, offered once on first run.
- Release workflow: macOS universal DMG, Windows NSIS installer, Linux AppImage and deb.
