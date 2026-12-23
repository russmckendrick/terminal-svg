//! The recordings folder: ordinary `.cast` files, one per recording, shared
//! by everything that records without being told where to save.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};

use crate::cast;

/// Set in the header of a recording an AI assistant made.
pub const FROM_AI: &str = "TERMINAL_SVG_SOURCE";
/// Longest name made from a title or command.
const MAX_NAME: usize = 60;

pub struct Library {
    dir: PathBuf,
}

/// One recording, as listed.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    pub name: String,
    pub path: PathBuf,
    pub modified: SystemTime,
    pub bytes: u64,
    pub cols: usize,
    pub rows: usize,
    pub duration: f64,
    /// Made by an AI assistant through the MCP server.
    pub from_ai: bool,
}

/// `$XDG_DATA_HOME/terminal-svg/recordings`, falling back to
/// `~/.local/share/terminal-svg/recordings`.
pub fn default_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|h| h.join(".local").join("share")))?;
    Some(base.join("terminal-svg").join("recordings"))
}

impl Library {
    /// Nothing is created until the first recording is saved.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Claim an unused `.cast` named after `wanted`, adding a number when
    /// it is taken. The empty file is created here so two recorders can't
    /// both claim it; the caller removes it if the recording never starts.
    pub fn claim(&self, wanted: &str) -> Result<(String, PathBuf)> {
        self.claim_as(wanted, "cast")
    }

    /// The same for another kind of file. A name in use by either a
    /// recording or an image is skipped, since images are saved beside
    /// their recording under the same name.
    pub fn claim_as(&self, wanted: &str, extension: &str) -> Result<(String, PathBuf)> {
        self.create_dir()?;
        let base = file_name(wanted);
        for n in 1..10_000 {
            let name = match n {
                1 => base.clone(),
                n => format!("{base}-{n}"),
            };
            let file = |extension| self.dir.join(format!("{name}.{extension}"));
            if file("cast").exists() || file("svg").exists() {
                continue;
            }
            let path = file(extension);
            match std::fs::File::create_new(&path) {
                Ok(_) => return Ok((name, path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(e).with_context(|| format!("failed to create {}", path.display()));
                }
            }
        }
        bail!("no free name for {base:?} in {}", self.dir.display())
    }

    /// Give a recording another name, and the images saved beside it too.
    /// Returns where it went.
    pub fn rename(&self, path: &Path, wanted: &str) -> Result<PathBuf> {
        let name = file_name(wanted);
        if path.file_stem().is_some_and(|stem| stem == name.as_str()) {
            return Ok(path.to_path_buf());
        }
        let folder = path.parent().context("not a file")?;
        let taken = |e| folder.join(format!("{name}.{e}")).exists();
        if ["cast", "svg", "png"].into_iter().any(taken) {
            bail!("{name:?} is already in use");
        }
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        let renamed = folder.join(format!("{name}.{extension}"));
        std::fs::rename(path, &renamed)
            .with_context(|| format!("failed to rename {}", path.display()))?;
        for extension in ["svg", "png"] {
            let image = path.with_extension(extension);
            if image.exists() {
                std::fs::rename(&image, renamed.with_extension(extension))?;
            }
        }
        Ok(renamed)
    }

    /// Recordings can hold anything that was on screen, so a folder made
    /// here is private to the user. One they made themselves is left alone.
    pub fn create_dir(&self) -> Result<()> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&self.dir)
            .with_context(|| format!("failed to create {}", self.dir.display()))
    }

    /// Find a recording by its name here, or by path anywhere.
    pub fn resolve(&self, reference: &str) -> Result<PathBuf> {
        let is_name = !reference.contains(['/', '\\']) && !reference.starts_with('.');
        if is_name {
            let stem = reference.strip_suffix(".cast").unwrap_or(reference);
            let path = self.dir.join(format!("{stem}.cast"));
            if path.is_file() {
                return Ok(path);
            }
        }
        let path = PathBuf::from(reference);
        if path.is_file() {
            return Ok(path);
        }
        if is_name {
            bail!("no recording named {reference:?} in {}", self.dir.display());
        }
        bail!("no such file: {reference}");
    }

    /// Every readable recording, newest first. Files that aren't
    /// asciicasts are skipped; a folder that doesn't exist yet is empty.
    pub fn list(&self) -> Result<Vec<Recording>> {
        self.relist(&[])
    }

    /// The same, reading only what changed since `known` was listed.
    pub fn relist(&self, known: &[Recording]) -> Result<Vec<Recording>> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => {
                return Err(e).with_context(|| format!("failed to read {}", self.dir.display()));
            }
        };
        let mut found: Vec<Recording> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "cast"))
            .filter_map(|path| {
                let metadata = path.metadata().ok()?;
                let (modified, bytes) = (metadata.modified().ok()?, metadata.len());
                let same =
                    |r: &&Recording| r.path == path && (r.modified, r.bytes) == (modified, bytes);
                if let Some(unchanged) = known.iter().find(same) {
                    return Some(unchanged.clone());
                }
                let (header, events) = cast::read(&path).ok()?;
                Some(Recording {
                    name: path.file_stem()?.to_string_lossy().into_owned(),
                    modified,
                    bytes,
                    cols: header.width,
                    rows: header.height,
                    from_ai: header
                        .env
                        .as_ref()
                        .is_some_and(|env| env.contains_key(FROM_AI)),
                    duration: events.last().map_or(0.0, |e| e.time),
                    path,
                })
            })
            .collect();
        found.sort_by_key(|r| std::cmp::Reverse(r.modified));
        Ok(found)
    }
}

