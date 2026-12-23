//! Letting the app watch, and stop, a recording that another process is
//! making. Two small hidden files sit beside the recording while it runs:
//! `.<name>.live` says who is recording and what they have done so far, and
//! creating `.<name>.stop` asks them to finish.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub pid: u32,
    pub cols: u16,
    pub rows: u16,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub command: Option<String>,
    pub cwd: PathBuf,
}

/// One thing done to the session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "step", content = "what")]
pub enum Step {
    Typed(String),
    Pressed(String),
    WaitingFor(String),
    /// What was being waited for turned up.
    Saw(String),
}

/// Held by whoever is recording; the files go when it does.
pub struct Beacon {
    recording: PathBuf,
    log: Mutex<File>,
}

impl Beacon {
    pub fn light(recording: &Path, info: &Info) -> Result<Self> {
        let path = beside(recording, "live");
        let mut log =
            File::create(&path).with_context(|| format!("failed to create {}", path.display()))?;
        writeln!(log, "{}", serde_json::to_string(info)?)?;
        // Left by a request that came too late last time.
        let _ = std::fs::remove_file(beside(recording, "stop"));
        Ok(Self {
            recording: recording.to_path_buf(),
            log: Mutex::new(log),
        })
    }

    pub fn note(&self, step: &Step) {
        if let (Ok(line), Ok(mut log)) = (serde_json::to_string(step), self.log.lock()) {
            let _ = writeln!(log, "{line}");
        }
    }

    pub fn stop_requested(&self) -> bool {
        beside(&self.recording, "stop").exists()
    }
}

impl Drop for Beacon {
    fn drop(&mut self) {
        clear(&self.recording);
    }
}

/// What a recording in progress is up to. None once it has finished; files
/// left by a process that died are cleaned up on the way.
pub fn watch(recording: &Path) -> Option<(Info, Vec<Step>)> {
    let text = std::fs::read_to_string(beside(recording, "live")).ok()?;
    let mut lines = text.lines();
    let info: Info = serde_json::from_str(lines.next()?).ok()?;
    if !is_running(info.pid) {
        clear(recording);
        return None;
    }
    let steps = lines.filter_map(|l| serde_json::from_str(l).ok()).collect();
    Some((info, steps))
}

/// Ask whoever is making this recording to finish it.
pub fn request_stop(recording: &Path) -> Result<()> {
    let path = beside(recording, "stop");
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("failed to create {}", path.display()))?;
    Ok(())
}

fn clear(recording: &Path) {
    let _ = std::fs::remove_file(beside(recording, "live"));
    let _ = std::fs::remove_file(beside(recording, "stop"));
}

fn beside(recording: &Path, what: &str) -> PathBuf {
    let stem = recording.file_stem().unwrap_or_default().to_string_lossy();
    recording.with_file_name(format!(".{stem}.{what}"))
}

#[cfg(unix)]
fn is_running(pid: u32) -> bool {
    rustix::process::Pid::from_raw(pid as i32)
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

#[cfg(not(unix))]
fn is_running(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(pid: u32) -> Info {
        Info {
            pid,
            cols: 80,
            rows: 24,
            command: None,
            cwd: "/tmp".into(),
        }
    }

    #[test]
    fn a_beacon_tells_the_story_until_it_goes_out() {
        let recording = std::env::temp_dir().join(format!("tsvg-live-{}.cast", std::process::id()));
        assert!(watch(&recording).is_none());
        let beacon = Beacon::light(&recording, &info(std::process::id())).unwrap();
        beacon.note(&Step::Typed("npm create".into()));
        beacon.note(&Step::WaitingFor("Where?".into()));
        let (seen, steps) = watch(&recording).unwrap();
        assert_eq!(seen, info(std::process::id()));
        assert_eq!(
            steps,
            [
                Step::Typed("npm create".into()),
                Step::WaitingFor("Where?".into())
            ]
        );
        assert!(!beacon.stop_requested());
        request_stop(&recording).unwrap();
        assert!(beacon.stop_requested());
        drop(beacon);
        assert!(watch(&recording).is_none());
        assert!(!beside(&recording, "stop").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_dead_recorder_leaves_nothing_behind() {
        let recording = std::env::temp_dir().join(format!("tsvg-dead-{}.cast", std::process::id()));
        // A child that has been waited for is certainly gone.
        let mut child = std::process::Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        let beacon = Beacon::light(&recording, &info(child.id())).unwrap();
        assert!(watch(&recording).is_none());
        assert!(!beside(&recording, "live").exists());
        drop(beacon);
    }
}
