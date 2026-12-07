//! The elevated scripts. They mirror `sites::apply_block` and
//! `sites::remove_block` exactly; the tests hold them to that.
//! Values are spliced in as single-quoted literals, which is safe only after
//! `check_inputs`; the scripts re-check them anyway.
//! `HERON_GUARD_TEST=1` skips the DNS flush (tests run unprivileged).
//! Writes keep the hosts file's inode and permissions (truncate, then write),
//! so a power loss mid-write can leave it short; it is a few hundred bytes.

use super::{Guard, Job};

pub(super) const SH_COMMON: &str = r###"
strip() { # $1: token to remove, empty for all Heron blocks; writes stdout
  nofinal=0
  if [ -s "$HOSTS" ] && [ "$(tail -c 1 "$HOSTS" | od -An -tx1 | tr -d ' \n')" != "0a" ]; then nofinal=1; fi
  awk -v want="$1" -v nofinal="$nofinal" '
    function bare(s) { sub(/\r$/, "", s); return s }
    function tok(s,   t) {
      s = bare(s)
      if (substr(s, 1, 18) != "# >>> Heron Focus ") return ""
      t = substr(s, 19, 8)
      if (length(s) != 26 + length(" (managed, removed when focus ends)")) return ""
      if (substr(s, 27) != " (managed, removed when focus ends)") return ""
      if (t !~ /^[0-9a-f]+$/ || length(t) != 8) return ""
      if (want != "" && t != want) return ""
      return t
    }
    { line[NR] = $0 }
    END {
      n = 0
      for (i = 1; i <= NR; i++) {
        t = tok(line[i])
        if (t != "") {
          for (j = i + 1; j <= NR; j++) if (bare(line[j]) == "# <<< Heron Focus " t) break
          if (j <= NR) { i = j; continue }
        }
        out[++n] = line[i]; src[n] = i
      }
      for (k = 1; k <= n; k++) {
        if (k == n && nofinal == 1 && src[k] == NR) printf "%s", out[k]
        else printf "%s\n", out[k]
      }
    }' "$HOSTS"
}
flush() {
  [ -n "${HERON_GUARD_TEST:-}" ] && return 0
  if [ "$(uname)" = Darwin ]; then
    dscacheutil -flushcache; killall -HUP mDNSResponder
  elif command -v resolvectl >/dev/null 2>&1; then
    resolvectl flush-caches
  fi
  return 0
}
# Scratch files sit next to the hosts file (root-owned /etc), never in a
# user-writable $TMPDIR another process could swap them in.
tmpf() { mktemp "$HOSTS.heron.XXXXXX"; }
write_hosts() { cat "$1" > "$HOSTS" && rm -f "$1"; }
# One read-modify-write of the hosts file at a time across Heron scripts.
lock() {
  i=0
  while ! mkdir "$HOSTS.heron-lock" 2>/dev/null; do
    i=$((i + 1)); [ "$i" -ge 50 ] && return 0; sleep 0.1
  done
}
unlock() { rmdir "$HOSTS.heron-lock" 2>/dev/null; return 0; }
# Rewrite the hosts file without one block ($1, or all when empty).
remove() {
  lock
  W=$(tmpf) || { unlock; return 1; }
  if strip "$1" > "$W" && write_hosts "$W"; then unlock; return 0; fi
  rm -f "$W"; unlock; return 1
}
"###;

/// POSIX sh for macOS and Linux.
pub fn sh_script(job: &Job) -> String {
    match job {
        Job::Cleanup { hosts_file, tokens } => format!(
            r###"set -u
HOSTS='{hosts}'
TOKENS='{tokens}'
for t in $TOKENS; do
  case "$t" in ????????) ;; *) exit 2 ;; esac
  case "$t" in *[!0-9a-f]*) exit 2 ;; esac
done
{common}
for t in $TOKENS; do remove "$t" || exit 1; done
flush
"###,
            hosts = hosts_file.display(),
            tokens = tokens.join(" "),
            common = SH_COMMON,
        ),
        Job::Start(g) => sh_start(g),
        Job::InstallHelper if cfg!(target_os = "macos") => super::helper_script::install_sh_macos(),
        Job::InstallHelper => {
            super::helper_script::install_sh_linux(super::helper::LINUX_HELPER_PATHS[1])
        }
        Job::UninstallHelper if cfg!(target_os = "macos") => {
            super::helper_script::uninstall_sh_macos()
        }
        Job::UninstallHelper => super::helper_script::uninstall_sh_linux(),
    }
}

