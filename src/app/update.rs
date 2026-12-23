//! Finding a newer release, and putting it in place.
//!
//! This works the way ssl-toolkit and Russ.MD do. GitHub is asked for the
//! latest release. An app that was put in place by hand replaces itself: the
//! disk image is checked against its published checksum, and the app inside
//! against the installed one's signature, before anything is moved. A copy
//! that Homebrew installed is Homebrew's to update.
//!
//! Everything here blocks. The tools it runs are all part of macOS, curl among
//! them, so the app needs no networking of its own.

use std::fmt;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

const LATEST: &str = "https://api.github.com/repos/russmckendrick/terminal-svg/releases/latest";
/// The page of the latest release.
pub const RELEASES: &str = "https://github.com/russmckendrick/terminal-svg/releases/latest";
/// What updates a copy that Homebrew installed.
pub const UPGRADE: &str = "brew upgrade --cask terminal-svg";

const APP: &str = "Terminal SVG.app";
const CASK: &str = "terminal-svg";
/// Where Homebrew lives: on Apple silicon, then on Intel.
const BREW: [&str; 2] = ["/opt/homebrew", "/usr/local"];
/// Far more than the image needs.
const MOST: u64 = 200 * 1024 * 1024;
const MOST_TEXT: u64 = 2 * 1024 * 1024;

/// A version as releases are tagged: three whole numbers. A tag with anything
/// after them is not one that is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let parts: Option<Vec<u64>> = text
            .strip_prefix('v')
            .unwrap_or(text)
            .split('.')
            .map(|p| {
                let digits = p.bytes().all(|b| b.is_ascii_digit());
                digits.then(|| p.parse().ok())?
            })
            .collect();
        match parts?[..] {
            [a, b, c] => Some(Self(a, b, c)),
            _ => None,
        }
    }

    /// The version of this build.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self(0, 0, 0))
    }

    /// The disk image's name, which `scripts/dmg.sh` gives it.
    fn image(self) -> String {
        format!("Terminal-SVG-{self}-arm64.dmg")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Its page on GitHub, with its notes.
    pub page: String,
    /// The disk image and its checksum file, if the release has both.
    image: Option<(String, String)>,
    /// The image's size in bytes, as GitHub has it.
    pub size: u64,
}

#[cfg(any(test, feature = "app-driver"))]
impl Release {
    /// A made-up one, from a version that isn't out yet.
    pub fn sample() -> Self {
        Self {
            version: Version(9, 1, 0),
            page: RELEASES.into(),
            image: None,
            size: 10_000_000,
        }
    }
}

/// How this copy was installed, which says how it is updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// Put in place by hand. It replaces itself.
    Direct(PathBuf),
    /// From the Homebrew cask.
    Homebrew,
    /// Run from a build folder.
    NotInstalled,
    /// Run by macOS from a temporary copy, as it does for an app opened from
    /// its disk image. It has to be moved to Applications first.
    Translocated,
}

impl Install {
    /// How the running program was installed.
    pub fn find() -> Self {
        if cfg!(debug_assertions) {
            return Self::NotInstalled;
        }
        // Started through Homebrew's link, the path is the link's.
        match std::env::current_exe().and_then(|exe| exe.canonicalize()) {
            Ok(exe) => Self::of(&exe, &BREW.map(Path::new)),
            Err(_) => Self::NotInstalled,
        }
    }

