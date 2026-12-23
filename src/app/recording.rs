//! A terminal that records. The size is fixed and the picture scales, so a
//! recording comes out the shape that was asked for whatever the window is.

use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::AddMark;
use super::palette::{Palette, color};
use super::settings::Services;
use super::shell::{Shell, complain};
use super::stage::paint_screen;
use super::widgets::*;
use crate::capture::session::{Session, SessionOptions, new_header};
use crate::capture::{keys, shell_command};
use crate::render::CursorStyle as TermCursor;
use crate::render::metrics::{self, Metrics};
use crate::theme::{Theme, builtin};

/// The top left of the first cell and the size of one, once painted.
type Grid = Option<(Point<Pixels>, Size<Pixels>)>;

pub struct Recording {
    session: Rc<Session>,
    path: PathBuf,
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    theme: Rc<Theme>,
    metrics: Rc<Metrics>,
    size: (u16, u16),
    marks: usize,
    /// Text an input method is still composing.
    composing: String,
    /// Where the grid was last painted, and the size of a cell.
    grid: Rc<Cell<Grid>>,
    /// Button held, and the cell the program last heard about.
    pressed: Option<(u8, (usize, usize))>,
    /// Wheel movement too small to have been sent yet.
    scrolled: f32,
    over: bool,
    _watch: Task<()>,
}

impl Recording {
    /// Start a command, or a shell when it's blank, in the user's home.
    pub fn start(
        command: &str,
        shell: WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let command = command.trim();
        let (cols, rows) = Services::recording_size(cx);
        let options = &Services::get(cx).defaults;
        // "auto" means the recording's own colours, and this one has none.
        let theme = match options.theme() {
            "auto" => builtin::load("dracula")?,
            name => builtin::load(name)?,
        };
        let metrics = metrics::from_font(
            crate::font::assets::regular(),
            options.font_size(),
            options.line_height(),
        )?;
        let (_, path) = Services::library(cx).claim(&name_for(command))?;
        let title = (!command.is_empty()).then(|| command.to_string());
        let started = Session::start(
            &path,
            SessionOptions {
                command: shell_command((!command.is_empty()).then_some(command)),
                cwd: std::env::home_dir(),
                header: new_header(cols, rows, title),
                answer_queries: Some((theme.foreground, theme.background)),
                time_limit: None,
            },
            None,
        );
        let session = match started {
            Ok(session) => Rc::new(session),
            Err(e) => {
                // The name was claimed with an empty file.
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        };
        Ok(cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            let watch = cx.spawn_in(window, async move |this, cx| {
                let mut seen = (0, 0);
                loop {
                    let Ok(ended) = this.update(cx, |this, cx| {
                        // The clock moves even when the screen doesn't.
                        let now = (
                            this.session.revision(),
                            this.session.elapsed().as_millis() / 200,
                        );
                        if now != seen {
                            seen = now;
                            cx.notify();
                        }
                        this.session.has_ended()
                    }) else {
                        return;
                    };
                    if ended {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                }
                let _ = this.update_in(cx, |this, window, cx| this.finish(window, cx));
            });
            Self {
                session,
                path,
                shell,
                focus,
                theme: Rc::new(theme),
                metrics: Rc::new(metrics),
                size: (cols, rows),
                marks: 0,
                composing: String::new(),
                grid: Rc::default(),
                pressed: None,
                scrolled: 0.0,
                over: false,
                _watch: watch,
            }
        }))
    }