fn sh_start(g: &Guard) -> String {
    format!(
        r###"set -u
TOKEN='{token}'
HPID='{pid}'
MARKER='{marker}'
HOSTS='{hosts}'
NAMES='{names}'
case "$TOKEN" in ????????) ;; *) exit 2 ;; esac
case "$TOKEN" in *[!0-9a-f]*) exit 2 ;; esac
case "$HPID" in ''|*[!0-9]*) exit 2 ;; esac
for n in $NAMES; do
  case "$n" in -*|*[!a-z0-9.-]*) exit 2 ;; esac
done
{common}
CR=$(printf '\r')
if grep -q "$CR\$" "$HOSTS" 2>/dev/null; then NL="$CR
"; else NL="
"; fi
lock
T=$(tmpf) || {{ unlock; exit 1; }}
if ! strip '' > "$T"; then rm -f "$T"; unlock; exit 1; fi
if [ -s "$T" ] && [ "$(tail -c 1 "$T" | od -An -tx1 | tr -d ' \n')" != "0a" ]; then printf '%s' "$NL" >> "$T"; fi
{{
  printf '%s%s' "# >>> Heron Focus $TOKEN (managed, removed when focus ends)" "$NL"
  for n in $NAMES; do printf '0.0.0.0 %s%s:: %s%s' "$n" "$NL" "$n" "$NL"; done
  printf '%s%s' "# <<< Heron Focus $TOKEN" "$NL"
}} >> "$T"
if ! write_hosts "$T"; then rm -f "$T"; unlock; exit 1; fi
unlock
flush
(
  tries=0
  while :; do
    if [ ! -e "$MARKER" ] || ! kill -0 "$HPID" 2>/dev/null; then
      if remove "$TOKEN"; then flush; exit 0; fi
      tries=$((tries + 1)); [ "$tries" -ge 300 ] && exit 1
    fi
    sleep 2
  done
) </dev/null >/dev/null 2>&1 &
exit 0
"###,
        token = g.token,
        pid = g.pid,
        marker = g.marker.display(),
        hosts = g.hosts_file.display(),
        names = g.hosts.join(" "),
        common = SH_COMMON,
    )
}

pub(super) const PS_COMMON: &str = r###"
$ErrorActionPreference = 'Stop'
$Open = '# >>> Heron Focus '
$Tail = ' (managed, removed when focus ends)'
# Latin-1 maps every byte to one char, so the file round-trips byte for byte.
$Latin1 = [Text.Encoding]::GetEncoding(28591)
function Strip-Heron([string]$text, [string]$want) {
  $parts = @([regex]::Matches($text, '[^\n]*\n|[^\n]+') | ForEach-Object { $_.Value })
  $sb = New-Object System.Text.StringBuilder
  $i = 0
  while ($i -lt $parts.Count) {
    $bare = $parts[$i].TrimEnd("`r", "`n")
    $t = $null
    if ($bare.StartsWith($Open) -and $bare.EndsWith($Tail) -and $bare.Length -eq ($Open.Length + 8 + $Tail.Length)) {
      $c = $bare.Substring($Open.Length, 8)
      if ($c -cmatch '^[0-9a-f]{8}$' -and ($want -eq '' -or $c -eq $want)) { $t = $c }
    }
    if ($t) {
      $end = -1
      for ($j = $i + 1; $j -lt $parts.Count; $j++) {
        if ($parts[$j].TrimEnd("`r", "`n") -eq ('# <<< Heron Focus ' + $t)) { $end = $j; break }
      }
      if ($end -ge 0) { $i = $end + 1; continue }
    }
    [void]$sb.Append($parts[$i]); $i++
  }
  $sb.ToString()
}
function Read-Hosts { if (Test-Path -LiteralPath $HostsFile) { $Latin1.GetString([IO.File]::ReadAllBytes($HostsFile)) } else { '' } }
function Write-Hosts([string]$text) { [IO.File]::WriteAllBytes($HostsFile, $Latin1.GetBytes($text)) }
function Flush { if (-not $env:HERON_GUARD_TEST) { ipconfig /flushdns | Out-Null } }
"###;

pub(super) fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn ps_list(items: &[String]) -> String {
    items
        .iter()
        .map(|h| ps_quote(h))
        .collect::<Vec<_>>()
        .join(",")
}

