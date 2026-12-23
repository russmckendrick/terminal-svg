//! A recorded terminal session, independent of who is driving it.
//!
//! `Session` owns the PTY, the child process and the asciicast being
//! written. Front ends sit on top: `rec` mirrors a session to the user's
//! terminal, and the MCP server drives one with no terminal at all.
//!
//! Every event is flushed as it happens, so the `.cast` can be followed
//! live and survives the process being killed.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::cast::{CastWriter, Header};
use crate::term::Interpreter;
use crate::theme::Rgb;

/// Lines of history kept for text searches.
const SCROLLBACK: usize = 2_000;
/// How long a child gets to act on a hangup before it is killed.
#[cfg(unix)]
const HANGUP_GRACE: Duration = Duration::from_millis(300);
/// How long to wait for the last output after the child is gone. Only
/// reached when something it started still holds the terminal open.
const DRAIN: Duration = Duration::from_millis(500);

pub struct SessionOptions {
    /// Program and arguments; never empty.
    pub command: Vec<String>,
    /// Working directory; the current one when unset.
    pub cwd: Option<PathBuf>,
    /// Written as the first line of the recording; its size is the PTY's.
    pub header: Header,
    /// Foreground and background to report when no real terminal is
    /// attached. Programs that ask the terminal a question (cursor
    /// position, device type, colours) otherwise stall waiting for a reply.
    /// Leave unset when a real terminal sees the output: it answers.
    pub answer_queries: Option<(Rgb, Rgb)>,
    /// Stop the session after this long, whatever it is doing.
    pub time_limit: Option<Duration>,
}

/// The v2 header for a session starting now.
pub fn new_header(cols: u16, rows: u16, title: Option<String>) -> Header {
    Header {
        version: 2,
        width: cols as usize,
        height: rows as usize,
        timestamp: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs()),
        title,
        env: Some(BTreeMap::from([
            ("TERM".to_string(), "xterm-256color".to_string()),
            (
                "SHELL".to_string(),
                std::env::var("SHELL").unwrap_or_default(),
            ),
        ])),
        idle_time_limit: None,
        theme: None,
    }
}

/// Sees every chunk of raw output; an error ends the recording.
pub type OutputHook = Box<dyn FnMut(&[u8]) -> std::io::Result<()> + Send>;

/// Why a wait returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// The text appeared.
    Matched,
    /// No text was asked for and the output went quiet.
    Quiet,
    /// The program ended first.
    Ended,
    TimedOut,
}

/// Lines already on screen, so a wait can tell new text from old.
#[derive(Default)]
pub struct Baseline(HashMap<String, usize>);

pub struct Session {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
    start: Instant,
    /// Feeds the writer thread, so a program that never reads its input
    /// cannot block whoever is typing.
    input: Mutex<Option<Sender<Vec<u8>>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    #[cfg_attr(not(unix), allow(dead_code))]
    pid: Option<u32>,
}

struct State {
    /// None once the recording is closed.
    cast: Option<CastWriter<BufWriter<std::fs::File>>>,
    term: Interpreter,
    decoder: Utf8Decoder,
    last_output: Instant,
    /// Counts changes to the screen, so a viewer knows when to redraw.
    revision: u64,
    modes: Modes,
    /// Recorded time stands still while paused.
    paused_at: Option<Instant>,
    paused_for: Duration,
    /// The PTY reached end of file: no more output will come.
    drained: bool,
    exit_code: Option<u32>,
    hit_time_limit: bool,
    error: Option<anyhow::Error>,
}

