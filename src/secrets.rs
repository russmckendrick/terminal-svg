//! Spotting things in a recording that look like credentials.
//!
//! A rendered SVG carries its whole recording, so a token that flashed past
//! goes wherever the SVG does. This is a safety net for known formats, not
//! a guarantee: a password with no recognisable shape goes unnoticed.

use regex_lite::Regex;

use crate::anim::{self, AnimOptions};
use crate::cast::{Event, EventData, Header};
use crate::edit::VisibleText;

/// (what it is, pattern). The patterns are ordinary `edit --redact` ones.
const PATTERNS: &[(&str, &str)] = &[
    ("GitHub token", r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
    ("GitHub token", r"\bgithub_pat_[A-Za-z0-9_]{20,}"),
    ("GitLab token", r"\bglpat-[A-Za-z0-9_-]{20,}"),
    ("AWS access key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
    ("Anthropic API key", r"\bsk-ant-[A-Za-z0-9_-]{20,}"),
    ("OpenAI API key", r"\bsk-(?:proj-)?[A-Za-z0-9_-]{32,}"),
    ("Google API key", r"\bAIza[0-9A-Za-z_-]{35}"),
    ("Slack token", r"\bxox[abeoprs]-[A-Za-z0-9-]{10,}"),
    ("Stripe key", r"\b[rs]k_live_[A-Za-z0-9]{16,}"),
    ("npm token", r"\bnpm_[A-Za-z0-9]{36}"),
    // The body too, so masking leaves nothing usable behind.
    (
        "private key",
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----(?:[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----|[\sA-Za-z0-9+/=]*)",
    ),
    (
        "JSON web token",
        r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    ),
    (
        "password in a URL",
        r"\b[a-z][a-z0-9+.-]*://[^\s/:@*]+:[^\s/@*]{3,}@",
    ),
    (
        "secret in a variable",
        r#"\b[A-Z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|API_?KEY)[A-Z0-9_]*=["']?[^\s"'$*]{8,}"#,
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub kind: &'static str,
    /// Seconds into the recording.
    pub time: f64,
    /// Enough to recognise it by, never the whole thing.
    pub hint: String,
}

/// Every pattern, for masking whatever `scan` would report.
pub fn patterns() -> impl Iterator<Item = String> {
    PATTERNS.iter().map(|(_, p)| p.to_string())
}

/// Look through a recording's output, its keystrokes, and every screen it
/// draws. Each distinct secret is reported once, where it first appears.
pub fn scan(header: &Header, events: &[Event]) -> Vec<Finding> {
    let patterns: Vec<(&str, Regex)> = PATTERNS
        .iter()
        .map(|(kind, p)| (*kind, Regex::new(p).expect("built-in pattern compiles")))
        .collect();
    let mut found: Vec<(String, Finding)> = Vec::new();
    let mut check = |text: &str, time_at: &dyn Fn(usize) -> f64| {
        for (kind, re) in &patterns {
            for m in re.find_iter(text) {
                let time = time_at(m.start());
                // Patterns overlap (TOKEN=ghp_...), and a screen can show
                // part of what the stream showed whole.
                let same = |s: &String| s.contains(m.as_str()) || m.as_str().contains(s.as_str());
                if let Some((_, f)) = found.iter_mut().find(|(s, _)| same(s)) {
                    f.time = f.time.min(time);
                    continue;
                }
                let start: String = m.as_str().chars().take(6).collect();
                let hint = format!("{start}…");
                found.push((m.as_str().to_string(), Finding { kind, time, hint }));
            }
        }
    };

    let is_output = |d: &EventData| matches!(d, EventData::Output(_));
    let is_input = |d: &EventData| matches!(d, EventData::Other { code, .. } if code == "i");
    for stream in [
        VisibleText::collect(events, is_output),
        VisibleText::collect(events, is_input),
    ] {
        check(&stream.text, &|at| events[stream.event_at(at)].time);
    }

    // The recording's title (often its command), and the raw stream, whose
    // escape sequences can carry text too: window titles, links, clipboard.
    check(header.title.as_deref().unwrap_or_default(), &|_| 0.0);
    let mut raw = String::new();
    let mut starts = Vec::new();
    for event in events {
        if let EventData::Output(data) = &event.data {
            starts.push((raw.len(), event.time));
            raw.push_str(data);
        }
    }
    check(&raw, &|at| {
        starts[starts.partition_point(|s| s.0 <= at) - 1].1
    });

    // Programs that redraw with cursor movement never emit the text in one
    // piece, so also read the screens. No idle cap: times stay the
    // recording's own.
    let uncapped = AnimOptions {
        idle_time_limit: Some(f64::MAX),
        speed: 1.0,
        from: None,
        to: None,
    };
    for frame in anim::build_frames(header, events, &uncapped).frames {
        for row in &frame.screen.rows {
            let mut line = String::new();
            let mut col = 0;
            for run in row {
                // Blank cells between runs must not glue words together.
                line.extend(std::iter::repeat_n(' ', run.col.saturating_sub(col)));
                line.push_str(&run.text);
                col = run.col + run.width;
            }
            check(&line, &|_| frame.time);
        }
    }

    let mut findings: Vec<Finding> = found.into_iter().map(|(_, f)| f).collect();
    findings.sort_by(|a, b| a.time.total_cmp(&b.time));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{EditOps, apply};

    // Assembled at run time so secret scanners don't flag this file.
    fn github() -> String {
        format!("ghp_{}", "a1B2c3D4e5".repeat(4))
    }

    fn cast(chunks: &[&str]) -> (Header, Vec<Event>) {
        let header = crate::capture::session::new_header(80, 24, None);
        let events = chunks
            .iter()
            .enumerate()
            .map(|(i, data)| Event {
                time: 1.0 + i as f64,
                data: EventData::Output(data.to_string()),
            })
            .collect();
        (header, events)
    }

    fn kinds(chunks: &[&str]) -> Vec<&'static str> {
        let (h, e) = cast(chunks);
        scan(&h, &e).into_iter().map(|f| f.kind).collect()
    }

    #[test]
    fn known_formats_are_found_once_with_a_hint_only() {
        let token = github();
        let (h, e) = cast(&[
            "$ cat .env\r\n",
            &format!("GITHUB_TOKEN={token}\r\n"),
            &token,
        ]);
        let found = scan(&h, &e);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].time, 2.0);
        assert!(!found[0].hint.contains(&token[..12]), "{}", found[0].hint);

        assert_eq!(
            kinds(&["postgres://app:hunter2@db/x"]),
            ["password in a URL"]
        );
        assert_eq!(
            kinds(&["export DB_PASSWORD=correcthorse"]),
            ["secret in a variable"]
        );
    }

    #[test]
    fn ordinary_output_is_left_alone() {
        let lines = [
            "https://example.com/path?token=1\r\n",
            "TOKEN=$GITHUB_TOKEN\r\n",
            "max_tokens: 40960000\r\n",
            "git@github.com:russmckendrick/terminal-svg.git\r\n",
            "sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=\r\n",
            "running 129 tests\r\n",
        ];
        assert!(kinds(&lines).is_empty());
    }

    #[test]
    fn colour_codes_inside_a_token_do_not_hide_it() {
        // Syntax-highlighting shells recolour as you type.
        let token = github();
        let coloured: String = token
            .chars()
            .map(|c| format!("\x1b[32m{c}\x1b[0m"))
            .collect();
        let (mut h, mut e) = cast(&[&coloured]);
        assert_eq!(scan(&h, &e).len(), 1);

        let ops = EditOps {
            redact: patterns().collect(),
            ..Default::default()
        };
        apply(&mut h, &mut e, &ops).unwrap();
        assert!(
            scan(&h, &e).is_empty(),
            "redaction must reach what the scan sees"
        );
    }

    #[test]
    fn titles_are_searched() {
        let token = github();
        assert_eq!(kinds(&[&format!("\x1b]0;{token}\x07$ ")]), ["GitHub token"]);
        let (mut h, e) = cast(&["$ "]);
        h.title = Some(format!("login {token}"));
        assert_eq!(scan(&h, &e).len(), 1);
    }

    #[test]
    fn private_keys_are_masked_whole() {
        let body = "MIIEvQIBADANBgkq/hkiG9w0+BAQEFAASC==";
        let kind = "PRIVATE KEY";
        for end in [format!("-----END {kind}-----\r\n$ "), String::new()] {
            let text = format!("-----BEGIN {kind}-----\r\n{body}\r\n{body}\r\n{end}");
            let (mut h, mut e) = cast(&[&text]);
            let ops = EditOps {
                redact: patterns().collect(),
                ..Default::default()
            };
            apply(&mut h, &mut e, &ops).unwrap();
            let EventData::Output(masked) = &e[0].data else {
                unreachable!()
            };
            assert!(!masked.contains("MIIE"), "{masked}");
            assert_eq!(masked.matches("\r\n").count(), text.matches("\r\n").count());
        }
    }

    #[test]
    fn text_drawn_out_of_order_is_found_on_the_screen() {
        let token = github();
        let (head, tail) = token.split_at(12);
        let drawn = format!("\x1b[1;13H{tail}\x1b[1;1H{head}");
        assert_eq!(kinds(&[&drawn]), ["GitHub token"]);
    }
}
