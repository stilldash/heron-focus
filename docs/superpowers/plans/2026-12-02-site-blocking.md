# Site Blocking Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** During a focus session, block a user-chosen list of sites in every browser by adding a marked block to the hosts file. The block is removed when the session ends or Heron dies.

**Architecture:**
- A pure Rust module `sites` holds the logic, all of it unit-tested:
  - normalizing what the user types;
  - which host names to write;
  - detecting a Heron block in a hosts file.
- A second module `site_guard` turns a session into one inline elevated script:
  - POSIX sh on macOS and Linux, PowerShell on Windows;
  - the script writes the block, then stays alive as a watcher, and removes the block when Heron deletes the session's marker file or Heron's PID disappears.
- Elevation goes through:
  - `osascript … with administrator privileges` on macOS (temporary);
  - `pkexec` on Linux;
  - `ShellExecuteExW` with the `runas` verb on Windows.

  The session never waits for the prompt.

**Tech Stack:** Tauri v2, Rust (edition 2021), TypeScript + Vite frontend, `windows` 0.62 crate.

**Spec:** `docs/superpowers/specs/2026-12-02-site-blocking-design.md`

## Global Constraints
- **Hosts block format**, one block per session. `<token>` is 8 lowercase hex chars:
  - opening line: `# >>> Heron Focus <token> (managed, removed when focus ends)`;
  - closing line: `# <<< Heron Focus <token>`;
  - between them, for each site `s` and each of `s`, `www.s`, `m.s` (deduplicated; no `www.`/`m.` prefix is added to a name that already starts with one), two lines: `0.0.0.0 <name>` and `:: <name>`.
- **Hosts paths:**
  - macOS and Linux: `/etc/hosts`;
  - Windows: `%SystemRoot%\System32\drivers\etc\hosts`.
- **DNS flush:**
  - macOS: `dscacheutil -flushcache; killall -HUP mDNSResponder`;
  - Windows: `ipconfig /flushdns`;
  - Linux: `resolvectl flush-caches` if the command exists, else nothing.
- **Everything outside Heron blocks is preserved byte for byte**, including CRLF line endings and a missing final newline.
- **The elevated script text is generated in Rust and passed inline.** It is never read from a file on disk:
  - PowerShell gets it via `-EncodedCommand`;
  - sh gets it via `sh -c`.
- **Script inputs** are only: the token, the PID, the marker path, the heartbeat path, and hosts names.
  - Every name must match `^[a-z0-9.-]+$` and must not start with `-`.
  - Paths must not contain `'`, `"`, a backtick, `$` or a newline.
  - The script itself re-checks the names and exits non-zero without touching hosts if any fails.
- **Files in Heron's data dir:**
  - session marker: `site-guard-<token>.on`;
  - watcher heartbeat: `site-guard.alive`, touched every 2 s by the watcher.
- **Watcher poll interval: 2 s.** The heartbeat counts as stale if it is older than 10 s.
- **Copy:**
  - section title: `Sites to block during focus`;
  - hint under the title: `Your computer will ask for permission when focus starts.`;
  - input placeholder: `youtube.com`;
  - button: `Add`;
  - invalid input: `That doesn't look like a website`;
  - mid-session note: `Applies from the next focus session`;
  - toasts: `Sites aren't blocked: permission was denied.` and `Sites aren't blocked`.
- **Empty site list:** no prompt and no hosts change, ever.
- **No new crate dependencies.** Base64 for `-EncodedCommand` is a small local function.
- **Commits:** email `brskn.lx@gmail.com`. Trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- **Full check:** `npm run lint && npm run build && cd src-tauri && cargo fmt --check && cargo clippy -- -D warnings && cargo test`. Rust tools need `export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"`.

## Review Focus
1. **Stop then Start within one poll (2 s).** The old watcher must not remove the new session's block. Each watcher removes only its own token's block. Pinned in Task 2: `stop_then_start_keeps_new_block`.
2. **Hosts file with CRLF, no final newline, or a user line mentioning "Heron".** The file must come back identical after start + end. Pinned in Task 1: `apply_then_remove_roundtrips_crlf_no_newline` and `user_comment_mentioning_heron_kept`.
3. **Hostile or odd input in Settings** (`https://WWW.YouTube.com/watch?v=1`, `youtube.com:443`, `кто.рф`, `a b`, `; rm -rf /`). It is normalized or rejected before it can reach a script. Pinned in Task 1: `normalize_site_cases`. Task 2 adds the script-side guard: `script_rejects_bad_host`.
4. **Heron killed mid-session.** The watcher sees the PID gone and cleans up. Pinned in Task 2: `watcher_cleans_up_when_pid_dies`.
5. **Session ends by countdown, not by Stop.** The marker is still deleted. Pinned in Task 4: `countdown_end_removes_guard_markers`.

