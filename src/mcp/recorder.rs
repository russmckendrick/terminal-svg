//! Live recording sessions, keyed by the IDs handed to the client.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use super::studio::{
    FIX_BY_EDITING, shell_command, terminal_size, warn_about_secrets, working_dir,
};
use super::{RecordInputParams, RecordStartParams, RecordStopParams};
use crate::capture::keys;
use crate::capture::session::{Baseline, Session, SessionOptions, Waited, new_header};
use crate::cast;
use crate::library::Library;
use crate::options::RenderOptions;
use crate::theme::{self, Rgb};

const MAX_SESSIONS: usize = 8;
const MAX_TEXT: usize = 4_000;
/// Longest a single call may wait. Claude Code moves calls to the
/// background at two minutes.
const MAX_WAIT: u64 = 100;
/// Output this quiet counts as finished when there's no text to wait for.
const QUIET: Duration = Duration::from_millis(500);
/// Typing pace, per character, and the most a single text may take.
const KEYSTROKE_MS: (u64, u64) = (35, 95);
const LONGEST_TYPING: Duration = Duration::from_secs(6);

struct Live {
    session: Session,
    name: String,
    path: PathBuf,
}

pub struct Recorder {
    library: Library,
    /// What programs are told the terminal's colours are.
    colors: (Rgb, Rgb),
    sessions: Mutex<HashMap<String, Arc<Live>>>,
}

impl Recorder {
    pub fn new(library: Library, defaults: &RenderOptions) -> Result<Self> {
        // "auto" means the recording's own palette, which there isn't yet.
        let theme =
            theme::builtin::load(defaults.theme()).or_else(|_| theme::builtin::load("dracula"))?;
        Ok(Self {
            library,
            colors: (theme.foreground, theme.background),
            sessions: Mutex::default(),
        })
    }