impl Session {
    /// Spawn the command and start recording to `cast_path`.
    pub fn start(
        cast_path: &Path,
        opts: SessionOptions,
        mut on_output: Option<OutputHook>,
    ) -> Result<Self> {
        let (program, args) = opts.command.split_first().context("empty command")?;
        let (cols, rows) = (opts.header.width as u16, opts.header.height as u16);

        let pair = native_pty_system()
            .openpty(pty_size(cols, rows))
            .map_err(|e| anyhow::anyhow!("failed to open pty: {e}"))?;

        let mut cmd = CommandBuilder::new(program);
        cmd.args(args);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        match opts.cwd {
            Some(dir) => cmd.cwd(dir),
            None => {
                if let Ok(dir) = std::env::current_dir() {
                    cmd.cwd(dir);
                }
            }
        }

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| anyhow::anyhow!("failed to open pty reader: {e}"))?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|e| anyhow::anyhow!("failed to open pty writer: {e}"))?;
        // Spawn before creating the file, so a mistyped command doesn't
        // leave an empty recording behind.
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| anyhow::anyhow!("failed to spawn {program:?}: {e}"))?;
        // Close our copy of the slave so the reader sees EOF.
        drop(pair.slave);

        let start = Instant::now();
        let cast = match CastWriter::create(cast_path, &opts.header).and_then(|mut w| {
            w.flush()?;
            Ok(w)
        }) {
            Ok(cast) => cast,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };

        let (input_tx, input_rx) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for chunk in input_rx {
                if writer
                    .write_all(&chunk)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });

        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                cast: Some(cast),
                term: Interpreter::with_scrollback(cols as usize, rows as usize, SCROLLBACK),
                decoder: Utf8Decoder::default(),
                last_output: start,
                revision: 0,
                modes: Modes::default(),
                paused_at: None,
                paused_for: Duration::ZERO,
                drained: false,
                exit_code: None,
                hit_time_limit: false,
                error: None,
            }),
            changed: Condvar::new(),
            start,
            input: Mutex::new(Some(input_tx.clone())),
            master: Mutex::new(Some(pair.master)),
            pid: child.process_id(),
            killer: Mutex::new(child.clone_killer()),
        });

        let waiter = Arc::clone(&inner);
        std::thread::spawn(move || {
            let code = child.wait().map_or(1, |status| status.exit_code());
            waiter.lock().exit_code = Some(code);
            waiter.changed.notify_all();
            // ConPTY only reports end of file once the master is gone.
            #[cfg(windows)]
            waiter.close_master();
        });

        let pump = Arc::clone(&inner);
        let mut queries = opts.answer_queries.map(Queries::new);
        std::thread::spawn(move || {
            let mut buf = [0u8; 32 * 1024];
            // EIO on master read after child exit is the normal Unix EOF.
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let hooked = match &mut on_output {
                    Some(hook) => hook(&buf[..n]).context("failed to show session output"),
                    None => Ok(()),
                };
                let mut state = pump.lock();
                let time = state.clock(pump.start).as_secs_f64();
                if let Err(e) = hooked.and_then(|_| state.record(time, &buf[..n], &mut queries)) {
                    state.error.get_or_insert(e);
                    break;
                }
                drop(state);
                for reply in queries.iter_mut().flat_map(|q| q.replies.drain(..)) {
                    let _ = input_tx.send(reply);
                }
                pump.changed.notify_all();
            }
            pump.lock().drained = true;
            pump.changed.notify_all();
        });

        if let Some(limit) = opts.time_limit {
            let watchdog = Arc::clone(&inner);
            std::thread::spawn(move || watchdog.enforce(limit));
        }

        Ok(Self { inner })
    }

    /// Send raw bytes to the program. Never blocks.
    pub fn send(&self, bytes: &[u8]) -> Result<()> {
        self.inner
            .input
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|tx| tx.send(bytes.to_vec()).ok())
            .context("the session has ended")
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Some(master) = self.inner.master.lock().unwrap().as_ref() {
            let _ = master.resize(pty_size(cols, rows));
        }
        let mut state = self.inner.lock();
        state.term.resize(cols as usize, rows as usize);
        state.revision += 1;
        let time = state.clock(self.inner.start).as_secs_f64();
        if let Some(cast) = &mut state.cast {
            let _ = cast.resize(time, cols, rows).and_then(|_| cast.flush());
        }
    }

    /// How long the recording is so far, pauses left out.
    pub fn elapsed(&self) -> Duration {
        self.inner.lock().clock(self.inner.start)
    }

    /// Stop or restart the clock. The program keeps running, and whatever
    /// it prints meanwhile is recorded at the moment of the pause, so the
    /// replay still ends up with the right screen.
    pub fn set_paused(&self, paused: bool) {
        let mut state = self.inner.lock();
        match (paused, state.paused_at) {
            (true, None) => state.paused_at = Some(Instant::now()),
            (false, Some(since)) => {
                state.paused_for += since.elapsed();
                state.paused_at = None;
            }
            _ => {}
        }
    }

    pub fn is_paused(&self) -> bool {
        self.inner.lock().paused_at.is_some()
    }

    /// Set a mark at this moment, a standard asciicast marker.
    pub fn mark(&self, label: &str) -> Result<()> {
        let mut state = self.inner.lock();
        let time = state.clock(self.inner.start).as_secs_f64();
        let cast = state.cast.as_mut().context("the session has ended")?;
        cast.mark(time, label)?;
        cast.flush()
    }

    /// Goes up whenever the screen may have changed.
    pub fn revision(&self) -> u64 {
        self.inner.lock().revision
    }

    /// Look at the terminal. Output waits meanwhile, so be quick.
    pub fn with_terminal<R>(&self, look: impl FnOnce(&Interpreter) -> R) -> R {
        look(&self.inner.lock().term)
    }

    /// Input the program has asked to be told about.
    pub fn modes(&self) -> Modes {
        self.inner.lock().modes.clone()
    }

    /// The visible screen as plain text.
    pub fn screen_text(&self) -> String {
        self.inner.lock().term.screen_text()
    }

    pub fn application_cursor_keys(&self) -> bool {
        self.inner.lock().term.application_cursor_keys()
    }

    /// The program has exited, or the recording was closed.
    pub fn has_ended(&self) -> bool {
        self.inner.lock().ended()
    }

    pub fn exit_code(&self) -> Option<u32> {
        self.inner.lock().exit_code
    }

    pub fn hit_time_limit(&self) -> bool {
        self.inner.lock().hit_time_limit
    }

    pub fn baseline(&self) -> Baseline {
        Baseline(count_lines(&self.inner.lock().term.all_text()))
    }

    /// Wait for `text` to appear on a line that isn't in `baseline`; with
    /// no text, for the output to stay quiet for `quiet`.
    pub fn wait(
        &self,
        text: Option<&str>,
        baseline: &Baseline,
        quiet: Duration,
        timeout: Duration,
    ) -> Waited {
        let began = Instant::now();
        let mut state = self.inner.lock();
        loop {
            if let Some(text) = text {
                let new = |(line, n): (&String, &usize)| {
                    line.contains(text) && *n > baseline.0.get(line).copied().unwrap_or(0)
                };
                if count_lines(&state.term.all_text()).iter().any(new) {
                    return Waited::Matched;
                }
            }
            if state.ended() {
                return Waited::Ended;
            }
            let Some(mut nap) = timeout.checked_sub(began.elapsed()) else {
                return Waited::TimedOut;
            };
            if text.is_none() {
                // Quiet is measured from the later of the last output and
                // the start of this wait.
                let still = state.last_output.max(began).elapsed();
                match quiet.checked_sub(still) {
                    None | Some(Duration::ZERO) => return Waited::Quiet,
                    Some(left) => nap = nap.min(left),
                }
            }
            state = self.inner.changed.wait_timeout(state, nap).unwrap().0;
        }
    }

    /// Block until the program ends by itself.
    pub fn wait_until_ended(&self) {
        let mut state = self.inner.lock();
        while !state.ended() && state.error.is_none() {
            state = self.inner.changed.wait(state).unwrap();
        }
    }

    /// Close the recording and stop the program if it is still running.
    /// Returns the recording's length. Safe to call more than once.
    pub fn finish(&self) -> Result<Duration> {
        self.inner.finish()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.inner.finish();
    }
}

