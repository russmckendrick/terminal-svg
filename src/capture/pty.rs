use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};

/// What a finished command left behind.
pub struct Finished {
    pub bytes: Vec<u8>,
    /// None when it was stopped at the timeout.
    pub exit_code: Option<u32>,
}

/// Run a command in a pseudo-terminal so it detects a TTY and emits full
/// color/interactive output, and capture everything it writes. Problems
/// are reported on stderr; whatever was printed is still worth rendering.
pub fn run(command: &[String], cols: u16, rows: u16, timeout: Option<u64>) -> Result<Vec<u8>> {
    let done = run_in(command, None, cols, rows, timeout)?;
    match done.exit_code {
        None => eprintln!(
            "warning: command timed out after {}s; rendering output captured so far",
            timeout.unwrap_or_default()
        ),
        Some(0) => {}
        Some(code) => {
            eprintln!("warning: command exited with code {code}; rendering its output anyway")
        }
    }
    if done.bytes.is_empty() {
        bail!("command produced no output");
    }
    Ok(done.bytes)
}

/// The quiet version: runs in `cwd` (the current directory when unset) and
/// leaves judging the result to the caller.
pub fn run_in(
    command: &[String],
    cwd: Option<&Path>,
    cols: u16,
    rows: u16,
    timeout: Option<u64>,
) -> Result<Finished> {
    let (program, args) = command.split_first().context("empty command")?;

    let pty = native_pty_system();
    let pair = pty
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| anyhow::anyhow!("failed to open pty: {e}"))?;

    let mut cmd = CommandBuilder::new(program);
    cmd.args(args);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    match cwd {
        Some(dir) => cmd.cwd(dir),
        None => {
            if let Ok(dir) = std::env::current_dir() {
                cmd.cwd(dir);
            }
        }
    }

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| anyhow::anyhow!("failed to spawn {program:?}: {e}"))?;
    // Close our copy of the slave so the reader sees EOF when the child
    // exits.
    drop(pair.slave);

    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| anyhow::anyhow!("failed to open pty reader: {e}"))?;
    let output = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        // EIO on master read after child exit is the normal Unix EOF.
        let _ = reader.read_to_end(&mut bytes);
        bytes
    });

    let deadline = timeout.map(|secs| Instant::now() + Duration::from_secs(secs));
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| anyhow::anyhow!("failed to wait for child: {e}"))?
        {
            break Some(status);
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    // Drop the master so the reader thread's read_to_end terminates.
    drop(pair.master);
    let bytes = output
        .join()
        .map_err(|_| anyhow::anyhow!("pty reader thread panicked"))?;

    Ok(Finished {
        bytes,
        exit_code: status.map(|s| s.exit_code()),
    })
}
