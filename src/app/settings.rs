//! What the app remembers between runs, and what every screen shares.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

use super::palette::Appearance;
use crate::document::{Document, write_atomically};
use crate::library::Library;
use crate::options::RenderOptions;

/// A recording's look. A `.cast` has nowhere to keep one, so it lives here.
#[derive(Clone, Serialize, Deserialize)]
pub struct Look {
    options: RenderOptions,
    pair: (String, String),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub appearance: Appearance,
    /// Terminal size for new recordings.
    pub size: Option<(u16, u16)>,
    /// Look for a new release when the app opens, and once a day.
    pub check_for_updates: bool,
    pub looks: BTreeMap<PathBuf, Look>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            size: None,
            check_for_updates: true,
            looks: BTreeMap::new(),
        }
    }
}

pub struct Services {
    pub library: Arc<Library>,
    /// The user's defaults from the config file.
    pub defaults: RenderOptions,
    pub config: PathBuf,
    pub settings: Settings,
    data: PathBuf,
}

impl Global for Services {}

impl Services {
    pub fn new(library: PathBuf, defaults: RenderOptions, config: PathBuf, data: PathBuf) -> Self {
        // Settings that can't be read are worth losing, not worth failing for.
        let settings = std::fs::read(data.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            library: Arc::new(Library::new(library)),
            defaults,
            config,
            settings,
            data,
        }
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn library(cx: &App) -> Arc<Library> {
        Arc::clone(&Self::get(cx).library)
    }

    /// Change the settings and keep them.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
        let services = cx.global_mut::<Self>();
        change(&mut services.settings);
        let saved = std::fs::create_dir_all(&services.data)
            .map_err(anyhow::Error::from)
            .and_then(|()| Ok(serde_json::to_vec_pretty(&services.settings)?))
            .and_then(|json| write_atomically(&services.data.join("settings.json"), &json));
        if let Err(e) = saved {
            eprintln!("terminal-svg: settings not saved: {e:#}");
        }
    }

    /// Open a file, in the look it was last given.
    pub fn open(path: &Path, cx: &App) -> anyhow::Result<Document> {
        let services = Self::get(cx);
        let mut document = Document::open(path, &services.defaults)?;
        if let Some(look) = services.settings.looks.get(path) {
            document.restore_look(look.options.clone(), look.pair.clone());
        }
        Ok(document)
    }

    /// Keep a document's look. An SVG carries its own.
    pub fn keep_look(document: &Document, cx: &mut App) {
        let Some(path) = document.path.clone() else {
            return;
        };
        if crate::document::is_svg(&path) {
            return;
        }
        let look = Look {
            options: document.options().clone(),
            pair: document.state().pair.clone(),
        };
        Self::update(cx, |settings| {
            settings.looks.insert(path, look);
        });
    }

    pub fn look_moved(from: &Path, to: &Path, cx: &mut App) {
        Self::update(cx, |settings| {
            if let Some(look) = settings.looks.remove(from) {
                settings.looks.insert(to.to_path_buf(), look);
            }
        });
    }

    pub fn recording_size(cx: &App) -> (u16, u16) {
        Self::get(cx).settings.size.unwrap_or((80, 24))
    }

    /// Where a new version is downloaded to.
    pub fn updates_dir(&self) -> PathBuf {
        self.data.join("updates")
    }

    pub fn use_library(cx: &mut App, folder: PathBuf) -> anyhow::Result<()> {
        let services = cx.global_mut::<Self>();
        crate::config::set_library(&services.config, &folder)?;
        services.library = Arc::new(Library::new(folder));
        Ok(())
    }
}
