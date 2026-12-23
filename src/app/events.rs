//! Every event in the recording, for the edits the timeline is too coarse
//! for: fix a typo, nudge a time, drop a line.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::editor::Editor;
use super::palette::{MONO, Palette};
use super::shell::complain;
use super::widgets::*;
use crate::cast::{Event, EventData};
use crate::document::Document;

pub struct EventTable {
    editor: WeakEntity<Editor>,
    events: Arc<Vec<Event>>,
    chosen: Option<usize>,
    scroll: UniformListScrollHandle,
    time: Entity<InputState>,
    data: Entity<InputState>,
    title: Entity<InputState>,
    cols: Entity<InputState>,
    rows: Entity<InputState>,
    _changes: Vec<Subscription>,
}

impl EventTable {
    pub fn new(
        editor: WeakEntity<Editor>,
        events: Arc<Vec<Event>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut input = |placeholder: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let (time, data) = (input("Seconds"), input("Pick an event to edit it"));
        let (title, cols, rows) = (input("Untitled"), input("Columns"), input("Rows"));
        let mut changes = Vec::new();
        for field in [&time, &data] {
            changes.push(
                cx.subscribe_in(field, window, |this, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.apply(window, cx);
                    }
                }),
            );
        }
        for field in [&title, &cols, &rows] {
            changes.push(
                cx.subscribe_in(field, window, |this, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.apply_header(window, cx);
                    }
                }),
            );
        }
        // The editor is busy opening this, and holds the header.
        cx.defer_in(window, |this, window, cx| this.show_header(window, cx));
        Self {
            editor,
            events,
            chosen: None,
            scroll: UniformListScrollHandle::new(),
            time,
            data,
            title,
            cols,
            rows,
            _changes: changes,
        }
    }

    pub fn set_events(
        &mut self,
        events: Arc<Vec<Event>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.events = events;
        let chosen = self.chosen.filter(|i| *i < self.events.len());
        self.choose(chosen, window, cx);
        cx.defer_in(window, |this, window, cx| this.show_header(window, cx));
    }

    fn choose(&mut self, chosen: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = chosen;
        let event = chosen.map(|i| self.events[i].clone());
        let (time, data) = match event {
            Some(e) => (format!("{:.3}", e.time), show(&e.data.to_wire().1)),
            None => Default::default(),
        };
        self.time.update(cx, |i, cx| i.set_value(time, window, cx));
        self.data.update(cx, |i, cx| i.set_value(data, window, cx));
        cx.notify();
    }

    fn show_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok((title, cols, rows)) = self.editor.read_with(cx, |editor, _| {
            let h = editor.document.header();
            (h.title.clone().unwrap_or_default(), h.width, h.height)
        }) else {
            return;
        };
        let values = [title, cols.to_string(), rows.to_string()];
        let fields = [&self.title, &self.cols, &self.rows].map(Entity::clone);
        for (field, value) in fields.into_iter().zip(values) {
            field.update(cx, |field, cx| {
                if field.value() != value {
                    field.set_value(value, window, cx);
                }
            });
        }
    }

    fn apply_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().trim().to_string();
        let number = |field: &Entity<InputState>| field.read(cx).value().trim().parse::<usize>();
        let (cols, rows) = (number(&self.cols), number(&self.rows));
        let usable = matches!((&cols, &rows), (Ok(c), Ok(r))
            if (10..=500).contains(c) && (2..=200).contains(r));
        if !usable {
            return self.show_header(window, cx);
        }
        let (Ok(cols), Ok(rows)) = (cols, rows) else {
            return;
        };
        let _ = self.editor.update(cx, |editor, cx| {
            let h = editor.document.header();
            let now = (h.title.clone().unwrap_or_default(), h.width, h.height);
            if now == (title.clone(), cols, rows) {
                return;
            }
            editor.document.set_header("", |h| {
                h.title = (!title.is_empty()).then_some(title);
                (h.width, h.height) = (cols, rows);
            });
            editor.after_edit_soon(window, cx);
        });
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.chosen else { return };
        let time = self.time.read(cx).value().trim().parse::<f64>().ok();
        let Some(time) = time.filter(|t| t.is_finite() && *t >= 0.0) else {
            return complain("The time has to be a number of seconds".into(), window, cx);
        };
        let code = self.events[i].data.to_wire().0.to_string();
        let data = match read(&self.data.read(cx).value()) {
            Ok(text) => EventData::from_wire(code, text),
            Err(e) => Err(e),
        };
        match data {
            Ok(data) => self.edit(window, cx, |d| d.set_event(i, Event { time, data })),
            Err(e) => complain(format!("{e:#}"), window, cx),
        }
    }

    fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Document),
    ) {
        let _ = self.editor.update(cx, |editor, cx| {
            edit(&mut editor.document);
            // This table is in use, and the editor updates it too.
            editor.after_edit_soon(window, cx);
        });
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (at, time) = match self.chosen {
            Some(i) => (i + 1, self.events[i].time),
            None => (0, 0.0),
        };
        let event = match self.chosen {
            // A copy is easier to adapt than something empty.
            Some(i) => self.events[i].clone(),
            None => Event {
                time,
                data: EventData::Output("\r\n".into()),
            },
        };
        self.chosen = Some(at);
        self.edit(window, cx, |d| d.insert_event(at, event));
    }

    fn shift(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.chosen else { return };
        let mut to = i;
        self.edit(window, cx, |d| to = d.move_event(i, down));
        self.chosen = Some(to);
    }

    fn row(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let event = &self.events[i];
        let (code, data) = event.data.to_wire();
        let kind = match code {
            "o" => "Output",
            "i" => "Input",
            "r" => "Resize",
            "m" => "Mark",
            _ => "Other",
        };
        let time = event.time;
        // Only the start of a long one can be seen anyway.
        let start: String = data.chars().take(240).collect();
        div()
            .id(i)
            .role(Role::Row)
            .aria_selected(self.chosen == Some(i))
            .h(px(24.))
            .w_full()
            .px(px(14.))
            .h_flex()
            .gap(px(14.))
            .cursor_pointer()
            .when(self.chosen == Some(i), |s| s.bg(p.field))
            .hover(|s| s.bg(p.side))
            .child(
                soft(format!("{time:.3}"), cx)
                    .w(px(64.))
                    .text_right()
                    .flex_shrink_0(),
            )
            .child(soft(kind, cx).w(px(52.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .child(show(&start)),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose(Some(i), window, cx);
                let _ = this.editor.update(cx, |editor, cx| {
                    editor.go_to(editor.play.to_play(time), cx);
                });
            }))
    }
}

