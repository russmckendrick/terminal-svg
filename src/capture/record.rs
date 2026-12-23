//! Interactive recording for `terminal-svg rec`: a `Session` mirrored to
//! the user's terminal, with their keystrokes and window resizes passed
//! through. Thin plumbing only — the PTY and the asciicast belong to
//! `session`, and all timing/rendering logic lives in `anim` and `render`.

use std::path::Path;

use anyhow::Result;

use crate::cast::Header;

pub struct RecordOptions {
    /// Command to record; empty means $SHELL.
    pub command: Vec<String>,
    /// Explicit size; defaults to the invoking terminal's.
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

#[cfg(unix)]
pub use unix::record;

#[cfg(not(unix))]
pub fn record(_cast_path: &Path, _opts: &RecordOptions) -> Result<Header> {
    anyhow::bail!("terminal-svg rec is not supported on this platform yet (Unix only)");
}

#[cfg(unix)]
mod unix {
    use super::*;

    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};

    use anyhow::{Context, bail};
    use rustix::event::{PollFd, PollFlags, Timespec};
    use rustix::termios::{self, OptionalActions, Termios};

    use crate::capture::session::{Session, SessionOptions, new_header};

    /// How often the input pump wakes to check for shutdown and window
    /// resizes. Invisible in a replay; SIGWINCH plumbing isn't worth it.
    const POLL_TICK: Timespec = Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };

    /// Restores the invoking terminal's mode when dropped, so every exit
    /// path out of the session (including `?` unwinds) leaves it sane.
    struct RawModeGuard {
        original: Termios,
    }

    impl RawModeGuard {
        fn new() -> Result<Self> {
            let stdin = std::io::stdin();
            let original = termios::tcgetattr(&stdin).context("failed to read terminal mode")?;
            let mut raw = original.clone();
            raw.make_raw();
            termios::tcsetattr(&stdin, OptionalActions::Now, &raw)
                .context("failed to enter raw mode")?;
            Ok(Self { original })
        }
    }

    impl Drop for RawModeGuard {
        fn drop(&mut self) {
            let _ = termios::tcsetattr(std::io::stdin(), OptionalActions::Now, &self.original);
        }
    }

    /// Run the interactive session, streaming events into `cast_path`.
    /// Returns the header (for reuse when rendering).
    pub fn record(cast_path: &Path, opts: &RecordOptions) -> Result<Header> {
        if !termios::isatty(std::io::stdin()) {
            bail!("rec needs an interactive terminal (stdin is not a tty)");
        }

        let command = if opts.command.is_empty() {
            vec![std::env::var("SHELL").unwrap_or_else(|_| "sh".to_string())]
        } else {
            opts.command.clone()
        };

        let (cur_cols, cur_rows) = winsize().unwrap_or((80, 24));
        let cols = opts.cols.unwrap_or(cur_cols);
        let rows = opts.rows.unwrap_or(cur_rows);
        let title = (!opts.command.is_empty()).then(|| opts.command.join(" "));
        let header = new_header(cols, rows, title);

        eprintln!(
            "recording to {} — exit the session to finish",
            cast_path.display()
        );

        // Raw mode before the first output, so nothing the session prints
        // passes through a cooked terminal; the guard restores it on every
        // path out of here, a failed start included.
        let guard = RawModeGuard::new()?;
        let session = Session::start(
            cast_path,
            SessionOptions {
                command,
                cwd: None,
                header: header.clone(),
                // The user's own terminal sees the output and answers.
                answer_queries: None,
                time_limit: None,
            },
            Some(Box::new(|chunk| {
                let mut stdout = std::io::stdout().lock();
                stdout.write_all(chunk)?;
                stdout.flush()
            })),
        )?;

        let shutdown = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| input_loop(&session, &shutdown, (cols, rows)));
            session.wait_until_ended();
            shutdown.store(true, Ordering::Relaxed);
        });
        let finished = session.finish();
        drop(guard);
        finished?;

        eprintln!("recording saved to {}", cast_path.display());
        Ok(header)
    }

    /// Forward keystrokes to the session and watch for window resizes
    /// until shutdown. Wakes every POLL_TICK.
    fn input_loop(session: &Session, shutdown: &AtomicBool, initial_size: (u16, u16)) {
        let stdin = std::io::stdin();
        let mut size = initial_size;
        let mut buf = [0u8; 4096];

        while !shutdown.load(Ordering::Relaxed) {
            let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
            let readable =
                matches!(rustix::event::poll(&mut fds, Some(&POLL_TICK)), Ok(n) if n > 0);

            if readable {
                match rustix::io::read(&stdin, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if session.send(&buf[..n]).is_err() {
                            break;
                        }
                    }
                }
            }

            if let Some(new_size) = winsize().filter(|s| *s != size) {
                size = new_size;
                session.resize(new_size.0, new_size.1);
            }
        }
    }

    fn winsize() -> Option<(u16, u16)> {
        let size = termios::tcgetwinsize(std::io::stdout()).ok()?;
        (size.ws_col > 0 && size.ws_row > 0).then_some((size.ws_col, size.ws_row))
    }
}
