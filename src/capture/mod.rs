pub mod input;
pub mod keys;
pub mod pty;
pub mod record;
pub mod session;

use anyhow::Result;
use std::path::PathBuf;

/// Where the terminal bytes come from.
pub enum Source {
    Stdin,
    File(PathBuf),
    /// Command + args to spawn in a PTY.
    Command(Vec<String>),
}

pub struct Capture {
    pub bytes: Vec<u8>,
    /// Title derived from the source (command string), if any.
    pub title: Option<String>,
}

pub fn capture(source: Source, cols: u16, rows: u16, timeout: Option<u64>) -> Result<Capture> {
    match source {
        Source::Stdin => Ok(Capture {
            bytes: input::read_stdin()?,
            title: None,
        }),
        Source::File(path) => Ok(Capture {
            bytes: input::read_file(&path)?,
            title: None,
        }),
        Source::Command(command) => {
            let bytes = pty::run(&command, cols, rows, timeout)?;
            Ok(Capture {
                bytes,
                title: Some(command.join(" ")),
            })
        }
    }
}

/// The user's login shell, so the `PATH` is theirs even when the client was
/// started from the Dock — running `command`, or open for typing.
pub fn shell_command(command: Option<&str>) -> Vec<String> {
    if cfg!(windows) {
        let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
        return match command {
            Some(c) => vec![shell, "/C".into(), c.into()],
            None => vec![shell],
        };
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    match command {
        Some(c) => vec![shell, "-l".into(), "-c".into(), c.into()],
        None => vec![shell, "-l".into()],
    }
}