impl Render for EventTable {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let none = self.chosen.is_none();
        let narrow = |state: &Entity<InputState>, label: &'static str, width: f32| {
            Input::new(state).small().aria_label(label).w(px(width))
        };
        let small =
            |id: &'static str, label: &'static str| Button::new(id).small().ghost().label(label);
        div()
            .size_full()
            .v_flex()
            .child(
                div()
                    .h_flex()
                    .gap(px(6.))
                    .px(px(14.))
                    .py(px(8.))
                    .child(narrow(&self.time, "Time in seconds", 84.))
                    .child(
                        Input::new(&self.data)
                            .small()
                            .aria_label("What it prints")
                            .font_family(MONO)
                            .flex_1(),
                    )
                    .child(
                        small("apply", "Apply")
                            .disabled(none)
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    )
                    .child(
                        small("add", if none { "Add" } else { "Duplicate" })
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    )
                    .child(
                        small("up", "Up").disabled(none).on_click(
                            cx.listener(|this, _, window, cx| this.shift(false, window, cx)),
                        ),
                    )
                    .child(
                        small("down", "Down").disabled(none).on_click(
                            cx.listener(|this, _, window, cx| this.shift(true, window, cx)),
                        ),
                    )
                    .child(
                        small("delete", "Delete")
                            .disabled(none)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(i) = this.chosen {
                                    this.edit(window, cx, |d| d.remove_event(i));
                                }
                            })),
                    ),
            )
            .child(
                uniform_list(
                    "events",
                    self.events.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| this.row(i, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0(),
            )
            .child(
                div()
                    .h_flex()
                    .gap(px(8.))
                    .px(px(14.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(soft("Recorded as", cx))
                    .child(narrow(&self.title, "Title in the recording", 200.))
                    .child(narrow(&self.cols, "Columns", 60.))
                    .child(soft("×", cx))
                    .child(narrow(&self.rows, "Rows", 60.))
                    .child(div().flex_1())
                    .child(soft(format!("{} events", self.events.len()), cx)),
            )
    }
}

/// Control characters as something readable and typeable.
fn show(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x1b' => out.push_str("\\e"),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The other way round.
fn read(text: &str) -> anyhow::Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('\\') => '\\',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('e') => '\x1b',
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(byte) if hex.len() == 2 => byte as char,
                    _ => anyhow::bail!("\\x needs two digits after it, such as \\x07"),
                }
            }
            _ => anyhow::bail!("use \\\\ for a backslash; \\n, \\r, \\t, \\e and \\x07 also work"),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` of its own, which `super::*` brings along.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn control_characters_survive_editing() {
        let text = "a\\b\x1b[31mé\r\n\t\x07\u{9b}🦀";
        assert_eq!(read(&show(text)).unwrap(), text);
        assert_eq!(show("\x1b[0m"), "\\e[0m");
        assert!(read("\\q").is_err() && read("\\x1").is_err() && read("end\\").is_err());
    }
}
