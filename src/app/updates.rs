//! Where an update has got to, for every screen that shows it.
//!
//! The app looks a few seconds after it opens and once a day after that,
//! unless that is turned off, and says so once if there is a new version.
//! Nothing is downloaded until someone asks for it.

use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::*;

use super::settings::Services;
use super::shell;
use super::update::{self, Install, RELEASES, Release, UPGRADE};

/// Not at once, so it doesn't slow down opening.
const FIRST: Duration = Duration::from_secs(8);
const DAILY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Latest,
    Available(Release),
    /// With the bytes that have come so far.
    Downloading(Release, u64),
    Installing(Release),
    /// In place. A restart opens it.
    Ready(Release),
    /// The release that couldn't be installed, or none when looking failed.
    Failed(Option<Release>, String),
}

impl Phase {
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading(..) | Self::Installing(_)
        )
    }

    /// Whether there is something for the person to do.
    pub fn waiting(&self) -> bool {
        matches!(
            self,
            Self::Available(_) | Self::Ready(_) | Self::Failed(Some(_), _)
        )
    }

    pub fn words(&self) -> String {
        match self {
            Self::Idle => "Not looked for since the app opened.".into(),
            Self::Checking => "Looking for a new version…".into(),
            Self::Latest => "This is the latest version.".into(),
            Self::Available(r) => format!("Version {} is out.", r.version),
            Self::Downloading(r, got) => match got.saturating_mul(100).checked_div(r.size) {
                Some(part) => format!("Downloading {}, {}%", r.version, part.min(100)),
                None => format!("Downloading {}, {} MB", r.version, got / 1_000_000),
            },
            Self::Installing(r) => format!("Checking {} and putting it in place…", r.version),
            Self::Ready(r) => format!("Version {} is in place. Restart to use it.", r.version),
            Self::Failed(None, why) => format!("Could not look for updates: {why}."),
            Self::Failed(Some(r), why) => format!("{} was not installed: {why}.", r.version),
        }
    }
}

pub struct Updates {
    pub install: Install,
    pub phase: Phase,
}

struct Shared(Entity<Updates>);

impl Global for Shared {}

