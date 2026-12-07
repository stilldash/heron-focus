//! Sites to block during focus: what the user types, and the marked block
//! Heron owns in the hosts file. Pure functions; `site_guard` mirrors
//! `apply_block` / `remove_block` in its elevated scripts, and its tests
//! compare against these.

use std::path::PathBuf;

pub const INVALID: &str = "That doesn't look like a website";

const OPEN: &str = "# >>> Heron Focus ";
const OPEN_TAIL: &str = " (managed, removed when focus ends)";
const CLOSE: &str = "# <<< Heron Focus ";

/// Turn "https://WWW.YouTube.com/watch?v=1" into "youtube.com".
pub fn normalize_site(input: &str) -> Result<String, String> {
    let mut s = input.trim().to_lowercase();
    if let Some(i) = s.find("://") {
        s = s[i + 3..].to_string();
    }
    if let Some(i) = s.find(['/', '?', '#']) {
        s.truncate(i);
    }
    if let Some(i) = s.rfind(':') {
        s.truncate(i);
    }
    let s = s.strip_prefix("www.").unwrap_or(&s).trim_end_matches('.');
    if s.is_empty() || s.contains(char::is_whitespace) {
        return Err(INVALID.into());
    }
    let host = url::Url::parse(&format!("http://{s}/"))
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .ok_or(INVALID)?;
    if valid_host(&host) {
        Ok(host)
    } else {
        Err(INVALID.into())
    }
}

/// A host name the elevated scripts accept: dotted labels of `[a-z0-9-]`.
pub fn valid_host(h: &str) -> bool {
    h.len() <= 253
        && h.contains('.')
        && h.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// Each site plus its `www.` and `m.` forms (hosts has no wildcards),
/// deduplicated, in input order.
pub fn host_names(sites: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |h: String| {
        if !out.contains(&h) {
            out.push(h);
        }
    };
    for s in sites {
        let base = s
            .strip_prefix("www.")
            .or_else(|| s.strip_prefix("m."))
            .unwrap_or(s);
        push(s.clone());
        if base == s.as_str() {
            push(format!("www.{s}"));
            push(format!("m.{s}"));
        }
    }
    out
}

fn eol(hosts: &str) -> &'static str {
    if hosts.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// The complete block for one session, ending with a line break.
pub fn render_block(token: &str, sites: &[String], crlf: bool) -> String {
    render_hosts(token, &host_names(sites), crlf)
}

/// A block for host names that are already expanded (`host_names`).
pub fn render_hosts(token: &str, hosts: &[String], crlf: bool) -> String {
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut b = format!("{OPEN}{token}{OPEN_TAIL}{nl}");
    for h in hosts {
        b.push_str(&format!("0.0.0.0 {h}{nl}:: {h}{nl}"));
    }
    b.push_str(&format!("{CLOSE}{token}{nl}"));
    b
}

/// The token of an opening line, if it is one of ours.
fn open_token(line: &str) -> Option<&str> {
    let t = line.strip_prefix(OPEN)?.strip_suffix(OPEN_TAIL)?;
    (t.len() == 8 && t.bytes().all(|b| b.is_ascii_hexdigit())).then_some(t)
}

/// Drop Heron blocks: all of them (`None`) or one session's. Everything else
/// is kept byte for byte; an unterminated opening line is left alone. (A file
/// that lacked a final line break keeps the one `apply_block` added.)
pub fn remove_block(hosts: &str, token: Option<&str>) -> String {
    let lines: Vec<&str> = hosts.split_inclusive('\n').collect();
    let mut out = String::with_capacity(hosts.len());
    let mut i = 0;
    while i < lines.len() {
        let bare = lines[i].trim_end_matches(['\r', '\n']);
        if let Some(t) = open_token(bare).filter(|t| token.is_none_or(|w| w == *t)) {
            let close = format!("{CLOSE}{t}");
            if let Some(end) =
                (i + 1..lines.len()).find(|&j| lines[j].trim_end_matches(['\r', '\n']) == close)
            {
                i = end + 1;
                continue;
            }
        }
        out.push_str(lines[i]);
        i += 1;
    }
    out
}

/// Remove every Heron block, then append this session's.
pub fn apply_block(hosts: &str, token: &str, sites: &[String]) -> String {
    let mut out = remove_block(hosts, None);
    let nl = eol(hosts);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(nl);
    }
    out.push_str(&render_block(token, sites, nl == "\r\n"));
    out
}

