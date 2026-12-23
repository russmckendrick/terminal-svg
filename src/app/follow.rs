//! Watching an AI assistant record: its steps on one side, the screen it
//! sees on the other, and a way to stop it.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::*;

use super::palette::{MONO, Palette, color};
use super::settings::Services;
use super::shell::{Shell, complain};
use super::stage::paint_screen;
use super::widgets::*;
use crate::cast::{self, EventData};
use crate::live::{self, Info, Step};
use crate::render::CursorStyle as TermCursor;
use crate::render::metrics;
use crate::term::Interpreter;
use crate::term::screen::Screen;
use crate::theme::{Theme, builtin};

struct View {
    screen: Screen,
    cursor: Option<(usize, usize)>,
    rows: usize,
    elapsed: f64,
}

pub struct Follow {
    path: PathBuf,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    info: Option<Info>,
    steps: Vec<Step>,
    view: Option<Rc<View>>,
    theme: Rc<Theme>,
    stopping: bool,
    _watch: Task<()>,
}

impl Follow {
    pub fn new(
        path: PathBuf,
        shell: WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let theme = match Services::get(cx).defaults.theme() {
            "auto" => "dracula".to_string(),
            name => name.to_string(),
        };
        let theme = builtin::load(&theme)
            .or_else(|_| builtin::load("dracula"))
            .expect("the built-in theme loads");
        let watched = path.clone();
        let watch = cx.spawn_in(window, async move |this, cx| {
            loop {
                let path = watched.clone();
                let seen = cx
                    .background_spawn(async move { (live::watch(&path), read(&path)) })
                    .await;
                let (Some((info, steps)), view) = seen else {
                    break;
                };
                let kept = this.update(cx, |this, cx| {
                    this.info = Some(info);
                    this.steps = steps;
                    if let Some(view) = view {
                        this.view = Some(Rc::new(view));
                    }
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
            // It has finished: what was live is now a recording like any other.
            let _ = this.update_in(cx, |this, window, cx| {
                let (shell, path) = (this.shell.clone(), this.path.clone());
                window.defer(cx, move |window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.recorded(&path, window, cx));
                });
            });
        });
        Self {
            path,
            shell,
            focus,
            info: None,
            steps: Vec::new(),
            view: None,
            theme: Rc::new(theme),
            stopping: false,
            _watch: watch,
        }
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match live::request_stop(&self.path) {
            Ok(()) => self.stopping = true,
            Err(e) => complain(format!("{e:#}"), window, cx),
        }
        cx.notify();
    }

    fn step(&self, i: usize, cx: &App) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let last = i + 1 == self.steps.len();
        let (label, what) = match &self.steps[i] {
            Step::Typed(text) => ("Typed", text.clone()),
            Step::Pressed(keys) => ("Pressed", keys.clone()),
            Step::WaitingFor(text) if last => ("Waiting for", text.clone()),
            Step::WaitingFor(text) => ("Waited for", text.clone()),
            Step::Saw(text) => ("Saw", text.clone()),
        };
        div()
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .mt(px(6.))
                    .size(px(7.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(if last { p.red } else { p.soft }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_medium().child(label))
                    .child(
                        soft(what, cx)
                            .font_family(MONO)
                            .text_size(px(12.))
                            .line_clamp(3),
                    ),
            )
    }
}

/// The screen so far. The last line may be half written, so it's left out
/// until it's whole.
fn read(path: &std::path::Path) -> Option<View> {
    let bytes = std::fs::read(path).ok()?;
    let whole = bytes.iter().rposition(|b| *b == b'\n')? + 1;
    let (header, events) = cast::parse(&bytes[..whole]).ok()?;
    let mut term = Interpreter::new(header.width, header.height);
    let mut elapsed = 0.0;
    for event in &events {
        elapsed = event.time;
        match &event.data {
            EventData::Output(text) => term.feed(text),
            EventData::Resize { cols, rows } => term.resize(*cols, *rows),
            EventData::Other { .. } => {}
        }
    }
    Some(View {
        screen: term.snapshot(),
        cursor: term.cursor(),
        rows: header.height,
        elapsed,
    })
}

/// A folder as a shell prompt shows it, with `~` for the home folder.
fn from_home(folder: &Path) -> String {
    let short = std::env::home_dir()
        // macOS reaches the same folder by more than one name.
        .and_then(|home| home.canonicalize().ok())
        .zip(folder.canonicalize().ok())
        .and_then(|(home, folder)| Some(folder.strip_prefix(home).ok()?.to_path_buf()));
    match short {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

impl Render for Follow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let name = self
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let running = match &self.info {
            Some(Info {
                command: Some(command),
                ..
            }) => command.clone(),
            _ => "A shell".to_string(),
        };
        let folder = self.info.as_ref().map(|i| from_home(&i.cwd));
        let screen = self.view.clone().map(|view| {
            let theme = Rc::clone(&self.theme);
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let Ok(m) = metrics::from_font(crate::font::assets::regular(), 14.0, 1.2)
                    else {
                        return;
                    };
                    let natural = size(
                        view.screen.cols as f32 * m.cell_w,
                        view.screen.rows.len().max(view.rows) as f32 * m.line_h,
                    );
                    let room = bounds.size.map(|v| f32::from(v) - 32.0);
                    let zoom = (room.width / natural.width)
                        .min(room.height / natural.height)
                        .clamp(0.2, 2.0);
                    let origin = bounds.origin
                        + point(
                            (bounds.size.width - px(natural.width * zoom)) / 2.,
                            // From the top, like the terminal it is.
                            px(16.),
                        );
                    let cursor = view.cursor.map(|at| (at, TermCursor::Block));
                    paint_screen(&view.screen, cursor, &theme, &m, origin, zoom, window, cx);
                },
            )
            .size_full()
        });
        let elapsed = self.view.as_ref().map_or(0.0, |v| v.elapsed);
        div()
            .track_focus(&self.focus)
            .size_full()
            .v_flex()
            .child(
                toolbar()
                    .child(
                        toolbar_left()
                            .child(
                                button("back", "Library")
                                    .ghost()
                                    .icon(gpui_kit::assets::IconName::ChevronLeft)
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(super::ShowLibrary), cx);
                                    }),
                            )
                            .child(dot(cx))
                            .child(
                                div()
                                    .font_semibold()
                                    .truncate()
                                    .child(format!("An AI assistant is recording {name}")),
                            )
                            .child(soft(clock(elapsed), cx)),
                    )
                    .child(
                        button(
                            "stop",
                            if self.stopping {
                                "Stopping…"
                            } else {
                                "Stop it"
                            },
                        )
                        .danger()
                        .disabled(self.stopping)
                        .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(288.))
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(p.line)
                            .bg(p.side)
                            .v_flex()
                            .child(
                                div()
                                    .p(px(14.))
                                    .border_b_1()
                                    .border_color(p.line)
                                    .child(div().font_family(MONO).truncate().child(running))
                                    .children(folder.map(|f| soft(f, cx).truncate())),
                            )
                            .child(
                                div().flex_1().min_h_0().child(
                                    div().id("steps").size_full().overflow_y_scrollbar().child(
                                        // Newest first, so it needs no scrolling.
                                        div().p(px(14.)).v_flex().gap(px(14.)).children(
                                            (0..self.steps.len())
                                                .rev()
                                                .take(200)
                                                .map(|i| self.step(i, cx)),
                                        ),
                                    ),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .id("screen")
                            .role(Role::Image)
                            .aria_label("What the assistant sees")
                            .flex_1()
                            .min_w_0()
                            .bg(color(self.theme.background))
                            .children(screen),
                    ),
            )
    }
}