impl Inner {
    /// A panicking thread must not take the recording down with it.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn close_master(&self) {
        self.master.lock().unwrap().take();
    }

    /// Wait up to `limit` for `done`; returns whether it happened.
    fn wait_until(&self, limit: Duration, done: impl Fn(&State) -> bool) -> bool {
        let (state, _) = self
            .changed
            .wait_timeout_while(self.lock(), limit, |s| !done(s))
            .unwrap();
        done(&state)
    }

    fn finish(&self) -> Result<Duration> {
        // A program that ended by itself may have output in flight; let it
        // land. One that is still running is recorded up to this moment and
        // no further, so whatever it prints while being shut down (an
        // editor restoring the screen) stays out of the recording.
        if self.lock().exit_code.is_some() {
            self.wait_until(DRAIN, |s| s.drained);
        }
        let (cast, error) = {
            let mut state = self.lock();
            (state.cast.take(), state.error.take())
        };
        self.stop_program();
        self.input.lock().unwrap().take();
        self.close_master();
        self.changed.notify_all();

        let closed = cast.map_or(Ok(()), CastWriter::finish);
        if let Some(e) = error {
            return Err(e);
        }
        closed?;
        Ok(self.lock().clock(self.start))
    }

    fn stop_program(&self) {
        let exited = |s: &State| s.exit_code.is_some();
        if exited(&self.lock()) {
            return;
        }
        #[cfg(unix)]
        {
            use rustix::process::{Pid, Signal, kill_process_group};
            // The shell and whatever it is running in the foreground are
            // separate process groups under job control.
            let foreground = self
                .master
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|m| m.process_group_leader());
            let shell = self.pid.map(|p| p as i32);
            let signal_all = |signal: Signal| {
                for pid in [foreground, shell].into_iter().flatten() {
                    // 0 and 1 mean "my own group" and "everything".
                    if let Some(pid) = Pid::from_raw(pid).filter(|p| p.as_raw_nonzero().get() > 1) {
                        let _ = kill_process_group(pid, signal);
                    }
                }
            };
            signal_all(Signal::HUP);
            if self.wait_until(HANGUP_GRACE, exited) {
                return;
            }
            signal_all(Signal::KILL);
        }
        let _ = self.killer.lock().unwrap().kill();
        self.wait_until(DRAIN, exited);
    }

    fn enforce(&self, limit: Duration) {
        if !self.wait_until(limit, State::ended) {
            self.lock().hit_time_limit = true;
            let _ = self.finish();
        }
    }
}

