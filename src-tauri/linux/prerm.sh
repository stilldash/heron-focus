#!/bin/sh
# Generated from src-tauri/src/site_guard/helper_script.rs by its tests; don't edit.
case "${1:-}" in remove|purge|0) ;; *) exit 0 ;; esac
(
set -u
PATH=/usr/sbin:/usr/bin:/sbin:/bin
if command -v systemctl >/dev/null 2>&1; then
  systemctl disable --now heron-focus-helper.service >/dev/null 2>&1
  rm -f '/etc/systemd/system/heron-focus-helper.service'
  systemctl daemon-reload >/dev/null 2>&1
else
  rm -f '/etc/systemd/system/heron-focus-helper.service'
fi
rm -rf '/var/lib/heron-focus' '/usr/lib/heron-focus' '/usr/local/lib/heron-focus'
HOSTS='/etc/hosts'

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

remove ''
flush
exit 0
) || true
exit 0