/// What the site helper writes: every Heron block removed, then one block
/// per live request (token, expanded hosts), in token order. Requests
/// without hosts get no block. Lines Heron didn't write are kept byte for
/// byte, and a second pass changes nothing.
pub fn sync_blocks(hosts: &str, live: &[(String, Vec<String>)]) -> String {
    let mut live: Vec<&(String, Vec<String>)> =
        live.iter().filter(|(_, h)| !h.is_empty()).collect();
    live.sort_by(|a, b| a.0.cmp(&b.0));
    live.dedup_by(|a, b| a.0 == b.0);
    let mut out = remove_block(hosts, None);
    if live.is_empty() {
        return out;
    }
    let nl = eol(hosts);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(nl);
    }
    for (token, names) in live {
        out.push_str(&render_hosts(token, names, nl == "\r\n"));
    }
    out
}

pub fn has_block(hosts: &str) -> bool {
    !block_tokens(hosts).is_empty()
}

/// Tokens of the Heron blocks present, in file order.
pub fn block_tokens(hosts: &str) -> Vec<String> {
    hosts
        .lines()
        .filter_map(|l| open_token(l.trim_end_matches('\r')))
        .map(str::to_string)
        .collect()
}

/// 8 hex chars, unique enough for one machine's sessions.
pub fn new_token() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mix = (nanos as u64) ^ ((std::process::id() as u64) << 20);
    format!("{:08x}", (mix ^ (mix >> 32)) as u32)
}

/// The system hosts file. On Windows from `GetSystemDirectoryW`, never from
/// an environment variable the user controls.
#[cfg(target_os = "windows")]
pub fn hosts_path() -> PathBuf {
    let mut buf = [0u16; 512];
    let n =
        unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf)) }
            as usize;
    let sys = if n > 0 && n < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    } else {
        PathBuf::from("C:\\Windows\\System32")
    };
    sys.join("drivers\\etc\\hosts")
}