---

### Task 1: `sites` module, settings field and command

**Files:**
- Create: `src-tauri/src/sites.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod sites;`, register the command)
- Modify: `src-tauri/src/settings.rs` (field `blocked_sites`)
- Modify: `src-tauri/src/commands.rs` (command `set_blocked_sites`)
- Modify: `src/api.ts` (`blockedSites` in `Settings`, `setBlockedSites`)

**Interfaces:**
- Produces:
  - `pub fn normalize_site(input: &str) -> Result<String, String>`. The error string is exactly `That doesn't look like a website`.
  - `pub fn host_names(sites: &[String]) -> Vec<String>`: the expanded, deduplicated `s`, `www.s`, `m.s` list, in input order.
  - `pub fn render_block(token: &str, sites: &[String], crlf: bool) -> String`: a complete block ending with a newline.
  - `pub fn apply_block(hosts: &str, token: &str, sites: &[String]) -> String`: removes every existing Heron block, then appends the new one. It matches the file's line ending, and adds a separator newline if the file lacks a final one.
  - `pub fn remove_block(hosts: &str, token: Option<&str>) -> String`: `None` removes all Heron blocks.
  - `pub fn has_block(hosts: &str) -> bool`.
  - `pub fn new_token() -> String`: 8 hex chars, from the time plus the PID, no new crate.
  - `pub fn hosts_path() -> PathBuf`.
  - `Settings.blocked_sites: Vec<String>`, with serde default `[]` and the JSON key `blockedSites`.
  - The command `set_blocked_sites(sites: Vec<String>) -> Res<Vec<String>>`. It normalizes, dedups, saves, and returns the stored list.
  - In TS: `setBlockedSites(sites: string[]): Promise<string[]>`.
- `apply_block`, `remove_block` and `render_block` are the reference for the scripts in Task 2. Task 2's tests compare the script's output to them.

- [ ] **Step 1: Write the failing tests** in `sites.rs` `#[cfg(test)] mod tests`:

```rust
#[test]
fn normalize_site_cases() {
    assert_eq!(normalize_site("https://WWW.YouTube.com/watch?v=1").unwrap(), "youtube.com");
    assert_eq!(normalize_site("youtube.com:443").unwrap(), "youtube.com");
    assert_eq!(normalize_site("  m.Reddit.com/ ").unwrap(), "m.reddit.com");
    assert_eq!(normalize_site("кто.рф").unwrap(), "xn--j1ail.xn--p1ai");
    for bad in ["", "a b", "; rm -rf /", "localhost", "-x.com", "x..com", "http://"] {
        assert!(normalize_site(bad).is_err(), "{bad}");
    }
}
#[test]
fn host_names_expand_and_dedup() {
    let s = vec!["youtube.com".to_string(), "www.youtube.com".to_string(), "m.vk.com".to_string()];
    assert_eq!(host_names(&s), ["youtube.com", "www.youtube.com", "m.youtube.com", "m.vk.com"]);
}
#[test]
fn apply_then_remove_roundtrips_crlf_no_newline() {
    let orig = "127.0.0.1 localhost\r\n::1 localhost";
    let with = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
    assert!(with.contains("\r\n0.0.0.0 x.com\r\n") && has_block(&with));
    assert_eq!(remove_block(&with, Some("0a1b2c3d")), orig);
}
#[test]
fn remove_only_own_token() {
    let a = apply_block("", "aaaaaaaa", &["x.com".into()]);
    let both = format!("{a}{}", render_block("bbbbbbbb", &["y.com".into()], false));
    let left = remove_block(&both, Some("aaaaaaaa"));
    assert!(left.contains("y.com") && !left.contains("x.com"));
    assert!(!has_block(&remove_block(&both, None)));
}
#[test]
fn user_comment_mentioning_heron_kept() {
    let orig = "# Heron Focus is great\n1.2.3.4 heron.local\n";
    assert_eq!(remove_block(&apply_block(orig, "0a1b2c3d", &["x.com".into()]), None), orig);
}
#[test]
fn render_block_exact() {
    assert_eq!(render_block("0a1b2c3d", &["x.com".into()], false),
        "# >>> Heron Focus 0a1b2c3d (managed, removed when focus ends)\n\
         0.0.0.0 x.com\n:: x.com\n0.0.0.0 www.x.com\n:: www.x.com\n0.0.0.0 m.x.com\n:: m.x.com\n\
         # <<< Heron Focus 0a1b2c3d\n");
}
```