/// PowerShell 5.1 for Windows. `Start` keeps running as the watcher.
pub fn ps_script(job: &Job) -> String {
    match job {
        Job::InstallHelper => super::helper_script::install_ps(),
        Job::UninstallHelper => super::helper_script::uninstall_ps(),
        Job::Cleanup { hosts_file, tokens } => format!(
            r###"$HostsFile = {hosts}
$Tokens = @({tokens})
foreach ($t in $Tokens) {{ if ($t -cnotmatch '^[0-9a-f]{{8}}$') {{ exit 2 }} }}
{common}
$text = Read-Hosts
foreach ($t in $Tokens) {{ $text = Strip-Heron $text $t }}
Write-Hosts $text
Flush
"###,
            hosts = ps_quote(&hosts_file.to_string_lossy()),
            tokens = ps_list(tokens),
            common = PS_COMMON,
        ),
        Job::Start(g) => format!(
            r###"$Token = {token}
$HPid = {pid}
$Marker = {marker}
$HostsFile = {hosts}
$Names = @({names})
if ($Token -cnotmatch '^[0-9a-f]{{8}}$') {{ exit 2 }}
foreach ($n in $Names) {{ if ($n -cnotmatch '^[a-z0-9.-]+$' -or $n.StartsWith('-')) {{ exit 2 }} }}
{common}
$orig = Read-Hosts
$nl = if ($orig.Contains("`r`n")) {{ "`r`n" }} else {{ "`n" }}
$out = Strip-Heron $orig ''
if ($out.Length -gt 0 -and -not $out.EndsWith("`n")) {{ $out += $nl }}
$out += $Open + $Token + $Tail + $nl
foreach ($n in $Names) {{ $out += "0.0.0.0 $n$nl" + ":: $n$nl" }}
$out += '# <<< Heron Focus ' + $Token + $nl
Write-Hosts $out
Flush
$tries = 0
while ($true) {{
  $gone = -not (Get-Process -Id $HPid -ErrorAction SilentlyContinue)
  if ($gone -or -not (Test-Path -LiteralPath $Marker)) {{
    try {{
      Write-Hosts (Strip-Heron (Read-Hosts) $Token)
      Flush
      exit 0
    }} catch {{
      $tries++
      if ($tries -ge 300) {{ exit 1 }}
    }}
  }}
  Start-Sleep -Seconds 2
}}
"###,
            token = ps_quote(&g.token),
            pid = g.pid,
            marker = ps_quote(&g.marker.to_string_lossy()),
            hosts = ps_quote(&g.hosts_file.to_string_lossy()),
            names = ps_list(&g.hosts),
            common = PS_COMMON,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{marker_path, Guard, Job};
    use super::*;
    use crate::sites::{apply_block, host_names};
    use std::path::Path;
    use std::time::{Duration, Instant};
    use tempfile::TempDir;

    fn guard(dir: &Path, token: &str, pid: u32, sites: &[&str]) -> Guard {
        let sites: Vec<String> = sites.iter().map(|s| s.to_string()).collect();
        Guard {
            token: token.into(),
            pid,
            marker: marker_path(dir, token),
            hosts: host_names(&sites),
            hosts_file: dir.join("hosts"),
        }
    }

    fn wait_until(f: impl FnMut() -> bool) -> bool {
        wait_until_for(8, f)
    }

    fn wait_until_for(secs: u64, mut f: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(secs) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        false
    }

    #[cfg(unix)]
    fn run_sh(job: &Job) -> i32 {
        std::process::Command::new("sh")
            .arg("-c")
            .arg(sh_script(job))
            .env("HERON_GUARD_TEST", "1")
            .status()
            .unwrap()
            .code()
            .unwrap_or(-1)
    }

    #[cfg(unix)]
    fn start(dir: &Path, token: &str, pid: u32) -> Guard {
        let g = guard(dir, token, pid, &["x.com"]);
        std::fs::write(&g.marker, "").unwrap();
        assert_eq!(run_sh(&Job::Start(g.clone())), 0);
        g
    }

    #[cfg(unix)]
    #[test]
    fn sh_start_matches_rust_reference() {
        for orig in [
            "127.0.0.1 localhost\n",
            "127.0.0.1 localhost\r\n::1 localhost",
            "",
        ] {
            let d = TempDir::new().unwrap();
            std::fs::write(d.path().join("hosts"), orig).unwrap();
            let g = start(d.path(), "0a1b2c3d", std::process::id());
            let got = std::fs::read_to_string(&g.hosts_file).unwrap();
            assert_eq!(
                got,
                apply_block(orig, "0a1b2c3d", &["x.com".into()]),
                "{orig:?}"
            );
            std::fs::remove_file(&g.marker).unwrap();
            let back = crate::sites::remove_block(&got, None);
            assert!(wait_until(|| std::fs::read_to_string(&g.hosts_file)
                .unwrap()
                == back));
        }
    }

    #[cfg(unix)]
    #[test]
    fn watcher_removes_block_when_marker_deleted() {
        let d = TempDir::new().unwrap();
        let orig = "127.0.0.1 localhost\n";
        std::fs::write(d.path().join("hosts"), orig).unwrap();
        let g = start(d.path(), "0a1b2c3d", std::process::id());
        std::fs::remove_file(&g.marker).unwrap();
        assert!(wait_until(|| std::fs::read_to_string(&g.hosts_file)
            .unwrap()
            == orig));
        // No scratch file or lock left next to the hosts file.
        let left: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("hosts."))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[cfg(unix)]
    #[test]
    fn watcher_cleans_up_when_pid_dies() {
        let d = TempDir::new().unwrap();
        let orig = "127.0.0.1 localhost\n";
        std::fs::write(d.path().join("hosts"), orig).unwrap();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let g = start(d.path(), "0a1b2c3d", child.id());
        assert!(std::fs::read_to_string(&g.hosts_file)
            .unwrap()
            .contains("x.com"));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(wait_until(|| std::fs::read_to_string(&g.hosts_file)
            .unwrap()
            == orig));
        let _ = std::fs::remove_file(&g.marker);
    }

    #[cfg(unix)]
    #[test]
    fn stop_then_start_keeps_new_block() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("hosts"), "127.0.0.1 localhost\n").unwrap();
        let a = start(d.path(), "aaaaaaaa", std::process::id());
        std::fs::remove_file(&a.marker).unwrap();
        let b = start(d.path(), "bbbbbbbb", std::process::id());
        std::thread::sleep(Duration::from_secs(5));
        let now = std::fs::read_to_string(&b.hosts_file).unwrap();
        assert!(now.contains("Heron Focus bbbbbbbb") && !now.contains("Heron Focus aaaaaaaa"));
        std::fs::remove_file(&b.marker).unwrap();
        assert!(wait_until(|| !std::fs::read_to_string(&b.hosts_file)
            .unwrap()
            .contains("Heron")));
    }

    #[cfg(unix)]
    #[test]
    fn script_rejects_bad_host() {
        let d = TempDir::new().unwrap();
        let orig = "127.0.0.1 localhost\n";
        std::fs::write(d.path().join("hosts"), orig).unwrap();
        let mut g = guard(d.path(), "0a1b2c3d", std::process::id(), &["x.com"]);
        g.hosts = vec!["x.com;touch".into(), "/tmp/pwn".into()];
        std::fs::write(&g.marker, "").unwrap();
        assert_eq!(run_sh(&Job::Start(g.clone())), 2);
        assert_eq!(std::fs::read_to_string(&g.hosts_file).unwrap(), orig);
    }

    #[cfg(unix)]
    #[test]
    fn sh_cleanup_removes_only_named_blocks() {
        let d = TempDir::new().unwrap();
        let orig = "127.0.0.1 localhost\n";
        let stale = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
        let live = crate::sites::render_block("bbbbbbbb", &["y.com".into()], false);
        let hosts = d.path().join("hosts");
        std::fs::write(&hosts, format!("{stale}{live}")).unwrap();
        assert_eq!(
            run_sh(&Job::Cleanup {
                hosts_file: hosts.clone(),
                tokens: vec!["0a1b2c3d".into()],
            }),
            0
        );
        assert_eq!(
            std::fs::read_to_string(&hosts).unwrap(),
            format!("{orig}{live}")
        );
    }

    #[cfg(windows)]
    #[test]
    fn ps_start_matches_rust_reference() {
        for orig in [
            "127.0.0.1 localhost\n",
            "127.0.0.1 localhost\r\n::1 localhost",
        ] {
            let d = TempDir::new().unwrap();
            std::fs::write(d.path().join("hosts"), orig).unwrap();
            let g = guard(d.path(), "0a1b2c3d", std::process::id(), &["x.com"]);
            std::fs::write(&g.marker, "").unwrap();
            // Same transport as production: -EncodedCommand, so the command
            // line can't mangle the script's quotes.
            let mut child = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                ])
                .arg("-EncodedCommand")
                .arg(super::super::ps_encoded(&ps_script(&Job::Start(g.clone()))))
                .env("HERON_GUARD_TEST", "1")
                .spawn()
                .unwrap();
            let read = || std::fs::read_to_string(&g.hosts_file).unwrap_or_default();
            let want = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
            let ok = wait_until_for(30, || read() == want);
            assert!(ok, "start: {:?}", read());
            std::fs::remove_file(&g.marker).unwrap();
            let back = crate::sites::remove_block(&want, None);
            let ok = wait_until_for(30, || read() == back);
            assert!(ok, "end: {:?}", read());
            let _ = child.wait();
        }
    }
}