impl State {
    fn ended(&self) -> bool {
        self.exit_code.is_some() && self.drained || self.cast.is_none()
    }

    fn clock(&self, start: Instant) -> Duration {
        self.paused_at
            .unwrap_or_else(Instant::now)
            .duration_since(start)
            .saturating_sub(self.paused_for)
    }

    fn record(&mut self, time: f64, data: &[u8], queries: &mut Option<Queries>) -> Result<()> {
        self.last_output = Instant::now();
        self.revision += 1;
        let text = self.decoder.decode(data);
        if text.is_empty() {
            return Ok(());
        }
        self.modes.feed(&text);
        match queries {
            Some(q) => q.feed(&text, &mut self.term),
            None => self.term.feed(&text),
        }
        if let Some(cast) = &mut self.cast {
            cast.output(time, text.as_bytes())?;
            cast.flush()?;
        }
        Ok(())
    }
}

fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn count_lines(lines: &[String]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for line in lines {
        *counts.entry(line.clone()).or_insert(0) += 1;
    }
    counts
}

/// Decodes a byte stream whose reads can split a character in half; the
/// half waits here for the rest instead of turning into U+FFFD.
#[derive(Default)]
struct Utf8Decoder {
    partial: Vec<u8>,
}

impl Utf8Decoder {
    fn decode(&mut self, data: &[u8]) -> String {
        self.partial.extend_from_slice(data);
        let keep = match std::str::from_utf8(&self.partial) {
            Ok(_) => 0,
            // An error with no length is a character cut off at the end —
            // but one may also follow genuinely invalid bytes.
            Err(_) => (1..=3.min(self.partial.len()))
                .find(|&n| {
                    let tail = &self.partial[self.partial.len() - n..];
                    std::str::from_utf8(tail)
                        .is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none())
                })
                .unwrap_or(0),
        };
        let rest = self.partial.split_off(self.partial.len() - keep);
        let text = String::from_utf8_lossy(&self.partial).into_owned();
        self.partial = rest;
        text
    }
}