    /// Stop, and keep the recording or not.
    pub fn end(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.over, true) {
            return;
        }
        if let Err(e) = self.session.finish() {
            complain(format!("{e:#}"), window, cx);
        }
        if !keep && let Err(e) = std::fs::remove_file(&self.path) {
            complain(format!("Couldn’t discard it: {e}"), window, cx);
        }
    }

    /// Stop, keep it, and open it for editing.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.over {
            return;
        }
        self.end(true, window, cx);
        let path = self.path.clone();
        let shell = self.shell.clone();
        window.defer(cx, move |window, cx| {
            let _ = shell.update(cx, |shell, cx| shell.recorded(&path, window, cx));
        });
    }

    fn pause(&mut self, cx: &mut Context<Self>) {
        self.session.set_paused(!self.session.is_paused());
        cx.notify();
    }

    fn mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marks += 1;
        if let Err(e) = self.session.mark(&format!("Mark {}", self.marks)) {
            complain(format!("{e:#}"), window, cx);
        }
        cx.notify();
    }

    // --- input -----------------------------------------------------------

    fn send(&self, bytes: &[u8]) {
        // It can end between the key and here; the watch notices.
        let _ = self.session.send(bytes);
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.platform {
            if key.key == "v"
                && let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
            {
                self.send(&self.session.modes().paste(&text));
                cx.stop_propagation();
            }
            return;
        }
        if let Some(bytes) = key_bytes(key, self.session.application_cursor_keys()) {
            self.send(&bytes);
            cx.stop_propagation();
        }
        // Anything else is text, and arrives through the input handler.
    }

    fn cell_at(&self, position: Point<Pixels>) -> Option<(usize, usize)> {
        let (origin, cell) = self.grid.get()?;
        let at = position - origin;
        let (col, row) = (at.x / cell.width, at.y / cell.height);
        let inside =
            col >= 0.0 && row >= 0.0 && col < self.size.0 as f32 && row < self.size.1 as f32;
        inside.then_some((col as usize, row as usize))
    }

    fn mouse(&mut self, button: MouseButton, position: Point<Pixels>, down: bool) {
        let button = match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return,
        };
        let last = self.pressed.take();
        // A release outside still has to arrive, where it was last seen.
        let Some(cell) = self
            .cell_at(position)
            .or(last.filter(|_| !down).map(|(_, cell)| cell))
        else {
            return;
        };
        if down {
            self.pressed = Some((button, cell));
        }
        if let Some(bytes) = self.session.modes().mouse(button, cell, down) {
            self.send(&bytes);
        }
    }

    fn mouse_moved(&mut self, position: Point<Pixels>) {
        let (Some((button, last)), Some(cell)) = (self.pressed, self.cell_at(position)) else {
            return;
        };
        if cell != last {
            self.pressed = Some((button, cell));
            if let Some(bytes) = self.session.modes().mouse(32 + button, cell, true) {
                self.send(&bytes);
            }
        }
    }

    fn wheel(&mut self, event: &ScrollEvent) {
        let (Some(cell), Some((_, size))) = (self.cell_at(event.position), self.grid.get()) else {
            return;
        };
        self.scrolled += f32::from(event.delta.pixel_delta(size.height).y) / f32::from(size.height);
        let lines = self.scrolled.trunc();
        self.scrolled -= lines;
        let button = if lines > 0.0 { 64 } else { 65 };
        for _ in 0..lines.abs() as usize {
            if let Some(bytes) = self.session.modes().mouse(button, cell, true) {
                self.send(&bytes);
            }
        }
    }

    // --- drawing ---------------------------------------------------------

    fn terminal(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (session, theme, metrics) = (
            Rc::clone(&self.session),
            Rc::clone(&self.theme),
            Rc::clone(&self.metrics),
        );
        let ((cols, rows), grid) = (self.size, Rc::clone(&self.grid));
        let (view, focus) = (cx.entity(), self.focus.clone());
        let composing = self.composing.clone();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let natural = size(cols as f32 * metrics.cell_w, rows as f32 * metrics.line_h);
                let room = bounds.size.map(|v| f32::from(v) - 32.0);
                let zoom = (room.width / natural.width)
                    .min(room.height / natural.height)
                    .clamp(0.2, 2.0);
                let origin = bounds.origin
                    + point(
                        (bounds.size.width - px(natural.width * zoom)) / 2.,
                        (bounds.size.height - px(natural.height * zoom)) / 2.,
                    );
                let cell = size(px(metrics.cell_w * zoom), px(metrics.line_h * zoom));
                grid.set(Some((origin, cell)));
                window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                let (screen, cursor) = session.with_terminal(|t| (t.snapshot(), t.cursor()));
                let cursor_at = cursor.map(|at| (at, TermCursor::Block));
                paint_screen(
                    &screen, cursor_at, &theme, &metrics, origin, zoom, window, cx,
                );
                if let Some((col, row)) = cursor.filter(|_| !composing.is_empty()) {
                    let at = origin + point(cell.width * col as f32, cell.height * row as f32);
                    paint_composing(&composing, at, cell, &theme, &metrics, zoom, window, cx);
                }
            },
        )
        .size_full()
    }
}

