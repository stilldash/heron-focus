# Site blocking during focus: design

Status: draft for Aleksandr's approval, 2026-12-02. Updated 2026-12-07: the site helper
(below) replaces the dialog per session.

## Update 2026-12-07: one permission, at install
A Windows tester saw a UAC dialog at every session start. Aleksandr's ruling: every
permission is asked **once, at install time**, never per session and never when the list
changes.

- **Helper.** A tiny privileged helper is installed once, in a place only admins can write:
  - macOS: `/Library/Application Support/HeronFocus/helper.sh` (root:wheel 755), run by the
    LaunchDaemon `com.stilldash.heronfocus.helper` (`WatchPaths` on the spool, plus
    `StartInterval` 5 for dead PIDs), installed by Heron's first launch with one
    `osascript … with administrator privileges` dialog;
  - Linux: `/usr/lib/heron-focus/helper` from the `.deb`/`.rpm` post-install script, or
    `/usr/local/lib/heron-focus/helper` installed by Heron's first launch via one `pkexec`
    (AppImage); run by the systemd service `heron-focus-helper.service` (a loop, every 2 s);
  - Windows: `C:\Program Files\HeronFocus Helper\helper.ps1`, run by the SYSTEM scheduled
    task `HeronFocus Helper` (at startup, loops every 2 s). The NSIS installer's post-install
    hook runs `heron-focus --install-helper`, which shows one UAC dialog unless the current
    helper is already there (so updates stay silent); the uninstaller removes it.
- **Requests.** At session start Heron writes `<token>.req` (`pid <pid>`, then one
  `host <name>` per expanded host) into the spool (`/Library/Application Support/HeronFocus/requests`,
  `/var/lib/heron-focus/requests`, `C:\ProgramData\HeronFocus\requests`; users may create
  files there and change only their own), and deletes it at session end and at launch.
- **Sync.** On every change and every few seconds the helper rewrites hosts to hold exactly
  one Heron block per request whose PID is alive and nothing else Heron-made; it drops
  dead requests, never follows links, skips files over 64 KiB, validates every host with
  the same rule as Heron, writes only when the content changes and then flushes DNS. Lines
  Heron didn't write are never touched. The pure version is `sites::sync_blocks`; the
  shell/PowerShell helpers are ports tested against it.
- **Declined or missing.** Settings shows "Site blocking needs a one-time permission." with
  **Allow…**. Until then, the per-session dialog below still works as before.
  Any installed helper, even one older than the app, takes every request (the format is
  stable; Settings offers **Allow…** to update it): the per-session watcher never runs next to
  a helper, which would strip its block. Linux without systemd gets no offer.
- **Hardening.** The sh helper never opens a request in the user-writable spool: it hard
  links it (`ln -P`) into a root-only `state` folder and reads only a small regular file that
  isn't root's. The Windows helper opens requests without following links, refuses a spool
  or data folder that is a link or isn't owned by SYSTEM/Administrators, and resolves every
  path itself; the Windows install never adopts an existing `ProgramData\HeronFocus` (it
  moves it aside, never looks inside it, and creates a fresh folder with a protected ACL).
  Where PowerShell can't load the helper's reader (Constrained Language Mode, WDAC), the
  helper deletes its `version` file and exits, so Heron falls back to the per-session
  dialog. Request files are 0600.
- The rest of this document describes that per-session fallback.

## Why
Heron closes distracting apps during focus. A Windows user's feedback: for him, all the
distractions are tabs in Chrome, so closing apps doesn't help. Closing the browser itself
isn't an option either: the work is in the browser too. He asked for blocking specific web
addresses. Aleksandr agreed it's worth building now, before the Apple Developer ID arrives.

## Goals
- A second list in Settings, **Sites to block during focus**, next to the apps list.
- While a focus session runs, those sites don't open in any browser on the machine.
- When the session ends by any path (Stop, countdown end, shortcut, update install, quit), the
  block is lifted.
- Works on Windows and macOS now. On macOS it uses a temporary elevation path until the
  Developer ID helper exists. The rest of the code doesn't change when the helper arrives.
