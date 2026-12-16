//! Pure parsing helpers: Figma URLs, file keys, node ids and ISO 8601 timestamps.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::schema::valid_node_id;

static URL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^https?://").expect("hard-coded regex"));
static FILE_PATH_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"/(?:file|design|proto|board|slides)/([A-Za-z0-9_-]+)").expect("hard-coded regex")
});
static BRANCH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/branch/([A-Za-z0-9_-]+)").expect("hard-coded regex"));
static NODE_QUERY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)[?&]node[-_]id=([^&#]+)").expect("hard-coded regex"));
static KEY_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_-]{1,128}$").expect("regex"));

/// Accept a bare file key or any Figma URL shape (`/file/`, `/design/`, `/proto/`,
/// `/board/`, `/slides/`). A branch URL (`/design/<key>/branch/<branch>/...`)
/// resolves to the branch key, because that is the file the comments live on.
///
/// The result is safe to put in a URL path segment.
pub fn parse_file_key(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if !URL_RE.is_match(trimmed) {
        return if KEY_RE.is_match(trimmed) {
            Ok(trimmed.to_string())
        } else {
            Err(format!(
                "Could not read a file key from \"{}\". Pass a Figma URL like figma.com/design/<key>/... or a bare file key.",
                clip(trimmed, 80)
            ))
        };
    }
    // Look at the path only, so a `?node-id=...` query cannot confuse the match.
    let path = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let Some(caps) = FILE_PATH_RE.captures(path) else {
        return Err(format!(
            "Could not find a file key in \"{}\". Expected a URL like figma.com/design/<key>/... or a bare file key.",
            clip(trimmed, 80)
        ));
    };
    let main_key = caps[1].to_string();
    if let Some(b) = BRANCH_RE.captures(path) {
        return Ok(b[1].to_string());
    }
    Ok(main_key)
}

/// Figma writes node ids as "1:23" in the API but "1-23" in URLs. Accept either.
pub fn normalize_node_id(id: &str) -> String {
    id.trim().replace('-', ":")
}

/// Normalise and validate a node id supplied as a tool argument.
pub fn parse_node_id_arg(input: &str) -> Result<String, String> {
    let id = normalize_node_id(input);
    if valid_node_id(&id) {
        Ok(id)
    } else {
        Err(format!(
            "Invalid node id \"{}\". Use colon format like 132:5 (132-5 from a URL is also accepted).",
            clip(input.trim(), 60)
        ))
    }
}

/// Pull the node id out of a Figma URL (`?node-id=` or `?node_id=`).
///
/// Returns `Ok(None)` for a bare key or a URL without a node id, and an error when
/// the URL carries a node id that is not a valid one.
pub fn parse_node_id_from_url(input: &str) -> Result<Option<String>, String> {
    let trimmed = input.trim();
    if !URL_RE.is_match(trimmed) {
        return Ok(None);
    }
    let Some(caps) = NODE_QUERY_RE.captures(trimmed) else {
        return Ok(None);
    };
    parse_node_id_arg(&percent_decode(&caps[1])).map(Some)
}

/// Minimal percent-decoder. Invalid escapes are kept literally.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Validate an id that is interpolated into a URL path (comment ids).
pub fn path_safe_id(id: &str) -> Result<&str, String> {
    let id = id.trim();
    if !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(id)
    } else {
        Err(format!("Invalid comment id \"{}\".", clip(id, 40)))
    }
}

/// Truncate to at most `max` characters (not bytes), appending "..." when cut.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}...")
    }
}