    fn of(exe: &Path, brew: &[&Path]) -> Self {
        // It is at Name.app/Contents/MacOS/name.
        let bundle = exe
            .ancestors()
            .nth(3)
            .filter(|b| b.extension().is_some_and(|e| e == "app"));
        let Some(bundle) = bundle else {
            return Self::NotInstalled;
        };
        if exe
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Self::Translocated;
        }
        let in_applications = bundle.parent().is_some_and(|p| p.ends_with("Applications"));
        let cask = |prefix: &&Path| {
            std::fs::read_dir(prefix.join("Caskroom").join(CASK)).is_ok_and(|entries| {
                entries
                    .flatten()
                    .any(|e| !e.file_name().to_string_lossy().starts_with('.'))
            })
        };
        if in_applications && brew.iter().any(cask) {
            Self::Homebrew
        } else {
            Self::Direct(bundle.to_path_buf())
        }
    }

    /// Whether a newer release is worth looking for.
    pub fn can_check(&self) -> bool {
        matches!(self, Self::Direct(_) | Self::Homebrew)
    }
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Only ever read over HTTPS, except from this Mac in tests.
fn trusted(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(test) && url.starts_with("http://127.0.0.1:"))
}

fn read(json: &str) -> Result<Release> {
    let answer: Answer = serde_json::from_str(json).context("GitHub's answer made no sense")?;
    if answer.draft || answer.prerelease {
        bail!("the latest release is not finished");
    }
    let version = Version::parse(&answer.tag_name)
        .ok_or_else(|| anyhow!("the latest release has no version"))?;
    // The page is opened in a browser, so it has to be the one expected.
    let page = Some(answer.html_url)
        .filter(|p| p.starts_with("https://github.com/"))
        .unwrap_or_else(|| RELEASES.into());
    let find = |name: &str| {
        answer
            .assets
            .iter()
            .find(|a| a.name == name && trusted(&a.browser_download_url))
    };
    let image = find(&version.image());
    let sum = find(&format!("{}.sha256", version.image()));
    Ok(Release {
        version,
        page,
        size: image.map_or(0, |a| a.size),
        image: image.zip(sum).map(|(i, s)| {
            (
                i.browser_download_url.clone(),
                s.browser_download_url.clone(),
            )
        }),
    })
}

/// Ask GitHub for the latest release. Gives it only if it's newer than this.
pub fn check() -> Result<Option<Release>> {
    let release = read(&text(LATEST)?)?;
    Ok(Some(release).filter(|r| r.version > Version::current()))
}

/// curl, set to give up on a server that goes quiet. It sends nothing but the
/// request: no version, no name, nothing about this Mac.
fn curl(url: &str, most: u64) -> Result<Command> {
    if !trusted(url) {
        bail!("the address is not a secure one");
    }
    let protocols = if cfg!(test) { "=http,https" } else { "=https" };
    let mut curl = Command::new("/usr/bin/curl");
    // First, or it reads the user's own settings for curl.
    curl.arg("--disable")
        .args(["--silent", "--fail", "--location", "--max-redirs", "5"])
        .args(["--proto", protocols, "--proto-redir", protocols])
        .args(["--connect-timeout", "30", "--max-time", "1800"])
        .args(["--speed-limit", "1", "--speed-time", "30"])
        .args(["--max-filesize", &most.to_string()])
        .args(["--user-agent", "terminal-svg", "--url", url])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    Ok(curl)
}

/// What curl's exit code means to a person.
fn trouble(code: Option<i32>) -> anyhow::Error {
    match code {
        Some(18) => anyhow!("the download was cut off"),
        Some(22) => anyhow!("GitHub answered with an error"),
        Some(28) => anyhow!("GitHub did not answer"),
        Some(63) => anyhow!("what GitHub sent is far too large"),
        _ => anyhow!("GitHub could not be reached"),
    }
}

fn text(url: &str) -> Result<String> {
    let answer = curl(url, MOST_TEXT)?
        .output()
        .context("curl would not run")?;
    if !answer.status.success() {
        return Err(trouble(answer.status.code()));
    }
    String::from_utf8(answer.stdout).context("GitHub's answer is not text")
}

/// The SHA-256 in a checksum file: a hash, then the name of the file it's for.
fn sum_in(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let hash = words.next()?;
        let named = words.next()?.trim_start_matches('*');
        let is_hash = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (is_hash && named == name).then(|| hash.to_ascii_lowercase())
    })
}