/// Input modes a program can switch on (DECSET), which the terminal has to
/// respect when it sends pastes and mouse events.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Modes {
    /// Wrap pasted text so it isn't taken for typing.
    pub bracketed_paste: bool,
    /// Report clicks and the wheel.
    pub mouse: bool,
    /// Report movement with a button held as well.
    pub mouse_drag: bool,
    /// Mouse reports use the SGR form, the only one sent here.
    pub mouse_sgr: bool,
    /// The start of a sequence cut off by the end of a read.
    tail: String,
}

impl Modes {
    fn feed(&mut self, data: &str) {
        let text = std::mem::take(&mut self.tail) + data;
        let mut rest = &text[..];
        while let Some(at) = rest.find('\x1b') {
            rest = &rest[at..];
            let Some(body) = rest.strip_prefix("\x1b[?") else {
                if "\x1b[?".starts_with(rest) {
                    self.tail = rest.to_string();
                    return;
                }
                rest = &rest[1..];
                continue;
            };
            let end = body.find(|c: char| !c.is_ascii_digit() && c != ';');
            let Some(end) = end else {
                self.tail = rest.to_string();
                return;
            };
            let on = match body.as_bytes()[end] {
                b'h' => true,
                b'l' => false,
                _ => {
                    rest = &body[end..];
                    continue;
                }
            };
            for mode in body[..end].split(';') {
                match mode {
                    "1000" => self.mouse = on,
                    "1002" | "1003" => (self.mouse, self.mouse_drag) = (on, on),
                    "1006" => self.mouse_sgr = on,
                    "2004" => self.bracketed_paste = on,
                    _ => {}
                }
            }
            rest = &body[end..];
        }
    }

    /// The bytes for pasting `text`.
    pub fn paste(&self, text: &str) -> Vec<u8> {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.bracketed_paste {
            // A paste must not be able to end its own brackets.
            let text = text.replace('\x1b', "");
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.into_bytes()
        }
    }

    /// The report for a mouse event at a cell, or None when the program
    /// doesn't want it. Buttons: 0 left, 1 middle, 2 right, 64 and 65 the
    /// wheel up and down; add 32 for movement.
    pub fn mouse(&self, button: u8, (col, row): (usize, usize), down: bool) -> Option<Vec<u8>> {
        let moving = (32..64).contains(&button);
        if !self.mouse_sgr || !self.mouse || (moving && !self.mouse_drag) {
            return None;
        }
        let end = if down { 'M' } else { 'm' };
        Some(format!("\x1b[<{button};{};{}{end}", col + 1, row + 1).into_bytes())
    }
}

/// Answers the questions programs ask their terminal.
struct Queries {
    fg: Rgb,
    bg: Rgb,
    /// End of the previous chunk, in case a query straddles two reads.
    tail: String,
    replies: Vec<Vec<u8>>,
}

/// Status, cursor position, device attributes (three spellings), and the
/// default foreground and background colours.
const QUERIES: [&str; 8] = [
    "\x1b[5n",
    "\x1b[6n",
    "\x1b[c",
    "\x1b[0c",
    "\x1b[>c",
    "\x1b[>0c",
    "\x1b]10;?",
    "\x1b]11;?",
];

impl Queries {
    fn new((fg, bg): (Rgb, Rgb)) -> Self {
        Self {
            fg,
            bg,
            tail: String::new(),
            replies: Vec::new(),
        }
    }

    /// Feed `data` to the terminal, pausing at each query so a cursor
    /// report describes the moment it was asked.
    fn feed(&mut self, data: &str, term: &mut Interpreter) {
        let seen = self.tail.len();
        let joined = std::mem::take(&mut self.tail) + data;
        let mut fed = seen;
        let mut from = 0;
        while let Some((at, query)) = QUERIES
            .iter()
            .filter_map(|q| Some((joined[from..].find(q)? + from, *q)))
            .min()
        {
            from = at + query.len();
            term.feed(&joined[fed..from]);
            fed = from;
            self.replies.push(self.answer(query, term).into_bytes());
        }
        term.feed(&joined[fed..]);
        // Keep only what could be the start of a query.
        if let Some(esc) = joined[from..].rfind('\x1b') {
            let rest = &joined[from + esc..];
            if QUERIES.iter().any(|q| q.starts_with(rest)) {
                self.tail = rest.to_string();
            }
        }
    }