/// A plain file name from any text: no separators, no leading dot, nothing
/// a shell would need quoted.
fn file_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '.') {
            name.push(c);
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    let name: String = name
        .trim_matches(['-', '.'])
        .chars()
        .take(MAX_NAME)
        .collect();
    let name = name.trim_end_matches(['-', '.']);
    if name.is_empty() {
        "recording".into()
    } else {
        name.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(test: &str) -> Library {
        let dir = std::env::temp_dir().join(format!("tsvg-library-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Library::new(dir)
    }

    #[test]
    fn names_are_safe_file_names() {
        assert_eq!(
            file_name("npm create astro@latest"),
            "npm-create-astro-latest"
        );
        assert_eq!(file_name("../../etc/passwd"), "etc-passwd");
        assert_eq!(file_name("  "), "recording");
        assert_eq!(file_name(".hidden"), "hidden");
        assert!(file_name(&"x".repeat(500)).len() <= MAX_NAME);
    }

    #[test]
    fn claims_never_collide() {
        let lib = library("claims");
        assert_eq!(lib.claim("demo").unwrap().0, "demo");
        assert_eq!(lib.claim("demo").unwrap().0, "demo-2");
        assert_eq!(lib.claim("demo").unwrap().0, "demo-3");
        assert_eq!(lib.claim_as("shot", "svg").unwrap().0, "shot");
        assert_eq!(lib.claim("shot").unwrap().0, "shot-2");
        std::fs::remove_dir_all(lib.dir()).unwrap();
    }

    #[test]
    fn lists_recordings_newest_first_and_skips_the_rest() {
        let lib = library("list");
        assert!(lib.list().unwrap().is_empty(), "a missing folder is empty");

        let cast = "{\"version\":2,\"width\":80,\"height\":24}\n[1.5, \"o\", \"hi\"]\n";
        for (name, age) in [("old", 100), ("new", 10)] {
            let (_, path) = lib.claim(name).unwrap();
            std::fs::write(&path, cast).unwrap();
            let when = SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        std::fs::write(lib.dir().join("broken.cast"), "not a cast").unwrap();
        std::fs::write(lib.dir().join("notes.txt"), "hello").unwrap();

        let found = lib.list().unwrap();
        let names: Vec<_> = found.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["new", "old"]);
        assert_eq!((found[0].duration, found[0].cols), (1.5, 80));
        std::fs::remove_dir_all(lib.dir()).unwrap();
    }

    #[test]
    fn renaming_takes_the_images_along() {
        let lib = library("rename");
        let (_, path) = lib.claim("demo").unwrap();
        std::fs::write(path.with_extension("svg"), "x").unwrap();
        lib.claim("other").unwrap();
        assert!(lib.rename(&path, "other").is_err());
        let to = lib.rename(&path, "a better/name").unwrap();
        assert!(to.ends_with("a-better-name.cast") && to.exists() && !path.exists());
        assert!(to.with_extension("svg").exists());
        std::fs::remove_dir_all(lib.dir()).unwrap();
    }

    #[test]
    fn resolves_names_and_paths() {
        let lib = library("resolve");
        let (_, path) = lib.claim("demo").unwrap();
        assert_eq!(lib.resolve("demo").unwrap(), path);
        assert_eq!(lib.resolve("demo.cast").unwrap(), path);
        assert_eq!(lib.resolve(path.to_str().unwrap()).unwrap(), path);
        let err = lib.resolve("nope").unwrap_err().to_string();
        assert!(err.contains("nope"), "{err}");
        assert!(lib.resolve("../demo").is_err());
        std::fs::remove_dir_all(lib.dir()).unwrap();
    }
}