/// Parse an ISO 8601 timestamp into milliseconds since the Unix epoch.
///
/// Accepts `YYYY-MM-DD` and `YYYY-MM-DDTHH:MM[:SS[.fff]]` followed by `Z`, a
/// `+HH:MM` / `-HH:MM` / `+HHMM` offset, or nothing (read as UTC). `T` may be a space.
pub fn parse_iso8601_millis(input: &str) -> Option<i64> {
    let s = input.trim();
    let (date, rest) = match s.find(['T', 't', ' ']) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let mut dp = date.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: i64 = dp.next()?.parse().ok()?;
    let day: i64 = dp.next()?.parse().ok()?;
    if dp.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if date.split('-').next()?.len() != 4 {
        return None;
    }

    let (mut hour, mut minute, mut second, mut millis, mut offset_min) =
        (0i64, 0i64, 0i64, 0i64, 0i64);
    if let Some(rest) = rest {
        // Split the zone designator off the clock part.
        let (clock, zone) = match rest.find(['Z', 'z', '+', '-']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let mut cp = clock.split(':');
        hour = cp.next()?.parse().ok()?;
        minute = cp.next().map(|m| m.parse().ok()).unwrap_or(Some(0))?;
        if let Some(sec) = cp.next() {
            let (whole, frac) = match sec.split_once('.') {
                Some((w, f)) => (w, f),
                None => (sec, ""),
            };
            second = whole.parse().ok()?;
            if !frac.is_empty() {
                let digits: String = frac.chars().take(3).collect();
                if !digits.chars().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                millis = format!("{digits:0<3}").parse().ok()?;
            }
        }
        if cp.next().is_some() || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        offset_min = match zone {
            "" | "Z" | "z" => 0,
            z => {
                let sign = if z.starts_with('-') { -1 } else { 1 };
                let body = &z[1..];
                let digits: String = body.chars().filter(|c| *c != ':').collect();
                if digits.len() != 2 && digits.len() != 4
                    || !digits.chars().all(|c| c.is_ascii_digit())
                {
                    return None;
                }
                let h: i64 = digits[..2].parse().ok()?;
                let m: i64 = if digits.len() == 4 {
                    digits[2..].parse().ok()?
                } else {
                    0
                };
                sign * (h * 60 + m)
            }
        };
    }

    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset_min * 60;
    Some(secs * 1000 + millis)
}

/// Parse an HTTP-date in the IMF-fixdate form (`Wed, 21 Oct 2026 07:28:00 GMT`)
/// into seconds since the Unix epoch. Used for a `Retry-After` that is not a
/// number of seconds.
pub fn parse_http_date(input: &str) -> Option<i64> {
    let s = input.trim();
    let rest = s.split_once(", ").map(|(_, r)| r).unwrap_or(s);
    let mut parts = rest.split_whitespace();
    let day: i64 = parts.next()?.parse().ok()?;
    let month = match parts.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts.next()?.split(':');
    let hour: i64 = clock.next()?.parse().ok()?;
    let minute: i64 = clock.next()?.parse().ok()?;
    let second: i64 = clock.next()?.parse().ok()?;
    if parts.next()? != "GMT"
        || parts.next().is_some()
        || clock.next().is_some()
        || !(1..=31).contains(&day)
        || !(1000..=9999).contains(&year)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// "2026-08-05T15:36:10.517Z" -> "2026-08-05 15:36". Seconds never mattered.
pub fn short_time(iso: &str) -> String {
    iso.replace('T', " ").chars().take(16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_key_from_every_url_shape() {
        for shape in ["file", "design", "proto", "board", "slides"] {
            let url = format!("https://www.figma.com/{shape}/AbC123xyz/My-File?node-id=1-2");
            assert_eq!(parse_file_key(&url).unwrap(), "AbC123xyz", "{shape}");
        }
        assert_eq!(
            parse_file_key("  https://figma.com/design/KEY9/Name  ").unwrap(),
            "KEY9"
        );
    }

    #[test]
    fn file_key_bare_and_invalid() {
        assert_eq!(parse_file_key("AbC123xyz").unwrap(), "AbC123xyz");
        assert_eq!(parse_file_key(" AbC123xyz\n").unwrap(), "AbC123xyz");
        assert!(parse_file_key("").is_err());
        assert!(parse_file_key("../etc/passwd").is_err());
        assert!(parse_file_key("a/b").is_err());
        assert!(parse_file_key("https://www.figma.com/community/plugin/1").is_err());
        assert!(parse_file_key("not a key!").is_err());
    }

    #[test]
    fn file_key_prefers_branch() {
        assert_eq!(
            parse_file_key("https://www.figma.com/design/MAIN1/branch/BR2/Name?node-id=1-2")
                .unwrap(),
            "BR2"
        );
    }

    #[test]
    fn file_key_ignores_query() {
        // A path-looking query must not be read as the key.
        assert!(parse_file_key("https://figma.com/?next=/design/EVIL/x").is_err());
    }

    #[test]
    fn node_id_from_url_shapes() {
        let u = |q: &str| format!("https://www.figma.com/design/KEY/Name?{q}");
        assert_eq!(
            parse_node_id_from_url(&u("node-id=132-5"))
                .unwrap()
                .as_deref(),
            Some("132:5")
        );
        assert_eq!(
            parse_node_id_from_url(&u("node_id=132-5"))
                .unwrap()
                .as_deref(),
            Some("132:5")
        );
        assert_eq!(
            parse_node_id_from_url(&u("node-id=132%3A5"))
                .unwrap()
                .as_deref(),
            Some("132:5")
        );
        assert_eq!(
            parse_node_id_from_url(&u("node-id=132%3a5"))
                .unwrap()
                .as_deref(),
            Some("132:5")
        );
        assert_eq!(
            parse_node_id_from_url(&u("t=abc&node-id=1-2&m=dev#frag"))
                .unwrap()
                .as_deref(),
            Some("1:2")
        );
        assert_eq!(
            parse_node_id_from_url(&u("Node-Id=7-8"))
                .unwrap()
                .as_deref(),
            Some("7:8")
        );
        assert_eq!(
            parse_node_id_from_url(&u("node-id=I5666-180910%3B1-10515"))
                .unwrap()
                .as_deref(),
            Some("I5666:180910;1:10515")
        );
    }

    #[test]
    fn node_id_missing_bare_or_invalid() {
        assert_eq!(
            parse_node_id_from_url("https://figma.com/design/KEY/Name").unwrap(),
            None
        );
        assert_eq!(parse_node_id_from_url("AbC123xyz").unwrap(), None);
        assert!(parse_node_id_from_url("https://figma.com/design/KEY/N?node-id=abc").is_err());
    }

    #[test]
    fn node_id_arg_forms() {
        assert_eq!(parse_node_id_arg("132-5").unwrap(), "132:5");
        assert_eq!(parse_node_id_arg("132:5").unwrap(), "132:5");
        assert!(parse_node_id_arg("").is_err());
        assert!(parse_node_id_arg("a:b").is_err());
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%3Ab"), "a:b");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%3"), "%3");
    }

    #[test]
    fn iso_timestamps() {
        assert_eq!(parse_iso8601_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601_millis("1970-01-02"), Some(86_400_000));
        assert_eq!(
            parse_iso8601_millis("2026-08-05T15:36:10.517Z"),
            Some(1_785_944_170_517)
        );
        assert_eq!(
            parse_iso8601_millis("2026-08-05T17:36:10.517+02:00"),
            parse_iso8601_millis("2026-08-05T15:36:10.517Z")
        );
        assert_eq!(
            parse_iso8601_millis("2026-08-05T10:36:10-0500"),
            parse_iso8601_millis("2026-08-05T15:36:10Z")
        );
        assert_eq!(
            parse_iso8601_millis("2026-08-05T15:36"),
            parse_iso8601_millis("2026-08-05T15:36:00Z")
        );
        assert!(parse_iso8601_millis("yesterday").is_none());
        assert!(parse_iso8601_millis("2026-13-01").is_none());
        assert!(parse_iso8601_millis("2026-08-05T25:00:00Z").is_none());
    }

    #[test]
    fn http_dates() {
        assert_eq!(parse_http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(
            parse_http_date("Wed, 21 Oct 2026 07:28:00 GMT").map(|s| s * 1000),
            parse_iso8601_millis("2026-10-21T07:28:00Z")
        );
        assert!(parse_http_date("120").is_none());
        assert!(parse_http_date("Wed, 21 Foo 2026 07:28:00 GMT").is_none());
        assert!(parse_http_date("Wed, 21 Oct 2026 07:28:00 PST").is_none());
        assert!(parse_http_date("").is_none());
    }

    #[test]
    fn short_time_trims() {
        assert_eq!(short_time("2026-08-05T15:36:10.517Z"), "2026-08-05 15:36");
    }

    #[test]
    fn clip_counts_chars() {
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("abcdef", 3), "abc...");
        assert_eq!(clip("ééé", 2), "éé...");
    }

    #[test]
    fn path_safe_ids() {
        assert_eq!(path_safe_id(" 123 ").unwrap(), "123");
        assert!(path_safe_id("1/2").is_err());
        assert!(path_safe_id("").is_err());
    }
}