Add to `settings.rs` tests: `old_file_without_blocked_sites_loads_empty`, which loads `{"onboardingDone":true}` and expects `blocked_sites` to be empty.

- [ ] **Step 2: Run and confirm the failures.** Run `cargo test sites`. Expected: compile errors (the functions are missing).
- [ ] **Step 3: Implement the functions.**
  - `normalize_site`:
    1. trim and lowercase;
    2. strip `scheme://`, then everything from the first `/`, `?` or `#`, then `:port`, then one leading `www.`;
    3. IDNA via the `url` crate. It is already a Tauri dependency: check with `cargo tree -i url` and add it to `[dependencies]` at the same version. If it is absent, ASCII-only and reject non-ASCII. Note which in the report.

    A valid result has at least one dot, labels `[a-z0-9-]{1,63}` that don't start or end with `-`, and a total length ≤ 253.
  - Block detection: a block is the lines from `# >>> Heron Focus <8hex>` to the matching `# <<< Heron Focus <same>`, inclusive. An unterminated opening line is left as is.
- [ ] **Step 4: Add the settings field and the command, and register the command** in `generate_handler!`. Add `blockedSites: string[]` to TS `Settings` and `setBlockedSites` to `api.ts`.
- [ ] **Step 5: Run the full check.** Expected: all pass.
- [ ] **Step 6: Commit** `sites: normalize sites, render and strip the hosts block`.

---

### Task 2: `site_guard` scripts (sh and PowerShell)

**Files:**
- Create: `src-tauri/src/site_guard/mod.rs`, `src-tauri/src/site_guard/script.rs`

**Interfaces:**
- Consumes: `sites::host_names`, `sites::render_block` (tests only), `sites::hosts_path`.
- Produces:

```rust
pub struct Guard {
    pub token: String,        // 8 hex
    pub pid: u32,             // Heron's PID
    pub marker: PathBuf,      // <dir>/site-guard-<token>.on
    pub alive: PathBuf,       // <dir>/site-guard.alive
    pub hosts: Vec<String>,   // already expanded via sites::host_names
    pub hosts_file: PathBuf,  // sites::hosts_path() in production, a temp file in tests
}
pub enum Job { Start(Guard), Cleanup { hosts_file: PathBuf } }
pub fn check_inputs(job: &Job) -> Result<(), String>;
pub fn sh_script(job: &Job) -> String;   // POSIX sh, macOS + Linux
pub fn ps_script(job: &Job) -> String;   // PowerShell 5.1, Windows
```

The `Start` script runs these steps in order:
1. validate the names; exit 2 on failure;
2. remove all Heron blocks from hosts (this also clears stale ones);
3. append this token's block, built in-script from the names, in the exact format and matching line ending;
4. flush DNS;
5. detach a watcher (sh: `( … ) >/dev/null 2>&1 &`; PowerShell: the elevated process keeps looping itself) and exit 0.

The watcher runs every 2 s:
1. touch `alive`;
2. if `marker` is missing or the PID is dead (sh: `kill -0`; PowerShell: `Get-Process -Id`), remove only this token's block, flush, delete `alive` if no other marker exists, and exit.

`Cleanup` removes all Heron blocks, flushes, and exits.

Write hosts by writing a temp file next to it, then `cat tmp > hosts` (sh) or `[IO.File]::WriteAllText` (PowerShell). This keeps the hosts file's owner and permissions.