- Linux is in v1 too (Aleksandr's call); he will find a Linux user to test it.

## Non-goals (for now)
- **Already open tabs** (Aleksandr's call): they aren't closed or reloaded. The block applies to
  new loads; an open tab breaks when it reloads or its connection drops.
- Browser extensions, a Network Extension content filter, the App Store.
- A custom "blocked by Heron" page. The browser shows its own "can't reach this site".
- Allow-lists, schedules, per-path blocking (`youtube.com/watch` vs `youtube.com`). Blocking works
  on host names only.
- A "hard mode" that can't be stopped. Stop always lifts the block, as Stop always lets apps
  reopen today.

## Anti-goals
- **Never leave the hosts file broken or blocked after focus.** A crash, a force quit, a power
  loss or a rejected prompt must not leave sites blocked for good. That would be worse than no
  feature.
- Never touch hosts lines Heron didn't write.
- No prompt storm. At most one system permission prompt per focus session.

## How it works
- **Hosts file.** Heron adds one marked block:
  ```
  # >>> Heron Focus 7f3a (managed, removed when focus ends)
  0.0.0.0 youtube.com
  0.0.0.0 www.youtube.com
  :: youtube.com
  :: www.youtube.com
  # <<< Heron Focus 7f3a
  ```
  `7f3a` is a per-session token, so one session's watcher never removes another session's block.
  and removes exactly that block afterwards. Paths: `/etc/hosts` on macOS and Linux,
  `%SystemRoot%\System32\drivers\etc\hosts` on Windows. Each entry is written for the bare
  name, `www.` and `m.` (hosts has no wildcards, so other subdomains such as
  `music.youtube.com` need their own entry, and the user can add them), for IPv4 (`0.0.0.0`) and IPv6 (`::`). Then the DNS cache is flushed:
  - macOS: `dscacheutil -flushcache; killall -HUP mDNSResponder`;
  - Windows: `ipconfig /flushdns`;
  - Linux: `resolvectl flush-caches` when systemd-resolved is present, otherwise nothing
    (most distributions without it don't cache).
- **Elevation, one prompt per session.** Hosts needs admin rights. At session start Heron runs
  one small elevated script, which:
  1. writes the block and flushes DNS;
  2. stays alive as a watcher and removes the block (plus a flush) when either:
     - a marker file in Heron's data dir is deleted (normal end of session), or
     - the Heron process with the given PID is gone (crash, force quit).

  So the end of a session needs no second prompt: Heron deletes the marker, and the watcher,
  already elevated, cleans up.

  How the prompt appears:
  - Windows: the UAC dialog, via `ShellExecute` with the `runas` verb on a bundled PowerShell
    script.
  - macOS, for now: the system admin password / Touch ID dialog, via
    `osascript -e 'do shell script "…" with administrator privileges'`.
  - Linux: `pkexec` (polkit's admin dialog) with the same POSIX sh script as macOS. If
    `pkexec` is missing, it counts as a failure and shows the toast.
  - Later on macOS: a privileged helper registered once with `SMAppService`. It needs a Developer
    ID signature. It replaces only this elevation step; then no prompt per session.
- **Startup cleanup.** On launch, Heron deletes any markers a crash left, so old watchers stop.
  It notes the tokens of the Heron blocks in hosts and waits 5 s for old watchers to clean up.
  If any of those blocks remain, Heron asks once to remove exactly those tokens; a session
  started meanwhile keeps its own block. If the user denies, Heron asks again at the next
  launch or session start, since a session's elevated script also removes stale Heron blocks
  before writing its own. This only happens after a power loss or a killed watcher, so a
  prompt at login is acceptable. (Ruling after the final review: no heartbeat file. The
  elevated side never writes into the user-writable app folder.)
- **The session never waits for the prompt.** It starts at once (timer, stats, app closing),
  and the block lands whenever permission is granted.
- **Prompt rejected or elevation failed** (denied, script error). The session still starts, with apps closed as usual. A toast says
  "Sites aren't blocked: permission was denied." For other failures, the toast says
  "Sites aren't blocked" and the reason goes to the log. Heron doesn't retry during the session.
- **Empty list.** No prompt and no hosts change at all. Users who don't use site blocking never
  see the dialog.

## Settings UI
- A new section under the apps list, same native-Mac style:
  - title **Sites to block during focus**;
  - only while the helper isn't installed, a muted line **"Site blocking needs a one-time
    permission."** with an **Allow…** button;
  - a list of rows, one per site, with a remove ×;
  - an input with the placeholder `youtube.com` and an **Add** button (Enter also adds).
- **Input normalization.** The input is turned into a bare host name:
  - lower-cased, with the scheme, path, port, and a leading `www.` stripped;
  - punycode for non-ASCII names.

  Invalid input shows the existing inline error style: "That doesn't look like a website".
  Duplicates are ignored.
- **Changing the list mid-session.** The change applies from the next session. A muted line
  "Applies from the next focus session" appears while one is running.

## Data
- `Settings.blocked_sites: Vec<String>` (host names); serde default empty, so old files load.
- Command `set_blocked_sites(sites: Vec<String>)`, validated and normalized in Rust.

## Constraints
- No new runtime dependencies beyond what the elevation calls need on Windows (the `windows`
  crate is already present).
- **Pure functions, unit tested:**
  - `normalize_site(input) -> Result<String>`;
  - `render_block(sites) -> String`;
  - `apply_block(hosts_text, sites) -> String` and `remove_block(hosts_text) -> String`. They
    must keep everything outside the markers byte for byte, including CRLF on Windows and a
    missing final newline.
- **The elevated code must not be a privilege-escalation hole.** The app may sit in a
  user-writable folder (per-user NSIS install, `~/Applications`). So:
  - The script text is embedded in the binary and passed inline: PowerShell
    `-EncodedCommand`, or a `sh -c` string. It is never read from a file on disk.
  - Its only inputs are:
    - the session token (hex);
    - the PID;
    - the marker path;
    - the host list.
  - The script itself validates every host against `^[a-z0-9.-]+$` and refuses anything else.
    It builds the hosts lines itself and touches only Heron blocks.
  - For `osascript`, the inline script is escaped by a tested quoting function.

## Approaches considered
1. **Hosts file with a one-prompt elevated watcher (chosen).** Works in every browser and is the
   same code on all systems. Minus: it can't touch already open connections.
2. Network Extension content filter (macOS) / WFP (Windows). Stronger, but needs native modules
   and, on macOS, the Developer ID. Too heavy for now.
3. Browser extension. The most precise, but it's a separate product per browser with store review.
   It also misses other browsers.

## Left to the builder
- The exact watcher loop (poll interval ~2 s is fine) and script language (POSIX sh on
  macOS/Linux, PowerShell on Windows).
- Whether Chrome and Firefox with DNS-over-HTTPS still honour hosts. Verify by hand and write
  the result into the PR. If one doesn't, document it, don't work around it in v1.
