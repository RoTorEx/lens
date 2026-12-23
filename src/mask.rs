//! Hides values that look like keys before any text from a log is shown.
//!
//! The rules look for known key formats, for values next to words such as
//! `password`, and for long random strings. They can miss a key, and the page
//! says so.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

pub const HIDDEN: &str = "████████";

/// `(pattern, group that holds the value)`; group 0 is the whole match.
static RULES: LazyLock<Vec<(Regex, usize)>> = LazyLock::new(|| {
    [
        // Private keys, also inside a JSON string and without an end.
        (
            r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----([\s\S]*?)(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|\z)",
            1,
        ),
        (r"AGE-SECRET-KEY-1[A-Z0-9]+", 0),
        // Formats that a service gives its keys.
        (r"\b(?:sk|pk|rk)[-_][A-Za-z0-9_-]{16,}", 0),
        (r"\b(?:gh[pousr]|github_pat|glpat|glrt|npm|hf|lin_api|lin_oauth|dop_v1|doo_v1|shpat|shpss|sbp|whsec|xai|gsk|figd|ntn|secret|tskey|pypi|PMAK|dapi|rubygems|SG|vercel|nvapi|r8|tvly|pplx|ATATT|ATCTT|EAA)[-_.A-Za-z0-9]*[-_.][A-Za-z0-9_.=-]{12,}|\b(?:gh[pousr]_|npm_|hf_|r8_|gsk_|dapi|ATATT|EAA)[A-Za-z0-9_-]{20,}", 0),
        (r"\bxox[a-z]-[A-Za-z0-9-]{8,}|\bxapp-[A-Za-z0-9-]{8,}", 0),
        (r"\b(?:AKIA|ASIA|AROA|AIDA)[0-9A-Z]{16}\b", 0),
        (r"\bAIza[0-9A-Za-z_-]{30,}|\bya29\.[0-9A-Za-z_-]{16,}|\bGOCSPX-[0-9A-Za-z_-]{16,}", 0),
        (r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)*", 0),
        (r"\b[0-9]{8,10}:[A-Za-z0-9_-]{35}\b", 0),
        (r"hooks\.slack\.com/services/([A-Za-z0-9/]+)", 1),
        // Sign-in headers, and a password inside a URL.
        (
            r#"(?i)\b(?:authorization|proxy-authorization)\\*["']?\s*[:=]\s*\\*["']?((?:(?:bearer|basic|token|digest|apikey)\s+)?[^\s"'\\,;]+)"#,
            1,
        ),
        (r"(?i)\b(?:bearer|basic)\s+([A-Za-z0-9._~+/=-]{12,})", 1),
        (r#"(?i)\b(?:set-)?cookie\\*["']?\s*[:=]\s*\\*["']?([^"'\r\n\\]{4,})"#, 1),
        (r#"[A-Za-z][A-Za-z0-9+.-]*://[^\s/:@"']*:([^\s/@"']+)@"#, 1),
        (r#"(?:^|\s)(?:-u|--user)[= ]\s*["']?[^\s:"']+:([^\s"']+)"#, 1),
        // name = value, "name": "value", --name value.
        (
            r#"(?i)(?:api[_-]?key|apikey|access[_-]?key(?:[_-]?id)?|account[_-]?key|secret[_-]?key|private[_-]?key|signing[_-]?key|encryption[_-]?key|master[_-]?key|service[_-]?role[_-]?key|anon[_-]?key|license[_-]?key|auth[_-]?key|token|secret|password|passwd|passphrase|passcode|pwd|credentials?|session[_-]?id|csrf|x-api-key|_auth)\\*["'`]?\s*(?:=>|:=|[:=])\s*(?:\\*["'`])?([^\s"'`\\,;&<>(){}\[\]]{4,})"#,
            1,
        ),
        (
            r#"(?i)(?:api[_-]?key|access[_-]?key|secret[_-]?key|private[_-]?key|token|secret|password|passwd|passphrase|pwd)\\*["'`]?\s*(?:=>|:=|[:=])\s*\\*["'`]([^"'`\r\n\\]{4,})"#,
            1,
        ),
        (
            r#"(?i)--?[a-z-]*(?:api-key|access-key|secret-key|token|secret|password|passwd|passphrase)\s+["']?([^\s"'-][^\s"']{3,})"#,
            1,
        ),
        (r#"(?i)\bIDENTIFIED BY\s+["']([^"']+)["']"#, 1),
    ]
    .into_iter()
    .map(|(pattern, group)| (Regex::new(pattern).expect("mask pattern"), group))
    .collect()
});

static LONG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9+/_-]{32,}={0,2}").expect("mask pattern"));

/// A name or a placeholder instead of a value.
fn harmless(value: &str) -> bool {
    value.starts_with(['$', '%', '*', '█'])
        || value.starts_with("process.env")
        || value.starts_with("os.environ")
        || value.starts_with("env.")
        || matches!(
            value.to_ascii_lowercase().as_str(),
            "null" | "none" | "true" | "false" | "undefined" | "string" | "required" | "optional"
        )
}

/// Long strings that mix cases and digits like random data. Paths and
/// ordinary names do not; hexadecimal digests are left alone.
fn random(text: &str) -> bool {
    let count = |f: fn(char) -> bool| text.chars().filter(|&c| f(c)).count();
    let digits = count(|c| c.is_ascii_digit());
    let upper = count(|c| c.is_ascii_uppercase());
    let lower = count(|c| c.is_ascii_lowercase());
    let marks = count(|c| matches!(c, '/' | '_' | '-'));
    if digits < 3 || upper < 4 || lower < 4 || marks * 10 > text.len() {
        return false;
    }
    let mut seen = [0_u32; 128];
    text.bytes().for_each(|b| seen[usize::from(b & 127)] += 1);
    let entropy: f64 = seen
        .iter()
        .filter(|&&n| n > 0)
        .map(|&n| {
            let share = f64::from(n) / text.len() as f64;
            -share * share.log2()
        })
        .sum();
    entropy > 4.2
}

/// The text with key-like values replaced, and how many there were.
pub fn mask(text: &str) -> (String, usize) {
    let mut found: Vec<Range<usize>> = Vec::new();
    for (rule, group) in RULES.iter() {
        found.extend(
            rule.captures_iter(text)
                .filter_map(|m| m.get(*group))
                .filter(|m| !m.is_empty() && !harmless(m.as_str()))
                .map(|m| m.range()),
        );
    }
    found.extend(
        LONG.find_iter(text)
            .filter(|m| random(m.as_str()))
            .map(|m| m.range()),
    );
    found.sort_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
    let mut out = String::with_capacity(text.len());
    let (mut at, mut hidden) = (0, 0);
    for range in found {
        if range.start >= at {
            out.push_str(&text[at..range.start]);
            out.push_str(HIDDEN);
            hidden += 1;
        }
        // Overlapping matches hide everything they cover together.
        at = at.max(range.end);
    }
    out.push_str(&text[at..]);
    (out, hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Invented values, built from parts so that no scanner takes this file
    /// for a leak.
    fn body(n: usize) -> String {
        "aB3dE5fG7hJ9kL1mN2pQ4rS6tU8vW0xY".repeat(3)[..n].to_owned()
    }

    #[test]
    fn known_formats_and_named_values_are_hidden() {
        let key = body(36);
        for (text, secret) in [
            (
                format!("curl -H \"Authorization: Bearer {key}\" https://api.example.com"),
                key.clone(),
            ),
            (format!("export ORCHARD_API_KEY={key}"), key.clone()),
            (
                format!("{{\"password\": \"plum tree 42\", \"id\": \"{}\"}}", 7),
                "plum tree 42".into(),
            ),
            (format!("{{\\\"token\\\": \\\"{key}\\\"}}"), key.clone()),
            (format!("found {}{key} in notes", "ghp_"), key.clone()),
            (format!("found {}{} here", "sk-", body(40)), body(40)),
            (
                format!("{}{} is old", "AKIA", "ABCDEFGH12345678"),
                "ABCDEFGH12345678".into(),
            ),
            (
                format!(
                    "git clone https://dev:{}@code.example.com/x.git",
                    "plumtree"
                ),
                "plumtree".into(),
            ),
            (
                format!("tool --token {} run", "plumtree9"),
                "plumtree9".into(),
            ),
            (
                format!("curl {} dev:{} https://x.example", "-u", "plumtree"),
                "plumtree".into(),
            ),
            (format!("Cookie: a={}; b=2", "plum"), "plum".into()),
            (
                format!("{}.{}.{}", "eyJhbGciOiJ", body(20), body(24)),
                body(20),
            ),
            (format!("value {}", body(48)), body(48)),
            (
                format!(
                    "-----BEGIN {}-----\n{key}\n-----END {}-----",
                    "PRIVATE KEY", "PRIVATE KEY"
                ),
                key.clone(),
            ),
            (
                format!("-----BEGIN {}-----\n{key}", "OPENSSH PRIVATE KEY"),
                key.clone(),
            ),
            (format!("db: password = {}", "123456"), "123456".into()),
        ] {
            let (masked, hidden) = mask(&text);
            assert!(!masked.contains(&secret), "still visible: {masked}");
            assert!(masked.contains(HIDDEN) && hidden > 0, "{masked}");
        }
    }

    #[test]
    fn ordinary_text_stays_readable() {
        for text in [
            "git diff main -- src/harvest_log.ts",
            "input_tokens: 48213, output_tokens: 120",
            "commit 3c14190f0b7a3e5d9c2b4a6f8e1d0c3b5a7f9e2d",
            "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "token = $ORCHARD_TOKEN",
            "/Users/dev/Projects/Orchard/apps/web/src/components/HarvestLogTable2026.tsx",
            "id 6f1c2b1e-5d0a-4a7e-9d8f-0a1b2c3d4e5f",
            "the secret of a good plum is patience",
        ] {
            assert_eq!(mask(text), (text.to_owned(), 0));
        }
    }

    #[test]
    fn overlapping_matches_leave_nothing_between() {
        let key = body(40);
        let (masked, _) = mask(&format!(
            "Authorization: Bearer sk-{key}, password=\"{key}\""
        ));
        assert!(!masked.contains(&key[..6]) && !masked.contains(&key[34..]));
    }
}