- [ ] **Step 1: Write the failing tests.** The sh tests are `#[cfg(unix)]`: they run `sh -c <sh_script>` without elevation against a temp hosts file in a `tempfile`-style dir. Use whatever the existing tests use for temp dirs.
  - `sh_start_matches_rust_reference`. After `Start` with names from `host_names(["x.com"])`, the hosts file equals `sites::apply_block(orig, token, ["x.com"])`, for an LF original and a CRLF original with no final newline.
  - `watcher_removes_block_when_marker_deleted`. Delete the marker; within 6 s the file equals the original.
  - `watcher_cleans_up_when_pid_dies`. Use the PID of a spawned `sleep 30` child, then kill it; within 6 s the file equals the original.
  - `stop_then_start_keeps_new_block`:
    1. start token A;
    2. delete A's marker and immediately start token B;
    3. after 6 s, B's block is present and A's is gone.
  - `script_rejects_bad_host`. `Start` with `hosts = ["x.com; touch /tmp/pwn"]`, bypassing `check_inputs`: the exit code is 2 and the file is unchanged.
  - `check_inputs_rejects_quote_in_path`.
  - `#[cfg(windows)] ps_start_matches_rust_reference`, the same as the sh one, run via `powershell -NoProfile -NonInteractive -Command`.
- [ ] **Step 2: Run** `cargo test site_guard`. Expected: FAIL (missing).
- [ ] **Step 3: Implement** `check_inputs`, `sh_script` and `ps_script`.
  - Values go in as single-quoted literals, which is safe after `check_inputs`.
  - The DNS flush is skipped when an env var `HERON_GUARD_TEST=1` is set. Tests set it.
- [ ] **Step 4: Run** `cargo test site_guard`. Expected: PASS on macOS. The Windows test runs in CI.
- [ ] **Step 5: Commit** `site_guard: inline elevated scripts that write and watch the hosts block`.

---

### Task 3: Elevation per OS

**Files:**
- Create: `src-tauri/src/site_guard/elevate.rs`
- Modify: `src-tauri/Cargo.toml`, only if a `windows` feature is missing: `ShellExecuteExW` is in `Win32_UI_Shell`, which is present; `WaitForSingleObject`/`CloseHandle` may need `Win32_System_Threading`.

**Interfaces:**
- Produces:

```rust
pub enum ElevateError { Denied, Failed(String) }
pub fn run_elevated(job: &Job) -> Result<(), ElevateError>; // blocking; call off the main thread
pub fn applescript_quote(s: &str) -> String;                  // "…" with \ and " escaped
pub fn ps_encoded(script: &str) -> String;                    // base64 of UTF-16LE
```

- macOS: `osascript -e 'do shell script "<sh_script, quoted>" with administrator privileges'`. Exit status with stderr containing `-128` means `Denied`.
- Linux:
  - `pkexec /bin/sh -c <sh_script>`;
  - exit 126 or 127 means `Denied`;
  - `pkexec` missing means `Failed("pkexec not found")`.
- Windows:
  - `ShellExecuteExW`, verb `runas`, file `powershell.exe`, params `-NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand <ps_encoded>`, `SW_HIDE`, `SEE_MASK_NOCLOSEPROCESS`;
  - `ERROR_CANCELLED` (1223) means `Denied`;
  - for `Job::Start`, wait up to 10 s for nothing: the watcher keeps the process alive, so return `Ok` once launched. For `Cleanup`, wait for exit and map a non-zero code to `Failed`.

- [ ] **Step 1: Write the failing tests.**
  - `applescript_quote_escapes`: `applescript_quote(r#"a"b\c"#) == r#""a\"b\\c""#`.
  - `ps_encoded_known_value`: `ps_encoded("dir") == "ZABpAHIA"`.
- [ ] **Step 2: Run the tests.** Expected: FAIL.
- [ ] **Step 3: Implement.** Everything platform-specific goes behind `#[cfg(target_os = …)]`. The two pure functions compile everywhere.
- [ ] **Step 4: Run the full check.** Expected: PASS.
- [ ] **Step 5: Commit** `site_guard: run the guard elevated on macOS, Linux and Windows`.

---

### Task 4: Wire into sessions and startup

**Files:**
- Modify: `src-tauri/src/site_guard/mod.rs` (lifecycle functions)
- Modify: `src-tauri/src/commands.rs` (`start`)
- Modify: `src-tauri/src/runtime.rs` (`step`, `stop_now`)
- Modify: `src-tauri/src/lib.rs` (startup cleanup in `setup`)

