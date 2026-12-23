#![cfg(unix)]

//! The session core, driven without a terminal the way the MCP server does.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use terminal_svg::capture::session::{Baseline, Session, SessionOptions, Waited, new_header};
use terminal_svg::cast::{self, EventData};
use terminal_svg::theme::Rgb;

const QUIET: Duration = Duration::from_millis(200);
const LONG: Duration = Duration::from_secs(10);

fn cast_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("tsvg-session-{}-{name}.cast", std::process::id()))
}

fn start(name: &str, script: &str, time_limit: Option<Duration>) -> (Session, PathBuf) {
    let path = cast_path(name);
    let session = Session::start(
        &path,
        SessionOptions {
            command: vec!["/bin/sh".into(), "-c".into(), script.into()],
            cwd: None,
            header: new_header(60, 10, Some(name.into())),
            answer_queries: Some((Rgb::new(255, 255, 255), Rgb::new(0, 0, 0))),
            time_limit,
        },
        None,
    )
    .unwrap();
    (session, path)
}

/// Everything the recording holds, then delete it.
fn output(path: &PathBuf) -> String {
    let (_, events) = cast::read(path).unwrap();
    let _ = std::fs::remove_file(path);
    events
        .into_iter()
        .filter_map(|e| match e.data {
            EventData::Output(text) => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn input_and_waits_drive_a_program() {
    let (s, path) = start(
        "drive",
        "printf 'name? '; read n; sleep 0.2; echo \"hello $n\"; read _",
        None,
    );
    let none = Baseline::default();
    assert_eq!(s.wait(Some("name?"), &none, QUIET, LONG), Waited::Matched);

    let before = s.baseline();
    s.send(b"russ\r").unwrap();
    assert_eq!(s.wait(Some("hello"), &before, QUIET, LONG), Waited::Matched);
    assert!(s.screen_text().contains("hello russ"));

    // Text that is already there doesn't count as news.
    let before = s.baseline();
    let short = Duration::from_millis(150);
    assert_eq!(
        s.wait(Some("hello"), &before, QUIET, short),
        Waited::TimedOut
    );
    assert!(!s.has_ended());

    s.finish().unwrap();
    assert!(output(&path).contains("hello russ"));
}

#[test]
fn recording_is_on_disk_while_the_session_runs() {
    let (s, path) = start("live", "echo first; read _", None);
    s.wait(Some("first"), &Baseline::default(), QUIET, LONG);
    let (header, events) = cast::read(&path).unwrap();
    assert_eq!((header.width, header.height), (60, 10));
    assert!(!events.is_empty(), "events must reach the file immediately");
    s.finish().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn program_that_exits_keeps_its_last_output() {
    let (s, path) = start("exit", "echo done; exit 3", None);
    s.wait_until_ended();
    assert_eq!(s.exit_code(), Some(3));
    s.finish().unwrap();
    assert!(output(&path).contains("done"));
}

#[test]
fn finish_stops_stubborn_programs_and_their_children() {
    // Ignores the hangup, as does its child, so both need killing.
    let (s, path) = start(
        "stubborn",
        "trap '' HUP; sleep 47.11 & echo pid=$!; trap 'echo LATE' EXIT; wait",
        None,
    );
    s.wait(Some("pid="), &Baseline::default(), QUIET, LONG);
    let text = s.screen_text();
    let pid = text.trim().rsplit("pid=").next().unwrap().to_string();

    let began = Instant::now();
    s.finish().unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "finish must not hang"
    );
    let alive = std::process::Command::new("/bin/kill")
        .args(["-0", &pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "child {pid} outlived the session");
    assert!(
        !output(&path).contains("LATE"),
        "shutdown noise was recorded"
    );
    assert!(s.send(b"x").is_err());
}

#[test]
fn time_limit_ends_the_session() {
    let (s, path) = start(
        "limit",
        "echo hi; sleep 30",
        Some(Duration::from_millis(400)),
    );
    let waited = s.wait(Some("never"), &Baseline::default(), QUIET, LONG);
    assert_eq!(waited, Waited::Ended);
    assert!(s.hit_time_limit());
    s.finish().unwrap();
    assert!(output(&path).contains("hi"));
}

#[test]
fn pausing_leaves_no_gap_and_marks_are_kept() {
    let (s, path) = start("pause", "echo one; read _; echo two; read _", None);
    s.wait(Some("one"), &Baseline::default(), QUIET, LONG);
    s.set_paused(true);
    let paused = s.elapsed();
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(s.elapsed(), paused, "the clock stands still");
    s.set_paused(false);
    s.mark("Second half").unwrap();
    s.send(b"\r").unwrap();
    s.wait(Some("two"), &Baseline::default(), QUIET, LONG);
    let real = s.finish().unwrap();
    assert!(s.mark("late").is_err());

    let (_, events) = cast::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(events.iter().any(|e| matches!(
        &e.data,
        EventData::Other { code, data } if code == "m" && data == "Second half"
    )));
    assert!(events.windows(2).all(|w| w[0].time <= w[1].time));
    let longest = events
        .windows(2)
        .map(|w| w[1].time - w[0].time)
        .fold(0.0, f64::max);
    assert!(longest < 0.5 && events.last().unwrap().time <= real.as_secs_f64());
}

#[test]
fn terminal_questions_are_answered() {
    // Asks for the cursor position and prints the reply's length; without
    // an answer the read would block until the wait times out.
    let (s, path) = start(
        "query",
        "stty raw -echo; printf 'ab\\033[6n'; r=$(dd bs=1 count=6 2>/dev/null); stty sane; \
         printf '\\r\\ngot %s' \"${#r}\"; read _",
        None,
    );
    let waited = s.wait(Some("got 6"), &Baseline::default(), QUIET, LONG);
    assert_eq!(waited, Waited::Matched, "{}", s.screen_text());
    s.finish().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn failed_start_leaves_no_file() {
    let path = cast_path("missing");
    let opts = SessionOptions {
        command: vec!["/nonexistent/program".into()],
        cwd: None,
        header: new_header(80, 24, None),
        answer_queries: None,
        time_limit: None,
    };
    assert!(Session::start(&path, opts, None).is_err());
    assert!(!path.exists());
}