    pub fn start(&self, p: RecordStartParams) -> Result<String> {
        if cfg!(not(unix)) {
            bail!("recording is not supported on this platform yet (macOS and Linux only)");
        }
        let (cols, rows) = terminal_size(p.cols, p.rows)?;
        let limit = p.time_limit_seconds.unwrap_or(600).clamp(1, 3600);
        let cwd = working_dir(p.cwd.as_deref())?;
        if self.sessions.lock().unwrap().len() >= MAX_SESSIONS {
            bail!("{MAX_SESSIONS} recordings are already open; stop one first");
        }

        let mut header = new_header(cols, rows, p.command.clone());
        if let Some(env) = &mut header.env {
            env.insert("TERMINAL_SVG_SOURCE".into(), "mcp".into());
        }
        let wanted = p.name.as_deref().or(p.command.as_deref());
        let (name, path) = self.library.claim(wanted.unwrap_or("recording"))?;
        let started = Session::start(
            &path,
            SessionOptions {
                command: shell_command(p.command.as_deref()),
                cwd: Some(cwd),
                header,
                answer_queries: Some(self.colors),
                time_limit: Some(Duration::from_secs(limit)),
            },
            None,
        );
        let session = match started {
            Ok(session) => session,
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        };

        let id = new_id();
        let live = Arc::new(Live {
            session,
            name,
            path,
        });
        self.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), Arc::clone(&live));

        // Shells take a moment to draw their first prompt.
        live.session
            .wait(None, &Baseline::default(), QUIET, Duration::from_secs(5));
        Ok(format!(
            "Recording {:?} at {cols}x{rows}.\nsession: {id}\nfile: {}\nIt ends by itself after \
             {limit} seconds.\n\n{}",
            live.name,
            live.path.display(),
            screen(&live.session)
        ))
    }

    pub fn input(&self, p: RecordInputParams) -> Result<String> {
        let live = self.get(&p.session)?;
        let session = &live.session;
        let timeout = Duration::from_secs(p.timeout_seconds.unwrap_or(30).clamp(1, MAX_WAIT));

        let mut text = p.text.unwrap_or_default();
        let mut presses = p.keys;
        // "ls\n" plainly means "ls, then Enter".
        if let Some(line) = text.strip_suffix('\n') {
            text = line.trim_end_matches('\r').to_string();
            presses.insert(0, "Enter".into());
        }
        if text.contains(['\n', '\r']) {
            bail!("text must be a single line; send one line per call, with \"Enter\" in keys");
        }
        if text.chars().count() > MAX_TEXT {
            bail!("text is limited to {MAX_TEXT} characters per call");
        }
        // Reject a bad key before typing anything, so a retry is clean.
        for key in &presses {
            keys::encode(key, false)?;
        }
        if session.has_ended() {
            bail!("{}", ended_because(session));
        }

        // What's on screen before the keys go in is old news. Typed text
        // echoes, so when keys follow it the line is drawn after the echo:
        // otherwise waiting for "install" would match "npm install".
        let mut before = if text.is_empty() && presses.is_empty() {
            Baseline::default()
        } else {
            session.baseline()
        };
        if !text.is_empty() {
            type_text(session, &text, p.instant)?;
            if !presses.is_empty() {
                let (echo, most) = (Duration::from_millis(80), Duration::from_millis(500));
                session.wait(None, &Baseline::default(), echo, most);
                before = session.baseline();
                if !p.instant {
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
        for (i, key) in presses.iter().enumerate() {
            if i > 0 {
                // Menus redraw between presses; let the viewer see it.
                std::thread::sleep(Duration::from_millis(if p.instant { 20 } else { 140 }));
            }
            session.send(&keys::encode(key, session.application_cursor_keys())?)?;
        }

        let wait_for = p.wait_for.as_deref().filter(|t| !t.is_empty());
        let waited = session.wait(wait_for, &before, QUIET, timeout);
        if waited == Waited::Matched {
            // Let the rest of that screen arrive before reading it.
            let (rest, most) = (Duration::from_millis(150), Duration::from_secs(1));
            session.wait(None, &Baseline::default(), rest, most);
        }
        let status = match (waited, wait_for) {
            (Waited::Matched, Some(text)) => format!("{text:?} appeared."),
            (Waited::Ended, _) => ended_because(session),
            (Waited::TimedOut, Some(text)) => format!(
                "{text:?} had not appeared after {} seconds. The session is still running.",
                timeout.as_secs()
            ),
            (Waited::TimedOut, None) => {
                format!("Still printing after {} seconds.", timeout.as_secs())
            }
            _ => "Done.".into(),
        };
        Ok(format!("{status}\n\n{}", screen(session)))
    }

    pub fn stop(&self, p: RecordStopParams) -> Result<String> {
        let live = self
            .sessions
            .lock()
            .unwrap()
            .remove(&p.session)
            .with_context(|| unknown_session(&p.session))?;
        let finished = live.session.finish();
        if p.discard {
            std::fs::remove_file(&live.path)?;
            return Ok(format!("Discarded {:?}.", live.name));
        }
        finished?;

        let (header, events) = cast::read(&live.path)?;
        let length = events.last().map_or(0.0, |e| e.time);
        Ok(format!(
            "Saved {:?}, {length:.1} seconds.\nfile: {}\nNext: call render with recording {:?}.{}",
            live.name,
            live.path.display(),
            live.name,
            warn_about_secrets(&header, &events, FIX_BY_EDITING)
        ))
    }

    /// Names of recordings still in progress.
    pub fn live(&self) -> Vec<String> {
        self.sessions
            .lock()
            .unwrap()
            .values()
            .filter(|l| !l.session.has_ended())
            .map(|l| l.name.clone())
            .collect()
    }

    pub fn stop_all(&self) {
        let open: Vec<_> = self.sessions.lock().unwrap().drain().collect();
        std::thread::scope(|scope| {
            for (_, live) in &open {
                scope.spawn(|| live.session.finish());
            }
        });
    }

    fn get(&self, id: &str) -> Result<Arc<Live>> {
        self.sessions
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .with_context(|| unknown_session(id))
    }
}

fn unknown_session(id: &str) -> String {
    format!("no open session {id:?}; it may have been stopped already")
}

fn ended_because(session: &Session) -> String {
    let why = if session.hit_time_limit() {
        "The session reached its time limit".to_string()
    } else {
        match session.exit_code() {
            Some(0) => "The program finished".to_string(),
            Some(code) => format!("The program ended with exit code {code}"),
            None => "The session has ended".to_string(),
        }
    };
    format!("{why}. Call record_stop to save the recording.")
}

fn screen(session: &Session) -> String {
    let text = session.screen_text();
    if text.is_empty() {
        "The screen is empty.".into()
    } else {
        format!("Screen:\n{text}")
    }
}

fn type_text(session: &Session, text: &str, instant: bool) -> Result<()> {
    if instant {
        return session.send(text.as_bytes());
    }
    let (low, high) = KEYSTROKE_MS;
    let average = Duration::from_millis((low + high) / 2);
    let natural = average * text.chars().count() as u32;
    let squeeze = (LONGEST_TYPING.as_secs_f64() / natural.as_secs_f64()).min(1.0);
    // A little unevenness is all it takes to read as typing.
    let mut seed = 0x2545_f491_u32;
    for c in text.chars() {
        session.send(c.to_string().as_bytes())?;
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let pause = low + u64::from(seed) % (high - low);
        std::thread::sleep(Duration::from_millis(pause).mul_f64(squeeze));
        if session.has_ended() {
            bail!("{}", ended_because(session));
        }
    }
    Ok(())
}

/// Unguessable enough that a stale or invented ID never lands on another
/// session.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let random = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    format!("rec-{:010x}", random & 0xff_ffff_ffff)
}
