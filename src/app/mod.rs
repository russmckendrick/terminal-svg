//! The desktop app: record, tidy up, style and export, on GPUI.
//!
//! Everything that isn't a window lives outside this module, in `document`,
//! `timeline`, `library`, `capture` and `live`, where it can be tested
//! without one.

mod editor;
mod events;
mod export;
mod follow;
mod inspector;
mod library;
mod palette;
mod player;
mod preferences;
mod recording;
mod settings;
mod shell;
mod stage;
mod update;
mod updates;
mod widgets;

use std::path::PathBuf;

use anyhow::Result;
use gpui_kit::*;

use crate::options::RenderOptions;
use settings::Services;

actions!(
    terminal_svg,
    [
        About,
        AddMark,
        CheckForUpdates,
        ClearSelection,
        Close,
        CopyMarkdown,
        CutOut,
        Export,
        Hide,
        HideOthers,
        NewRecording,
        NextFrame,
        Open,
        PlayPause,
        PreviousFrame,
        Preferences,
        Quit,
        Redo,
        Save,
        ShowLibrary,
        SkipAhead,
        ToStart,
        ToEnd,
        Undo,
        ZoomActual,
        ZoomFit,
    ]
);

pub struct Launch {
    /// A file to open straight away.
    pub open: Option<PathBuf>,
    pub library: PathBuf,
    pub defaults: RenderOptions,
    /// The config file, whether or not there is one yet.
    pub config: PathBuf,
    /// Where the app keeps its settings; its usual place when unset.
    pub data: Option<PathBuf>,
}

/// Run the app until it is quit.
pub fn run(launch: Launch) -> Result<()> {
    let data = match launch.data {
        Some(data) => data,
        None => default_data_dir()?,
    };
    let services = Services::new(launch.library, launch.defaults, launch.config, data);

    let application = gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .with_quit_mode(QuitMode::Explicit);
    application.on_reopen(|cx| {
        cx.spawn(async |cx| cx.update(|cx| shell::show(None, cx)))
            .detach();
    });
    // Files opened from Finder arrive as file:// addresses.
    let (opened, files) = async_channel();
    application.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|u| file_from_url(u)) {
            let _ = opened.unbounded_send(path);
        }
    });

    application.run(move |cx| {
        gpui_kit::init(cx);
        let fonts = [crate::font::assets::regular(), crate::font::assets::bold()];
        let _ = cx
            .text_system()
            .add_fonts(fonts.into_iter().map(Into::into).collect());
        cx.set_global(services);
        palette::apply(Services::get(cx).settings.appearance, cx);
        updates::Updates::start(cx);
        bind_keys(cx);
        cx.on_action(|_: &Quit, cx| shell::quit(cx));
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &About, cx| shell::about(false, cx));
        cx.on_action(|_: &CheckForUpdates, cx| shell::about(true, cx));
        // With a window open its own handlers come first; these open one.
        cx.on_action(|_: &ShowLibrary, cx| shell::show(None, cx));
        cx.on_action(|_: &Open, cx| shell::show(None, cx));
        cx.on_action(|_: &NewRecording, cx| shell::show(None, cx));
        set_menus(cx);
        // Being driven by a script is no reason to take the screen.
        if !(cfg!(feature = "app-driver") && std::env::var_os("GPUI_KIT_DRIVER").is_some()) {
            cx.activate(true);
        }
        cx.spawn(async move |cx| {
            // Not straight from here: work put off while launching would
            // wait for the next event.
            cx.update(|cx| shell::show(launch.open, cx));
            let mut files = files;
            while let Some(path) = files.next().await {
                cx.update(|cx| shell::show(Some(path), cx));
            }
        })
        .detach();
    });
    Ok(())
}

fn async_channel() -> (
    futures::channel::mpsc::UnboundedSender<PathBuf>,
    futures::channel::mpsc::UnboundedReceiver<PathBuf>,
) {
    futures::channel::mpsc::unbounded()
}

use futures::StreamExt as _;

fn default_data_dir() -> Result<PathBuf> {
    let home = std::env::home_dir().ok_or_else(|| anyhow::anyhow!("no home folder"))?;
    Ok(home.join("Library/Application Support/Terminal SVG"))
}

