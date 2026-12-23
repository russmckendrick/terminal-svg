//! The window, and which screen it is showing.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::{StyledExt as _, WindowExt as _};
use gpui_kit::*;

use super::editor::Editor;
use super::follow::Follow;
use super::library::LibraryView;
use super::palette::{self, Palette};
use super::preferences::{Page, PreferencesView};
use super::recording::Recording;
use super::settings::Services;
use super::updates::Updates;
use super::*;

enum Screen {
    Library,
    Editor(Entity<Editor>),
    Recording(Entity<Recording>),
    Follow(Entity<Follow>),
    Preferences(Entity<PreferencesView>),
}

pub struct Shell {
    screen: Screen,
    library: Entity<LibraryView>,
    focus: FocusHandle,
    _appearance: Subscription,
}

#[derive(Default)]
struct MainWindow {
    window: Option<(AnyWindowHandle, WeakEntity<Shell>)>,
    /// Asked for while the window was still opening.
    waiting: Option<Option<PathBuf>>,
    /// To show once it has.
    page: Option<Page>,
}

impl Global for MainWindow {}

/// Bring the window forward, opening it if need be, and a file in it.
pub fn show(file: Option<PathBuf>, cx: &mut App) {
    // The window itself may be asking, and can't be reached while it does.
    cx.defer(move |cx| {
        if let Some((window, shell)) = cx.default_global::<MainWindow>().window.clone() {
            let shown = window.update(cx, |_, window, cx| {
                window.activate_window();
                if let Some(file) = &file {
                    let _ = shell.update(cx, |shell, cx| shell.open(file, window, cx));
                }
            });
            if shown.is_ok() {
                return;
            }
        }
        let state = cx.default_global::<MainWindow>();
        if state.waiting.replace(file).is_some() {
            return;
        }
        let bounds = Bounds::centered(None, size(px(1180.), px(780.)), cx);
        let mut options = component::TitleBar::window_options();
        options.window_bounds = Some(WindowBounds::Windowed(bounds));
        options.window_min_size = Some(size(px(900.), px(600.)));
        if let Some(titlebar) = &mut options.titlebar {
            titlebar.title = Some("Terminal SVG".into());
            titlebar.traffic_light_position = Some(point(px(16.), px(18.)));
        }
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(window, cx))
        });
        cx.spawn(async move |cx| match opened.await {
            Ok((window, shell)) => cx.update(|cx| {
                let state = cx.default_global::<MainWindow>();
                state.window = Some((window, shell.downgrade()));
                let file = state.waiting.take().flatten();
                let page = state.page.take();
                let _ = window.update(cx, |_, window, cx| {
                    let guard = shell.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        guard
                            .update(cx, |shell, cx| shell.may_close(window, cx))
                            .unwrap_or(true)
                    });
                    if let Some(file) = file {
                        shell.update(cx, |shell, cx| shell.open(&file, window, cx));
                    }
                    if let Some(page) = page {
                        shell.update(cx, |shell, cx| shell.preferences(page, window, cx));
                    }
                });
            }),
            Err(e) => {
                eprintln!("terminal-svg: could not open a window: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

/// Quit, once anything unsaved has been dealt with.
pub fn quit(cx: &mut App) {
    leave_app(cx, |cx| cx.quit());
}

/// Quit and open the app at `bundle`, which an update has replaced.
pub fn restart(bundle: PathBuf, cx: &mut App) {
    leave_app(cx, |cx| {
        cx.set_restart_path(bundle);
        cx.restart();
    });
}

fn leave_app(cx: &mut App, go: impl FnOnce(&mut App) + 'static) {
    cx.defer(|cx| {
        let Some((window, shell)) = cx.default_global::<MainWindow>().window.clone() else {
            return go(cx);
        };
        // Shared, as a window that has been closed never gets to use it.
        let go = Rc::new(Cell::new(Some(go)));
        let later = Rc::clone(&go);
        let asked = window.update(cx, |_, window, cx| {
            window.activate_window();
            shell.update(cx, |shell, cx| {
                shell.then_leave(window, cx, move |_, _, cx| {
                    if let Some(go) = later.take() {
                        go(cx);
                    }
                })
            })
        });
        if !matches!(asked, Ok(Ok(())))
            && let Some(go) = go.take()
        {
            go(cx);
        }
    });
}

/// Show the About page, and look for a new version if asked to.
pub fn about(look: bool, cx: &mut App) {
    if look {
        Updates::shared(cx).update(cx, |updates, cx| updates.look(true, cx));
    }
    cx.defer(|cx| {
        if let Some((window, shell)) = cx.default_global::<MainWindow>().window.clone() {
            let shown = window.update(cx, |_, window, cx| {
                window.activate_window();
                let _ = shell.update(cx, |shell, cx| shell.preferences(Page::About, window, cx));
            });
            if shown.is_ok() {
                return;
            }
        }
        cx.default_global::<MainWindow>().page = Some(Page::About);
        show(None, cx);
    });
}

/// Say something in the window, if there is one.
pub fn tell(message: String, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some((window, _)) = cx.default_global::<MainWindow>().window.clone() {
            let _ = window.update(cx, |_, window, cx| {
                window.push_notification(Notification::info(message), cx);
            });
        }
    });
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shell = cx.weak_entity();
        let library = cx.new(|cx| LibraryView::new(shell, window, cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            screen: Screen::Library,
            library,
            focus,
            _appearance: window.observe_window_appearance(|_, cx| {
                palette::apply(Services::get(cx).settings.appearance, cx);
            }),
        }
    }

    // --- moving between screens ------------------------------------------

    fn switch(&mut self, screen: Screen, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = screen;
        window.set_window_title(title);
        window.set_window_edited(false);
        cx.notify();
    }

    pub fn show_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.then_leave(window, cx, |shell, window, cx| {
            shell.switch(Screen::Library, "Terminal SVG", window, cx);
            shell.focus.focus(window, cx);
            shell.library.update(cx, |library, cx| library.refresh(cx));
        });
    }

    pub fn open(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.then_leave(window, cx, move |shell, window, cx| {
            shell.open_now(&path, window, cx);
        });
    }

    fn open_now(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if crate::live::watch(path).is_some() {
            return self.follow(path.to_path_buf(), window, cx);
        }
        match Services::open(path, cx) {
            Ok(document) => {
                let name = document.name.clone();
                let editor = cx.new(|cx| Editor::new(document, window, cx));
                self.switch(Screen::Editor(editor), &name, window, cx);
            }
            Err(e) => complain(format!("{e:#}"), window, cx),
        }
    }

    /// A recording that was on screen has finished: open it, without asking
    /// whether to stop it.
    pub fn recorded(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Recording(_) | Screen::Follow(_)) {
            self.open_now(path, window, cx);
        }
    }

    pub fn follow(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        let follow = cx.new(|cx| Follow::new(path, shell, window, cx));
        self.switch(Screen::Follow(follow), "Watching a recording", window, cx);
    }

    /// Start recording a command, or a shell when there is none.
    pub fn record(&mut self, command: String, window: &mut Window, cx: &mut Context<Self>) {
        self.then_leave(window, cx, move |_, window, cx| {
            let shell = cx.weak_entity();
            let started = Recording::start(&command, shell, window, cx);
            match started {
                Ok(recording) => cx.defer_in(window, |shell, window, cx| {
                    shell.switch(Screen::Recording(recording), "Recording", window, cx);
                }),
                Err(e) => complain(format!("{e:#}"), window, cx),
            }
        });
    }

    fn preferences(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if let Screen::Preferences(view) = &self.screen {
            return view.update(cx, |view, cx| view.turn_to(page, cx));
        }
        self.then_leave(window, cx, move |shell, window, cx| {
            let view = cx.new(|cx| PreferencesView::new(page, cx));
            shell.switch(Screen::Preferences(view), "Settings", window, cx);
        });
    }

    /// Do something that leaves this screen, asking first if that would
    /// lose work.
    fn then_leave(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        go: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (question, detail, answers) = match &self.screen {
            Screen::Editor(editor) if editor.read(cx).has_unsaved_edits() => (
                format!("Save the changes to “{}”?", editor.read(cx).name()),
                "Your edits to the recording will be lost if you don’t save them.",
                ["Save", "Don’t Save", "Cancel"],
            ),
            Screen::Recording(_) => (
                "Stop recording?".to_string(),
                "What has been recorded so far can be kept.",
                ["Stop and Keep", "Discard", "Cancel"],
            ),
            screen => {
                if let Screen::Editor(editor) = screen {
                    editor.update(cx, |editor, cx| editor.leaving(window, cx));
                }
                return go(self, window, cx);
            }
        };
        let answer = window.prompt(PromptLevel::Warning, &question, Some(detail), &answers, cx);
        cx.spawn_in(window, async move |shell, cx| {
            let answer = answer.await.unwrap_or(2);
            let _ = shell.update_in(cx, |shell, window, cx| {
                let left = match &shell.screen {
                    _ if answer == 2 => false,
                    Screen::Editor(editor) => editor.update(cx, |editor, cx| {
                        let saved = answer == 1 || editor.save(window, cx);
                        if saved {
                            editor.leaving(window, cx);
                        }
                        saved
                    }),
                    Screen::Recording(recording) => {
                        let keep = answer == 0;
                        recording.update(cx, |recording, cx| recording.end(keep, window, cx));
                        true
                    }
                    _ => true,
                };
                if left {
                    go(shell, window, cx);
                }
            });
        })
        .detach();
    }

    /// Whether the window can close now. If not, a question is on screen,
    /// and its answer closes the window.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let busy = match &self.screen {
            Screen::Editor(editor) => editor.read(cx).has_unsaved_edits(),
            Screen::Recording(_) => true,
            _ => false,
        };
        if busy {
            self.then_leave(window, cx, |_, window, _| window.remove_window());
        } else if let Screen::Editor(editor) = &self.screen {
            editor.update(cx, |editor, cx| editor.leaving(window, cx));
        }
        !busy
    }

    // --- menu commands ---------------------------------------------------

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |shell, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = shell.update_in(cx, |shell, window, cx| shell.open(&path, window, cx));
            }
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.screen {
            Screen::Library => window.remove_window(),
            _ => self.show_library(window, cx),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let screen: AnyElement = match &self.screen {
            Screen::Library => self.library.clone().into_any_element(),
            Screen::Editor(view) => view.clone().into_any_element(),
            Screen::Recording(view) => view.clone().into_any_element(),
            Screen::Follow(view) => view.clone().into_any_element(),
            Screen::Preferences(view) => view.clone().into_any_element(),
        };
        // After a screen goes, nothing may be left holding the focus, and
        // then no menu command would arrive here.
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        div()
            .track_focus(&self.focus)
            .size_full()
            .v_flex()
            .bg(p.paper)
            .text_color(p.ink)
            .on_action(cx.listener(|this, _: &Open, window, cx| this.choose_file(window, cx)))
            .on_action(cx.listener(|this, _: &ShowLibrary, window, cx| {
                this.show_library(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewRecording, window, cx| {
                this.record(String::new(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &Preferences, window, cx| {
                this.preferences(Page::Settings, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx)))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                if let Some(path) = files.paths().first().cloned() {
                    this.open(&path, window, cx);
                }
            }))
            .child(screen)
    }
}

/// Say that something went wrong.
pub fn complain(message: String, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(message), cx);
}

/// Say that something was done.
pub fn confirm(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::success(message), cx);
}