impl Updates {
    /// Look now and then, for as long as the app is open.
    pub fn start(cx: &mut App) {
        let updates = cx.new(|_| {
            let mut updates = Self {
                install: Install::find(),
                phase: Phase::Idle,
            };
            updates.pretend();
            updates
        });
        cx.set_global(Shared(updates.clone()));
        if !updates.read(cx).install.can_check() {
            return;
        }
        cx.spawn(async move |cx| {
            let mut wait = FIRST;
            loop {
                cx.background_executor().timer(wait).await;
                wait = DAILY;
                updates.update(cx, |this, cx| {
                    let idle = matches!(
                        this.phase,
                        Phase::Idle | Phase::Latest | Phase::Failed(None, _)
                    );
                    if idle && Services::get(cx).settings.check_for_updates {
                        this.look(false, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub fn shared(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    /// Ask GitHub. An answer nobody `asked` for is only worth saying if there
    /// is something new.
    pub fn look(&mut self, asked: bool, cx: &mut Context<Self>) {
        if self.phase.busy() || matches!(self.phase, Phase::Ready(_)) || !self.install.can_check() {
            return;
        }
        self.phase = Phase::Checking;
        let work = cx.background_executor().spawn(async { update::check() });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.phase = match answer {
                    Ok(Some(release)) => {
                        if !asked {
                            let text = format!("Version {} is out. See About.", release.version);
                            shell::tell(text, cx);
                        }
                        Phase::Available(release)
                    }
                    Ok(None) => Phase::Latest,
                    // It looks again tomorrow, so this isn't worth a message.
                    Err(e) => Phase::Failed(None, e.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The button for whatever comes next, if there is anything.
    pub fn next(&self) -> Option<&'static str> {
        match (&self.phase, &self.install) {
            (Phase::Available(_), Install::Homebrew) => Some("Copy the command"),
            (Phase::Available(_), Install::Direct(_)) => Some("Install update"),
            (Phase::Failed(Some(_), _), _) => Some("Try again"),
            (Phase::Ready(_), _) => Some("Restart"),
            _ => None,
        }
    }

    /// Do it: copy the command, fetch and install, or restart.
    pub fn go_on(&mut self, cx: &mut Context<Self>) {
        match (&self.phase, &self.install) {
            (Phase::Ready(_), Install::Direct(bundle)) => shell::restart(bundle.clone(), cx),
            (Phase::Available(r) | Phase::Failed(Some(r), _), Install::Direct(_)) => {
                let release = r.clone();
                self.fetch(release, cx);
            }
            (Phase::Available(_), Install::Homebrew) => {
                cx.write_to_clipboard(ClipboardItem::new_string(UPGRADE.into()));
                shell::tell("Command copied".into(), cx);
            }
            _ => {}
        }
    }

    pub fn page(&self) -> String {
        match &self.phase {
            Phase::Available(r) | Phase::Ready(r) | Phase::Failed(Some(r), _) => r.page.clone(),
            _ => RELEASES.into(),
        }
    }

    fn fetch(&mut self, release: Release, cx: &mut Context<Self>) {
        let Install::Direct(bundle) = self.install.clone() else {
            return;
        };
        let folder = Services::get(cx).updates_dir();
        self.phase = Phase::Downloading(release.clone(), 0);
        let (send, mut heard) = futures::channel::mpsc::unbounded();
        let wanted = release.clone();
        // Closes the channel when it ends, well or badly.
        let download = cx.background_executor().spawn(async move {
            update::download(&wanted, &folder, move |got| {
                let _ = send.unbounded_send(got);
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some(got) = heard.next().await {
                let phase = Phase::Downloading(release.clone(), got);
                let _ = this.update(cx, |this, cx| {
                    if this.phase.words() != phase.words() {
                        cx.notify();
                    }
                    this.phase = phase;
                });
            }
            let result = match download.await {
                Ok(image) => {
                    let _ = this.update(cx, |this, cx| {
                        this.phase = Phase::Installing(release.clone());
                        cx.notify();
                    });
                    let version = release.version;
                    cx.background_executor()
                        .spawn(async move {
                            let done = update::install(&image, &bundle, version);
                            let _ = std::fs::remove_file(&image);
                            done
                        })
                        .await
                }
                Err(e) => Err(e),
            };
            let _ = this.update(cx, |this, cx| {
                this.phase = match result {
                    Ok(()) => Phase::Ready(release),
                    Err(e) => Phase::Failed(Some(release), e.to_string()),
                };
                shell::tell(this.phase.words(), cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Show a step without a release or a network, to take a picture of it.
    #[cfg(feature = "app-driver")]
    fn pretend(&mut self) {
        let Ok(step) = std::env::var("TERMINAL_SVG_DRIVER_UPDATE") else {
            return;
        };
        let release = Release::sample();
        self.install = match step.as_str() {
            "homebrew" => Install::Homebrew,
            "translocated" => Install::Translocated,
            _ => Install::Direct("/nowhere/Terminal SVG.app".into()),
        };
        self.phase = match step.as_str() {
            "idle" | "translocated" => Phase::Idle,
            "latest" => Phase::Latest,
            "downloading" => Phase::Downloading(release, 4_200_000),
            "ready" => Phase::Ready(release),
            "failed" => Phase::Failed(
                Some(release),
                "the new app is signed by someone else".into(),
            ),
            "offline" => Phase::Failed(None, "GitHub could not be reached".into()),
            _ => Phase::Available(release),
        };
    }

    #[cfg(not(feature = "app-driver"))]
    fn pretend(&mut self) {}
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` of its own, which `super::*` brings along.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn what_comes_next_fits_how_it_was_installed() {
        let next = |install: Install, phase: Phase| Updates { install, phase }.next();
        let direct = || Install::Direct("/Applications/Terminal SVG.app".into());
        let new = || Phase::Available(Release::sample());
        assert_eq!(next(direct(), new()), Some("Install update"));
        assert_eq!(next(Install::Homebrew, new()), Some("Copy the command"));
        assert_eq!(next(direct(), Phase::Latest), None);
        let failed = Phase::Failed(Some(Release::sample()), "x".into());
        assert!(failed.waiting());
        assert_eq!(next(direct(), failed), Some("Try again"));
        assert!(!Phase::Failed(None, "x".into()).waiting());
    }

    #[test]
    fn progress_is_said_even_when_the_size_is_not_known() {
        let mut release = Release::sample();
        let words = |r: &Release, got| Phase::Downloading(r.clone(), got).words();
        assert_eq!(words(&release, 4_200_000), "Downloading 9.1.0, 42%");
        assert_eq!(words(&release, 99_000_000), "Downloading 9.1.0, 100%");
        release.size = 0;
        assert_eq!(words(&release, 4_200_000), "Downloading 9.1.0, 4 MB");
    }
}