#[cfg(not(target_os = "windows"))]
pub fn hosts_path() -> PathBuf {
    PathBuf::from("/etc/hosts")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_site_cases() {
        assert_eq!(
            normalize_site("https://WWW.YouTube.com/watch?v=1").unwrap(),
            "youtube.com"
        );
        assert_eq!(normalize_site("youtube.com:443").unwrap(), "youtube.com");
        assert_eq!(normalize_site("  m.Reddit.com/ ").unwrap(), "m.reddit.com");
        assert_eq!(normalize_site("кто.рф").unwrap(), "xn--j1ail.xn--p1ai");
        for bad in [
            "",
            "a b",
            "; rm -rf /",
            "localhost",
            "-x.com",
            "x..com",
            "http://",
            "x.com'",
        ] {
            assert!(normalize_site(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn host_names_expand_and_dedup() {
        let s = vec![
            "youtube.com".to_string(),
            "www.youtube.com".to_string(),
            "m.vk.com".to_string(),
        ];
        assert_eq!(
            host_names(&s),
            [
                "youtube.com",
                "www.youtube.com",
                "m.youtube.com",
                "m.vk.com"
            ]
        );
    }

    #[test]
    fn apply_then_remove_roundtrips_crlf_no_newline() {
        let orig = "127.0.0.1 localhost\r\n::1 localhost";
        let with = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
        assert!(with.contains("\r\n0.0.0.0 x.com\r\n") && has_block(&with));
        assert_eq!(remove_block(&with, Some("0a1b2c3d")), format!("{orig}\r\n"));
    }

    #[test]
    fn apply_then_remove_roundtrips_lf() {
        let orig = "127.0.0.1 localhost\n";
        let with = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
        assert_eq!(remove_block(&with, None), orig);
    }

    #[test]
    fn remove_only_own_token() {
        let a = apply_block("", "aaaaaaaa", &["x.com".into()]);
        let both = format!("{a}{}", render_block("bbbbbbbb", &["y.com".into()], false));
        let left = remove_block(&both, Some("aaaaaaaa"));
        assert!(left.contains("y.com") && !left.contains("x.com"));
        assert!(!has_block(&remove_block(&both, None)));
        assert_eq!(block_tokens(&both), ["aaaaaaaa", "bbbbbbbb"]);
    }

    #[test]
    fn user_comment_mentioning_heron_kept() {
        let orig = "# Heron Focus is great\n1.2.3.4 heron.local\n";
        let with = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
        assert_eq!(remove_block(&with, None), orig);
        assert!(!has_block(orig));
    }

    #[test]
    fn unterminated_block_left_alone() {
        let orig = "# >>> Heron Focus 0a1b2c3d (managed, removed when focus ends)\n0.0.0.0 x.com\n";
        assert_eq!(remove_block(orig, None), orig);
    }

    #[test]
    fn render_block_exact() {
        assert_eq!(
            render_block("0a1b2c3d", &["x.com".into()], false),
            "# >>> Heron Focus 0a1b2c3d (managed, removed when focus ends)\n\
             0.0.0.0 x.com\n:: x.com\n0.0.0.0 www.x.com\n:: www.x.com\n0.0.0.0 m.x.com\n:: m.x.com\n\
             # <<< Heron Focus 0a1b2c3d\n"
        );
    }

    fn live(items: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        items
            .iter()
            .map(|(t, h)| (t.to_string(), h.iter().map(|s| s.to_string()).collect()))
            .collect()
    }

    #[test]
    fn sync_blocks_one_block_per_live_request() {
        let orig = "127.0.0.1 localhost\n";
        let stale = apply_block(orig, "dddddddd", &["old.com".into()]);
        let got = sync_blocks(
            &stale,
            &live(&[("bbbbbbbb", &["y.com"]), ("aaaaaaaa", &["x.com"])]),
        );
        assert_eq!(
            got,
            format!(
                "{orig}{}{}",
                render_hosts("aaaaaaaa", &["x.com".into()], false),
                render_hosts("bbbbbbbb", &["y.com".into()], false)
            )
        );
        assert_eq!(block_tokens(&got), ["aaaaaaaa", "bbbbbbbb"]);
        assert_eq!(
            sync_blocks(
                &got,
                &live(&[("aaaaaaaa", &["x.com"]), ("bbbbbbbb", &["y.com"])])
            ),
            got
        );
    }

    #[test]
    fn sync_blocks_without_requests_only_strips() {
        let orig = "# mine\r\n1.2.3.4 a.local";
        assert_eq!(sync_blocks(orig, &[]), orig);
        let with = apply_block(orig, "0a1b2c3d", &["x.com".into()]);
        assert_eq!(sync_blocks(&with, &[]), format!("{orig}\r\n"));
        assert_eq!(
            sync_blocks(&with, &live(&[("aaaaaaaa", &[])])),
            format!("{orig}\r\n")
        );
    }

    #[test]
    fn sync_blocks_crlf_and_idempotent() {
        let orig = "127.0.0.1 localhost\r\n::1 localhost";
        let l = live(&[("0a1b2c3d", &["x.com", "www.x.com"])]);
        let once = sync_blocks(orig, &l);
        assert!(
            once.starts_with("127.0.0.1 localhost\r\n::1 localhost\r\n# >>> Heron Focus 0a1b2c3d")
        );
        assert!(once.contains("\r\n:: www.x.com\r\n") && once.ends_with("0a1b2c3d\r\n"));
        assert_eq!(sync_blocks(&once, &l), once);
        assert_eq!(
            once,
            apply_block(orig, "0a1b2c3d", &["x.com".into()])
                .replace(":: m.x.com\r\n", "")
                .replace("0.0.0.0 m.x.com\r\n", "")
        );
    }

    #[test]
    fn token_is_8_hex() {
        let t = new_token();
        assert!(t.len() == 8 && t.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