    fn answer(&self, query: &str, term: &Interpreter) -> String {
        let color = |n: u8, c: Rgb| {
            let hex = c.hex();
            let (r, g, b) = (&hex[1..3], &hex[3..5], &hex[5..7]);
            format!("\x1b]{n};rgb:{r}{r}/{g}{g}/{b}{b}\x1b\\")
        };
        match query {
            "\x1b[5n" => "\x1b[0n".into(),
            "\x1b[6n" => {
                let (col, row) = term.cursor_position();
                format!("\x1b[{};{}R", row + 1, col + 1)
            }
            "\x1b[>c" | "\x1b[>0c" => "\x1b[>0;0;0c".into(),
            "\x1b]10;?" => color(10, self.fg),
            "\x1b]11;?" => color(11, self.bg),
            _ => "\x1b[?62;22c".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_holds_split_characters() {
        let rocket = "a🚀b".as_bytes();
        for cut in 0..=rocket.len() {
            let mut d = Utf8Decoder::default();
            let out = d.decode(&rocket[..cut]) + &d.decode(&rocket[cut..]);
            assert_eq!(out, "a🚀b", "cut at {cut}");
        }
    }

    #[test]
    fn decoder_replaces_invalid_bytes_without_stalling() {
        let mut d = Utf8Decoder::default();
        assert_eq!(d.decode(b"a\xffb"), "a\u{fffd}b");
        // Invalid, then a character cut in half: the half is still held.
        let first = d.decode(b"\xff\xe2\x9c");
        assert_eq!(first + &d.decode(b"\x93"), "\u{fffd}✓");
    }

    #[test]
    fn modes_follow_the_program() {
        let mut m = Modes::default();
        assert_eq!(m.mouse(0, (0, 0), true), None);
        assert_eq!(m.paste("a\nb"), b"a\rb");
        // vim's opening, cut up by reads.
        for part in ["\x1b[?1049h\x1b", "[?200", "4h\x1b[?1002;1006h", "\x1b[2J"] {
            m.feed(part);
        }
        assert!(m.bracketed_paste && m.mouse_drag);
        assert_eq!(m.paste("a\x1b[201~\n"), b"\x1b[200~a[201~\r\x1b[201~");
        assert_eq!(m.mouse(0, (4, 2), true).unwrap(), b"\x1b[<0;5;3M");
        assert_eq!(m.mouse(0, (4, 2), false).unwrap(), b"\x1b[<0;5;3m");
        m.feed("\x1b[?1002l\x1b[?2004l");
        assert!(!m.mouse && !m.bracketed_paste);
    }

    fn queries() -> (Queries, Interpreter) {
        let q = Queries::new((Rgb::new(0xf8, 0xf8, 0xf2), Rgb::new(0x28, 0x2a, 0x36)));
        (q, Interpreter::with_scrollback(20, 5, 10))
    }

    #[test]
    fn queries_get_answers() {
        let (mut q, mut term) = queries();
        q.feed("ab\r\nc\x1b[6nde\x1b[c\x1b]11;?\x07", &mut term);
        let replies: Vec<_> = q
            .replies
            .iter()
            .map(|r| String::from_utf8_lossy(r))
            .collect();
        assert_eq!(
            replies,
            [
                "\x1b[2;2R",
                "\x1b[?62;22c",
                "\x1b]11;rgb:2828/2a2a/3636\x1b\\"
            ]
        );
        assert_eq!(term.screen_text(), "ab\ncde");
    }

    #[test]
    fn queries_survive_being_split_across_reads() {
        let (mut q, mut term) = queries();
        for part in ["hi\x1b", "[", "6", "n!"] {
            q.feed(part, &mut term);
        }
        assert_eq!(q.replies, [b"\x1b[1;3R".to_vec()]);
        assert_eq!(term.screen_text(), "hi!");
    }
}