/// A short name for a recording of this command: the program and what it was
/// told to do, without flags, folders or anything after a pipe.
fn name_for(command: &str) -> String {
    let words: Vec<&str> = command
        .split_whitespace()
        .take_while(|w| !w.starts_with(['-', '|', '>', '<', '&', ';', '"', '\'', '$', '(']))
        .take(3)
        .filter_map(|w| w.trim_end_matches([';', '/']).rsplit('/').next())
        .filter(|w| !w.is_empty())
        .collect();
    match words.is_empty() {
        true => "recording".into(),
        false => words.join(" "),
    }
}

/// Text still being composed, over the cursor.
#[allow(clippy::too_many_arguments)]
fn paint_composing(
    text: &str,
    at: Point<Pixels>,
    cell: Size<Pixels>,
    theme: &Theme,
    metrics: &Metrics,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let ink = color(theme.foreground);
    let run = TextRun {
        len: text.len(),
        font: font(super::palette::MONO),
        color: ink,
        background_color: None,
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(ink),
            wavy: false,
        }),
        strikethrough: None,
    };
    let line = window.text_system().shape_line(
        text.to_string().into(),
        px(metrics.font_size * zoom),
        &[run],
        None,
    );
    let area = Bounds::new(at, size(line.width.max(cell.width), cell.height));
    window.paint_quad(fill(area, color(theme.background)));
    let _ = line.paint(at, cell.height, TextAlign::Left, None, window, cx);
}

/// The bytes for a key that isn't plain text. None leaves it to the input
/// handler, which deals with dead keys and input methods.
fn key_bytes(key: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let m = &key.modifiers;
    let modifier = keys::modifier(m.shift, m.alt, m.control);
    match key.key.as_str() {
        "tab" if m.shift => return Some(b"\x1b[Z".to_vec()),
        // Option with these moves or deletes by word in every shell.
        "backspace" if m.alt => return Some(b"\x1b\x7f".to_vec()),
        "left" if m.alt && !m.shift && !m.control => return Some(b"\x1bb".to_vec()),
        "right" if m.alt && !m.shift && !m.control => return Some(b"\x1bf".to_vec()),
        "space" if !m.control => return None,
        _ => {}
    }
    if m.control
        && let Some(bytes) = keys::control(&key.key)
    {
        return Some(match m.alt {
            true => [b"\x1b", &bytes[..]].concat(),
            false => bytes,
        });
    }
    keys::special(&key.key, modifier, app_cursor)
}

