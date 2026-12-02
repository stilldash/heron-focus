//! The elevated scripts. They mirror `sites::apply_block` and
//! `sites::remove_block` exactly; the tests hold them to that.
//! Values are spliced in as single-quoted literals, which is safe only after
//! `check_inputs`; the scripts re-check host names themselves anyway.
//! `HERON_GUARD_TEST=1` skips the DNS flush (tests run unprivileged).

use super::{Guard, Job};

const SH_STRIP: &str = r###"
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
write_hosts() { cat "$1" > "$HOSTS" && rm -f "$1"; }
"###;

/// POSIX sh for macOS and Linux.
pub fn sh_script(job: &Job) -> String {
    match job {
        Job::Cleanup { hosts_file } => format!(
            "set -u\nHOSTS='{}'\n{SH_STRIP}\nT=$(mktemp) || exit 1\nstrip '' > \"$T\" && write_hosts \"$T\" && flush\n",
            hosts_file.display()
        ),
        Job::Start(g) => sh_start(g),
    }
}

fn sh_start(g: &Guard) -> String {
    format!(
        r###"set -u
TOKEN='{token}'
HPID='{pid}'
MARKER='{marker}'
ALIVE='{alive}'
HOSTS='{hosts}'
NAMES='{names}'
case "$TOKEN" in ????????) ;; *) exit 2 ;; esac
case "$TOKEN" in *[!0-9a-f]*) exit 2 ;; esac
case "$HPID" in ''|*[!0-9]*) exit 2 ;; esac
for n in $NAMES; do
  case "$n" in -*|*[!a-z0-9.-]*) exit 2 ;; esac
done
{strip}
CR=$(printf '\r')
if grep -q "$CR" "$HOSTS" 2>/dev/null; then NL="$CR
"; else NL="
"; fi
T=$(mktemp) || exit 1
strip '' > "$T" || exit 1
if [ -s "$T" ] && [ "$(tail -c 1 "$T" | od -An -tx1 | tr -d ' \n')" != "0a" ]; then printf '%s' "$NL" >> "$T"; fi
{{
  printf '%s%s' "# >>> Heron Focus $TOKEN (managed, removed when focus ends)" "$NL"
  for n in $NAMES; do printf '0.0.0.0 %s%s:: %s%s' "$n" "$NL" "$n" "$NL"; done
  printf '%s%s' "# <<< Heron Focus $TOKEN" "$NL"
}} >> "$T"
write_hosts "$T" || exit 1
flush
(
  while :; do
    touch "$ALIVE" 2>/dev/null
    if [ ! -e "$MARKER" ] || ! kill -0 "$HPID" 2>/dev/null; then
      W=$(mktemp) && strip "$TOKEN" > "$W" && write_hosts "$W" && flush
      ls "$(dirname "$MARKER")"/site-guard-*.on >/dev/null 2>&1 || rm -f "$ALIVE"
      exit 0
    fi
    sleep 2
  done
) </dev/null >/dev/null 2>&1 &
exit 0
"###,
        token = g.token,
        pid = g.pid,
        marker = g.marker.display(),
        alive = g.alive.display(),
        hosts = g.hosts_file.display(),
        names = g.hosts.join(" "),
        strip = SH_STRIP,
    )
}

const PS_COMMON: &str = r###"
$ErrorActionPreference = 'Stop'
$Open = '# >>> Heron Focus '
$Tail = ' (managed, removed when focus ends)'
function Strip-Heron([string]$text, [string]$want) {
  $parts = [regex]::Matches($text, '[^\n]*\n|[^\n]+') | ForEach-Object { $_.Value }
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
function Read-Hosts { if (Test-Path -LiteralPath $HostsFile) { [IO.File]::ReadAllText($HostsFile) } else { '' } }
function Write-Hosts([string]$text) { [IO.File]::WriteAllText($HostsFile, $text, (New-Object System.Text.UTF8Encoding $false)) }
function Flush { if (-not $env:HERON_GUARD_TEST) { ipconfig /flushdns | Out-Null } }
"###;

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// PowerShell 5.1 for Windows. `Start` keeps running as the watcher.
pub fn ps_script(job: &Job) -> String {
    match job {
        Job::Cleanup { hosts_file } => format!(
            "$HostsFile = {}\n{PS_COMMON}\nWrite-Hosts (Strip-Heron (Read-Hosts) '')\nFlush\n",
            ps_quote(&hosts_file.to_string_lossy())
        ),
        Job::Start(g) => {
            let names = g
                .hosts
                .iter()
                .map(|h| ps_quote(h))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                r###"$Token = {token}
$HPid = {pid}
$Marker = {marker}
$Alive = {alive}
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
while ($true) {{
  try {{ [IO.File]::WriteAllText($Alive, '') }} catch {{ }}
  $gone = -not (Get-Process -Id $HPid -ErrorAction SilentlyContinue)
  if ($gone -or -not (Test-Path -LiteralPath $Marker)) {{
    Write-Hosts (Strip-Heron (Read-Hosts) $Token)
    Flush
    $dir = Split-Path -Parent $Marker
    if (-not (Get-ChildItem -LiteralPath $dir -Filter 'site-guard-*.on' -ErrorAction SilentlyContinue)) {{
      Remove-Item -LiteralPath $Alive -ErrorAction SilentlyContinue
    }}
    exit 0
  }}
  Start-Sleep -Seconds 2
}}
"###,
                token = ps_quote(&g.token),
                pid = g.pid,
                marker = ps_quote(&g.marker.to_string_lossy()),
                alive = ps_quote(&g.alive.to_string_lossy()),
                hosts = ps_quote(&g.hosts_file.to_string_lossy()),
                names = names,
                common = PS_COMMON,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{marker_path, Guard, Job, ALIVE_FILE};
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
            alive: dir.join(ALIVE_FILE),
            hosts: host_names(&sites),
            hosts_file: dir.join("hosts"),
        }
    }

    fn wait_until(mut f: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(8) {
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
        assert!(wait_until(|| g.alive.exists()));
        std::fs::remove_file(&g.marker).unwrap();
        assert!(wait_until(|| std::fs::read_to_string(&g.hosts_file)
            .unwrap()
            == orig
            && !g.alive.exists()));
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
    fn sh_cleanup_removes_all_blocks() {
        let d = TempDir::new().unwrap();
        let orig = "127.0.0.1 localhost\n";
        let stale = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
        let hosts = d.path().join("hosts");
        std::fs::write(&hosts, &stale).unwrap();
        assert_eq!(
            run_sh(&Job::Cleanup {
                hosts_file: hosts.clone()
            }),
            0
        );
        assert_eq!(std::fs::read_to_string(&hosts).unwrap(), orig);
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
            let mut child = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command"])
                .arg(ps_script(&Job::Start(g.clone())))
                .env("HERON_GUARD_TEST", "1")
                .spawn()
                .unwrap();
            let want = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
            assert!(wait_until(|| std::fs::read_to_string(&g.hosts_file)
                .unwrap()
                == want));
            std::fs::remove_file(&g.marker).unwrap();
            let back = crate::sites::remove_block(&want, None);
            assert!(wait_until(|| std::fs::read_to_string(&g.hosts_file)
                .unwrap()
                == back));
            let _ = child.wait();
        }
    }
}