**Interfaces:**
- Consumes: `Job`, `Guard`, `run_elevated`, `ElevateError`, `sites::{host_names, new_token, has_block, hosts_path}`, `crate::toast::show(app, String, bool)`.
- Produces:
  - `pub fn begin(app: &AppHandle, dir: &Path, sites: &[String])`:
    - does nothing if `sites` is empty;
    - otherwise creates the marker, then runs `run_elevated(Start)` on a new thread;
    - on `Denied`: deletes the marker, shows the toast `Sites aren't blocked: permission was denied.`;
    - on `Failed(e)`: deletes the marker, logs `heron: site guard failed: {e}`, shows the toast `Sites aren't blocked`.
  - `pub fn end(dir: &Path)` deletes every `site-guard-*.on` in `dir`. It is pure filesystem work and safe to call when idle.
  - `pub fn cleanup_if_stale(app: &AppHandle, dir: &Path)`. If `has_block(read hosts)` and the heartbeat is missing or older than 10 s, it runs `run_elevated(Cleanup)` on a thread and logs failures, with no toast.

- [ ] **Step 1: Write the failing tests** in `runtime.rs` tests, using the existing fake-state helpers:
  - `countdown_end_removes_guard_markers`. Create `site-guard-0a1b2c3d.on` in the state dir, start a 1-minute countdown, `step` past its end. The marker is gone.
  - `stop_now_removes_guard_markers`. Same, ended via `stop_now`.
  - `end_is_noop_when_idle` (in `site_guard`).
- [ ] **Step 2: Run the tests.** Expected: FAIL.
- [ ] **Step 3: Wire it.**
  - Call `site_guard::end(&state.dir)` wherever a session ends: next to `clear_hb` in `step` and `stop_now`, and also when `record` returns false, so the call goes on the `ended.is_some()` branch, not inside the `if record`.
  - In `commands::start`, after `start_now` succeeds, call `site_guard::begin` with a clone of `settings.blocked_sites`.
  - In `setup`, after `init_state`, call `cleanup_if_stale`.

  A crash or quit needs no wiring: the watcher's PID check covers it.
- [ ] **Step 4: Run the full check.** Expected: PASS.
- [ ] **Step 5: Commit** `site_guard: block sites for the length of a session`.

---

### Task 5: Settings UI

**Files:**
- Modify: `src/settings.ts` (new `sitesSection()` rendered right after the apps section and its actions)
- Modify: `src/style.css`, only if existing list and row classes don't fit

**Interfaces:**
- Consumes: `setBlockedSites`, `Settings.blockedSites`, the running state that the settings page already knows (if it doesn't, call `getStatus()` on `settings-shown`).

- [ ] **Step 1: Implement `sitesSection()`.**
  - Elements, top to bottom:
    - `h2.section-title` `Sites to block during focus`;
    - a muted hint, the exact copy;
    - a `ul` styled like the apps list, one row per site with a remove `×` button (aria-label `Remove <site>`);
    - an `input` (placeholder `youtube.com`, `aria-label` `Website`) with an `Add` button. Enter in the input also adds.
  - The input is normalized by Rust: show the returned list. On rejection, show `That doesn't look like a website` in the existing `p.error` style.
  - While a session runs, show the muted `Applies from the next focus session`.
  - Focus stays in the input after Add.
- [ ] **Step 2: Run** `npm run lint && npm run build`. Expected: PASS.
- [ ] **Step 3: Screenshot check** with the scratchpad headless harness (`stats_shots.py` pattern, mocked `get_settings` with 2 sites). Settings light and dark: the section is aligned with the apps section and nothing is clipped.
- [ ] **Step 4: Commit** `settings: sites to block during focus`.

---

### Task 6: Manual verification notes

**Files:**
- Modify: the PR description only (no repo file).

- [ ] **Step 1:** On the Mac, with `npm run tauri dev`:
  1. add `example.com`;
  2. start a stopwatch and approve the password dialog;
  3. `curl -sI https://example.com` fails;
  4. Stop;
  5. within ~3 s it works again, and `/etc/hosts` equals its backup taken before.

  Repeat with Cancel in the dialog: a toast appears and hosts is unchanged.
- [ ] **Step 2:** Check whether Chrome with Secure DNS on honours the block (open `example.com` in a new tab). Record the result. Firefox too if installed.
- [ ] **Step 3:** List what was not verified: Windows UAC, Linux pkexec. Those wait for testers.