/// Fetch the disk image into `folder` and check it against its checksum,
/// saying how many bytes have come. One that doesn't match is not kept.
pub fn download(release: &Release, folder: &Path, progress: impl Fn(u64)) -> Result<PathBuf> {
    let (image, sum) = release
        .image
        .as_ref()
        .ok_or_else(|| anyhow!("this release has no app with a checksum"))?;
    let name = release.version.image();
    let wanted = sum_in(&text(sum)?, &name).ok_or_else(|| anyhow!("its checksum made no sense"))?;
    std::fs::create_dir_all(folder)?;
    let path = folder.join(name);
    let result = fetch(image, &path, progress).and_then(|()| {
        if hash_of(&path)? != wanted {
            bail!("the download does not match its checksum, so it was not used");
        }
        Ok(())
    });
    if let Err(e) = result {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

fn fetch(url: &str, to: &Path, progress: impl Fn(u64)) -> Result<()> {
    let mut curl = curl(url, MOST)?
        .arg("--output")
        .arg(to)
        .stdout(Stdio::null())
        .spawn()
        .context("curl would not run")?;
    let status = loop {
        if let Some(status) = curl.try_wait()? {
            break status;
        }
        progress(std::fs::metadata(to).map_or(0, |m| m.len()));
        std::thread::sleep(Duration::from_millis(150));
    };
    match status.success() {
        true => Ok(()),
        false => Err(trouble(status.code())),
    }
}

fn hash_of(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let (mut hash, mut part) = (Sha256::new(), vec![0; 1 << 16]);
    loop {
        match file.read(&mut part)? {
            0 => break,
            n => hash.update(&part[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Put the app in the disk image in place of the one at `bundle`. It has to be
/// the right version, signed by whoever signed the installed one, and an app
/// that macOS would open. If anything fails the installed one stays.
pub fn install(image: &Path, bundle: &Path, version: Version) -> Result<()> {
    let mount = Mount::open(image)?;
    let new = mount.0.join(APP);
    if !new.is_dir() {
        bail!("the disk image has no app in it");
    }
    check_app(&new, bundle, version)?;
    swap(&new, bundle)
}

fn check_app(new: &Path, bundle: &Path, version: Version) -> Result<()> {
    let info = new.join("Contents/Info.plist");
    let ask = ["-extract", "CFBundleShortVersionString", "raw", "-o", "-"];
    let found = run("/usr/bin/plutil", &ask, &info)?;
    if Version::parse(&String::from_utf8_lossy(&found.stdout)) != Some(version) {
        bail!("the disk image has a different version in it");
    }
    let verify = ["--verify", "--deep", "--strict"];
    if !run("/usr/bin/codesign", &verify, new)?.status.success() {
        bail!("the new app's signature is not valid");
    }
    let team = team_of(bundle).ok_or_else(|| {
        anyhow!("this copy is not signed, so an update cannot be checked against it")
    })?;
    if team_of(new).is_none_or(|t| t != team) {
        bail!("the new app is signed by someone else");
    }
    let assess = ["--assess", "--type", "execute"];
    if !run("/usr/sbin/spctl", &assess, new)?.status.success() {
        bail!("macOS would not open the new app");
    }
    Ok(())
}

/// The team that signed an app, if a registered developer did.
fn team_of(app: &Path) -> Option<String> {
    let said = run("/usr/bin/codesign", &["-dv", "--verbose=2"], app).ok()?;
    String::from_utf8_lossy(&said.stderr)
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(Into::into)
}

/// Copy the new app beside the old one, then swap them by renaming. If the new
/// one can't be moved in, the old one is put back.
fn swap(new: &Path, bundle: &Path) -> Result<()> {
    let (Some(folder), Some(name)) = (bundle.parent(), bundle.file_name()) else {
        bail!("the app is not in a folder");
    };
    let name = name.to_string_lossy();
    let ready = folder.join(format!(".{name}.new"));
    let aside = folder.join(format!(".{name}.old"));
    let clear = |path: &Path| match std::fs::remove_dir_all(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    let cannot = || format!("this account cannot change {}", folder.display());
    clear(&ready).with_context(cannot)?;
    clear(&aside).with_context(cannot)?;
    let copied = Command::new("/usr/bin/ditto").args([new, &ready]).output();
    if !copied
        .context("the new app could not be copied")?
        .status
        .success()
    {
        let _ = clear(&ready);
        bail!("{}", cannot());
    }
    if let Err(e) = std::fs::rename(bundle, &aside) {
        let _ = clear(&ready);
        return Err(e).with_context(cannot);
    }
    if let Err(e) = std::fs::rename(&ready, bundle) {
        let _ = std::fs::rename(&aside, bundle);
        let _ = clear(&ready);
        return Err(e).context("the new app could not be moved into place");
    }
    let _ = clear(&aside);
    Ok(())
}

fn run(program: &str, args: &[&str], path: &Path) -> Result<Output> {
    Command::new(program)
        .args(args)
        .arg(path)
        .output()
        .with_context(|| format!("{program} would not run"))
}

/// A disk image, closed again when this goes.
struct Mount(PathBuf);

impl Mount {
    fn open(image: &Path) -> Result<Self> {
        let at = image.with_extension(format!("{}.mount", std::process::id()));
        let opened = Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-noautoopen"])
            .arg("-mountpoint")
            .args([&at, image])
            .output()
            .context("hdiutil would not run")?;
        if !opened.status.success() {
            bail!("the disk image could not be opened");
        }
        Ok(Self(at))
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        let _ = run("/usr/bin/hdiutil", &["detach", "-force", "-quiet"], &self.0);
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    const IMAGE: &str = "Terminal-SVG-9.0.0-arm64.dmg";

    fn answer(tag: &str, base: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"https://github.com/a/b","assets":[
            {{"name":"{IMAGE}","size":5,"browser_download_url":"{base}/image"}},
            {{"name":"{IMAGE}.sha256","browser_download_url":"{base}/sum"}}]}}"#
        )
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tsvg-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn versions_are_three_numbers_in_order() {
        let v = |t| Version::parse(t).unwrap();
        assert!(v("v1.10.0") > v("1.9.9"));
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
        for bad in ["", "v", "1.2", "1.2.3.4", "1.2.3-beta", "1..3", "-1.2.3"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(Version::current() >= v("1.0.0"));
    }

    #[test]
    fn a_release_is_read_and_only_files_over_https_are_used() {
        let r = read(&answer("v9.0.0", "https://github.com/x")).unwrap();
        assert_eq!((r.version, r.size), (Version(9, 0, 0), 5));
        assert!(r.image.is_some());
        let r = read(&answer("v9.0.0", "http://github.com/x")).unwrap();
        assert!(r.image.is_none());
        assert!(curl("http://github.com/x", 1).is_err());
        // An image for some other version is not this release's.
        let r = read(&answer("v9.0.1", "https://github.com/x")).unwrap();
        assert!(r.image.is_none());
        assert!(read(&answer("nightly", "https://github.com/x")).is_err());
        assert!(read("<html>").is_err());
        let odd = r#"{"tag_name":"v0.6.0","html_url":"javascript:x"}"#;
        assert_eq!(read(odd).unwrap().page, RELEASES);
    }

    #[test]
    fn a_checksum_is_for_the_file_it_names() {
        let hash = "A".repeat(64);
        let text = format!("{}  other.dmg\n{hash}  {IMAGE}\n", "b".repeat(64));
        assert_eq!(sum_in(&text, IMAGE), Some("a".repeat(64)));
        assert_eq!(sum_in(&hash, IMAGE), None);
        assert_eq!(sum_in(&format!("abc  {IMAGE}"), IMAGE), None);
    }

    /// Serves an image and its checksum from this Mac.
    fn server(sum: &str) -> String {
        let sum = sum.to_string();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let mut stream = stream.unwrap();
                let mut asked = [0; 2048];
                let n = stream.read(&mut asked).unwrap();
                let body = if asked[..n].starts_with(b"GET /sum") {
                    format!("{sum}  {IMAGE}\n")
                } else {
                    "hello".into()
                };
                let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length:";
                write!(stream, "{head} {}\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        base
    }

    #[test]
    fn a_download_is_kept_only_if_it_matches() {
        let dir = folder("download");
        let right = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let release = read(&answer("v9.0.0", &server(right))).unwrap();
        let path = download(&release, &dir, |_| ()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        std::fs::remove_file(path).unwrap();

        let release = read(&answer("v9.0.0", &server(&"0".repeat(64)))).unwrap();
        let e = download(&release, &dir, |_| ()).unwrap_err();
        assert!(e.to_string().contains("checksum"), "{e}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_copy_homebrew_installed_is_left_to_it() {
        let dir = folder("brew");
        let find = |exe: &str| Install::of(Path::new(exe), &[&dir]);
        let exe = "/Applications/Terminal SVG.app/Contents/MacOS/terminal-svg";
        let direct = Install::Direct("/Applications/Terminal SVG.app".into());
        assert_eq!(find(exe), direct);
        // What is left once a cask has been removed.
        std::fs::create_dir_all(dir.join("Caskroom/terminal-svg/.metadata")).unwrap();
        assert_eq!(find(exe), direct);
        std::fs::create_dir_all(dir.join("Caskroom/terminal-svg/1.0.0")).unwrap();
        assert_eq!(find(exe), Install::Homebrew);
        assert_eq!(
            find("/code/target/release/terminal-svg"),
            Install::NotInstalled
        );
        let moved =
            "/private/var/T/AppTranslocation/1/d/Terminal SVG.app/Contents/MacOS/terminal-svg";
        assert_eq!(find(moved), Install::Translocated);
        assert!(!find(moved).can_check());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_app_nobody_signed_is_not_installed() {
        let dir = folder("image");
        let (old, new) = (dir.join(APP), dir.join("image").join(APP));
        for (app, text) in [(&old, "old"), (&new, "new")] {
            std::fs::create_dir_all(app.join("Contents")).unwrap();
            std::fs::write(app.join("file"), text).unwrap();
        }
        let plist = r#"<plist version="1.0"><dict><key>CFBundleShortVersionString</key>
            <string>9.0.0</string></dict></plist>"#;
        std::fs::write(new.join("Contents/Info.plist"), plist).unwrap();
        let image = dir.join(IMAGE);
        let made = Command::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-fs", "HFS+", "-srcfolder"])
            .args([&dir.join("image"), &image])
            .status();
        assert!(made.unwrap().success());

        let e = install(&image, &old, Version(9, 1, 0)).unwrap_err();
        assert!(e.to_string().contains("different version"), "{e}");
        let e = install(&image, &old, Version(9, 0, 0)).unwrap_err();
        assert!(e.to_string().contains("signature"), "{e}");
        assert_eq!(std::fs::read_to_string(old.join("file")).unwrap(), "old");
        // The old app, the image and what it was made from: it was closed again.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_new_app_takes_the_old_ones_place() {
        let dir = folder("swap");
        let (old, new) = (dir.join(APP), dir.join("image").join(APP));
        for (app, text) in [(&old, "old"), (&new, "new")] {
            std::fs::create_dir_all(app).unwrap();
            std::fs::write(app.join("file"), text).unwrap();
        }
        // Neither is signed, so it must not get as far as swapping them.
        assert!(check_app(&new, &old, Version(9, 0, 0)).is_err());
        swap(&new, &old).unwrap();
        assert_eq!(std::fs::read_to_string(old.join("file")).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        // An app that is missing leaves the installed one as it was.
        assert!(swap(&dir.join("none.app"), &old).is_err());
        assert_eq!(std::fs::read_to_string(old.join("file")).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