/// `file:///a%20b.cast` to a path.
fn file_from_url(url: &str) -> Option<PathBuf> {
    let encoded = url.strip_prefix("file://")?.as_bytes();
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut i = 0;
    while i < encoded.len() {
        let hex = encoded
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (encoded[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                i += 3;
            }
            (byte, _) => {
                bytes.push(byte);
                i += 1;
            }
        }
    }
    Some(PathBuf::from(String::from_utf8(bytes).ok()?))
}

fn bind_keys(cx: &mut App) {
    const EDITOR: Option<&str> = Some("Editor && !Input && !Slider");
    // While recording, every key without ⌘ belongs to the terminal.
    const TERMINAL: Option<&str> = Some("Terminal");
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-,", Preferences, None),
        KeyBinding::new("cmd-w", Close, None),
        KeyBinding::new("cmd-o", Open, None),
        KeyBinding::new("cmd-n", NewRecording, None),
        KeyBinding::new("cmd-l", ShowLibrary, None),
        KeyBinding::new("cmd-s", Save, None),
        KeyBinding::new("cmd-e", Export, None),
        KeyBinding::new("cmd-shift-c", CopyMarkdown, None),
        KeyBinding::new("cmd-z", Undo, EDITOR),
        KeyBinding::new("cmd-shift-z", Redo, EDITOR),
        KeyBinding::new("cmd-0", ZoomFit, None),
        KeyBinding::new("cmd-1", ZoomActual, None),
        KeyBinding::new("space", PlayPause, EDITOR),
        KeyBinding::new("left", PreviousFrame, EDITOR),
        KeyBinding::new("right", NextFrame, EDITOR),
        KeyBinding::new("home", ToStart, EDITOR),
        KeyBinding::new("end", ToEnd, EDITOR),
        KeyBinding::new("escape", ClearSelection, EDITOR),
        KeyBinding::new("backspace", CutOut, EDITOR),
        KeyBinding::new("cmd-m", AddMark, TERMINAL),
        KeyBinding::new("tab", NoAction {}, TERMINAL),
        KeyBinding::new("shift-tab", NoAction {}, TERMINAL),
        KeyBinding::new("escape", NoAction {}, TERMINAL),
    ]);
}

fn set_menus(cx: &mut App) {
    let menu = |name: &str, items| Menu {
        name: name.to_string().into(),
        items,
        disabled: false,
    };
    cx.set_menus([
        menu(
            "Terminal SVG",
            vec![
                MenuItem::action("About Terminal SVG", About),
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::separator(),
                MenuItem::action("Settings…", Preferences),
                MenuItem::separator(),
                MenuItem::action("Hide Terminal SVG", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::separator(),
                MenuItem::action("Quit Terminal SVG", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("New Recording", NewRecording),
                MenuItem::action("Open…", Open),
                MenuItem::action("Library", ShowLibrary),
                MenuItem::separator(),
                MenuItem::action("Save", Save),
                MenuItem::action("Export…", Export),
                MenuItem::separator(),
                MenuItem::action("Close", Close),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", component::input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", component::input::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", component::input::Paste, OsAction::Paste),
                MenuItem::os_action(
                    "Select All",
                    component::input::SelectAll,
                    OsAction::SelectAll,
                ),
                MenuItem::separator(),
                MenuItem::action("Copy as Markdown", CopyMarkdown),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Fit to Window", ZoomFit),
                MenuItem::action("Actual Size", ZoomActual),
            ],
        ),
        menu(
            "Recording",
            vec![
                MenuItem::action("Play or Pause", PlayPause),
                MenuItem::action("Previous Frame", PreviousFrame),
                MenuItem::action("Next Frame", NextFrame),
                MenuItem::separator(),
                MenuItem::action("Cut Out Selection", CutOut),
                MenuItem::action("Skip Ahead Over Selection", SkipAhead),
                MenuItem::separator(),
                MenuItem::action("Add Mark", AddMark),
            ],
        ),
    ]);
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` of its own, which `super::*` brings along.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn finder_addresses_become_paths() {
        assert_eq!(
            file_from_url("file:///Users/a/My%20demo%C3%A9.cast"),
            Some("/Users/a/My demoé.cast".into())
        );
        assert_eq!(file_from_url("https://example.com"), None);
    }
}