impl EntityInputHandler for Recording {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        // An empty selection tells the system that text can go here.
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let length = self.composing.encode_utf16().count();
        (length > 0).then_some(0..length)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing.clear();
        self.send(text.as_bytes());
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing = text.to_string();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (origin, cell) = self.grid.get()?;
        let (col, row) = self.session.with_terminal(|t| t.cursor_position());
        let at = origin + point(cell.width * col as f32, cell.height * row as f32);
        Some(Bounds::new(at, cell))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Focusable for Recording {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Recording {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let paused = self.session.is_paused();
        let elapsed = clock(self.session.elapsed().as_secs_f64());
        let name = self
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (cols, rows) = self.size;
        div()
            .size_full()
            .v_flex()
            .on_action(cx.listener(|this, _: &AddMark, window, cx| this.mark(window, cx)))
            .child(
                toolbar()
                    .child(
                        toolbar_left()
                            .ml(px(10.))
                            .when(!paused, |s| s.child(dot(cx)))
                            .child(div().font_semibold().child(match paused {
                                true => "Paused",
                                false => "Recording",
                            }))
                            .child(div().w(px(52.)).child(elapsed))
                            .child(soft(format!("{name}, {cols} × {rows}"), cx).truncate()),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap(px(8.))
                            .when(self.marks > 0, |s| {
                                let marks = if self.marks == 1 { "mark" } else { "marks" };
                                s.child(soft(format!("{} {marks}", self.marks), cx))
                            })
                            .child(
                                button("mark", "Add mark")
                                    .tooltip("⌘M")
                                    .tab_stop(false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.mark(window, cx);
                                        this.focus.focus(window, cx);
                                    })),
                            )
                            .child(
                                button("pause", if paused { "Resume" } else { "Pause" })
                                    .tab_stop(false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pause(cx);
                                        this.focus.focus(window, cx);
                                    })),
                            )
                            .child(button("stop", "Stop").danger().tab_stop(false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.finish(window, cx);
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .id("terminal")
                    .role(Role::Terminal)
                    .aria_label("Terminal being recorded")
                    .key_context("Terminal")
                    .track_focus(&self.focus)
                    .flex_1()
                    .min_h_0()
                    .bg(color(self.theme.background))
                    .border_t_2()
                    .border_color(if paused { p.line } else { p.red })
                    .cursor(CursorStyle::IBeam)
                    .on_key_down(cx.listener(Self::key))
                    .on_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, window, cx| {
                        this.focus.focus(window, cx);
                        this.mouse(e.button, e.position, true);
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseUpEvent, _, _| {
                            this.mouse(e.button, e.position, false);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, e: &MouseUpEvent, _, _| {
                            this.mouse(e.button, e.position, false);
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                        this.mouse_moved(e.position);
                    }))
                    .on_scroll(cx.listener(|this, e: &ScrollEvent, _, _| this.wheel(e)))
                    .child(self.terminal(cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` of its own, which `super::*` brings along.
    use core::prelude::v1::test;

    use super::*;

    fn bytes(key: &'static str) -> Option<Vec<u8>> {
        key_bytes(&Keystroke::parse(key).unwrap(), false)
    }

    #[test]
    fn recordings_get_short_names() {
        assert_eq!(
            name_for("npm create vite@latest my-app -- x"),
            "npm create vite@latest"
        );
        assert_eq!(name_for("/usr/bin/vim -u NONE /tmp/a.txt"), "vim");
        assert_eq!(name_for("echo hello; sleep 1"), "echo hello sleep");
        for blank in ["", "$EDITOR x", "-x"] {
            assert_eq!(name_for(blank), "recording");
        }
    }

    #[test]
    fn only_keys_that_are_not_text_are_encoded_here() {
        for text in ["a", "shift-a", "space", "alt-s", "/"] {
            assert_eq!(bytes(text), None, "{text}");
        }
        assert_eq!(bytes("ctrl-c").unwrap(), b"\x03");
        assert_eq!(bytes("ctrl-space").unwrap(), b"\0");
        assert_eq!(bytes("enter").unwrap(), b"\r");
        assert_eq!(bytes("shift-tab").unwrap(), b"\x1b[Z");
        assert_eq!(bytes("alt-left").unwrap(), b"\x1bb");
        assert_eq!(bytes("ctrl-right").unwrap(), b"\x1b[1;5C");
        assert_eq!(bytes("pageup").unwrap(), b"\x1b[5~");
    }
}
