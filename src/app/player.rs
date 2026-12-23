//! The timeline under the stage: play, scrub, trim, and pick out stretches
//! to cut. Its axis is the whole recording with long pauses squeezed, so
//! what has been trimmed off stays visible and can be brought back.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::editor::Editor;
use super::palette::{MONO, Palette};
use super::widgets::*;

const COMMANDS: Pixels = px(30.);
const ACTIVITY: Pixels = px(40.);
/// How close to a trim handle still grabs it.
const GRAB: f32 = 7.0;
const BARS: usize = 220;

/// Where the lanes were last drawn, for turning a pointer into a time.
pub type Lanes = Rc<Cell<Bounds<Pixels>>>;

/// What the pointer is doing. Times are recorded time.
#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    Playhead,
    From(f64),
    To(f64),
    /// Selecting, from where the press was. `click` until it moves.
    Select {
        anchor: f64,
        click: bool,
    },
}

impl Editor {
    /// 0 to 1 along the lanes, for a recorded time.
    fn along(&self, recorded: f64) -> f32 {
        (self.axis.to_play(recorded) / self.axis.end().max(0.001)).clamp(0.0, 1.0) as f32
    }

    fn time_under(&self, x: Pixels) -> f64 {
        let lanes = self.lanes.get();
        let along = ((x - lanes.left()) / lanes.size.width.max(px(1.))).clamp(0.0, 1.0);
        self.axis.to_recorded(along as f64 * self.axis.end())
    }

    /// The trim window, following a handle being dragged.
    fn trim(&self) -> (f64, f64) {
        let options = self.document.options();
        let (from, to) = (options.from.unwrap_or(0.0), options.to);
        let to = to.unwrap_or(self.timeline.end).min(self.timeline.end);
        match self.drag {
            Some(Drag::From(t)) => (t.min(to), to),
            Some(Drag::To(t)) => (from, t.max(from)),
            _ => (from, to),
        }
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let lanes = self.lanes.get();
        let time = self.time_under(event.position.x);
        let near = |t: f64| {
            let handle = lanes.left() + lanes.size.width * self.along(t);
            f32::from(event.position.x - handle).abs() <= GRAB
        };
        let (from, to) = self.trim();
        let on_commands = event.position.y < lanes.top() + COMMANDS;
        // The two can meet at one end; take the one that can still move.
        let drag = if near(to) && !(near(from) && from > 0.0) {
            Drag::To(to)
        } else if near(from) {
            Drag::From(from)
        } else if on_commands || event.modifiers.shift {
            Drag::Select {
                anchor: time,
                click: true,
            }
        } else {
            Drag::Playhead
        };
        self.drag = Some(drag);
        if drag == Drag::Playhead {
            self.go_to(self.play.to_play(time), cx);
        }
        cx.notify();
    }

    fn drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let time = self.time_under(x);
        match &mut self.drag {
            Some(Drag::Playhead) => {
                let at = self.play.to_play(time);
                self.go_to(at, cx);
            }
            Some(Drag::From(t) | Drag::To(t)) => *t = time,
            Some(Drag::Select { anchor, click }) => {
                let anchor = *anchor;
                *click &= (time - anchor).abs() < 1e-6;
                if !*click {
                    self.selection = Some((anchor.min(time), anchor.max(time)));
                }
            }
            None => return,
        }
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        let (from, to) = self.trim();
        match self.drag.take() {
            Some(Drag::From(_) | Drag::To(_)) => self.set_trim(from, to, cx),
            // A click picks the command under it with its output.
            Some(Drag::Select {
                anchor,
                click: true,
            }) => {
                self.selection = self.timeline.stretch_at(anchor);
                self.go_to(self.play.to_play(anchor), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Keep only this stretch when playing and exporting.
    pub(super) fn set_trim(&mut self, from: f64, to: f64, cx: &mut Context<Self>) {
        let end = self.timeline.end;
        // An empty window would leave nothing to show.
        if to - from < 0.05 {
            return cx.notify();
        }
        self.change("trim", cx, |state| {
            state.options.from = (from > 0.001).then_some(round(from));
            state.options.to = (to < end - 0.001).then_some(round(to));
        });
    }

    pub(super) fn remove_selection(
        &mut self,
        keep_output: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((from, to)) = self.selection else {
            return;
        };
        self.edit(window, cx, |document| match keep_output {
            true => document.skip(from, to),
            false => document.cut(from, to),
        });
    }

    pub(super) fn add_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document.has_timeline() {
            return;
        }
        let time = self.play.to_recorded(self.at);
        let label = format!("Mark {}", self.timeline.marks.len() + 1);
        self.edit(window, cx, |document| {
            document.add_mark(time, label);
            Ok(())
        });
    }

    pub(super) fn player(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        div()
            .flex_shrink_0()
            .border_t_1()
            .border_color(p.line)
            .px(px(16.))
            .pt(px(10.))
            .pb(px(14.))
            .v_flex()
            .gap(px(10.))
            .child(self.transport(cx))
            .child(self.lanes(cx))
    }

    fn transport(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let playing = self.is_playing();
        let (icon, label) = match playing {
            true => (IconName::Pause, "Pause"),
            false => (IconName::Play, "Play"),
        };
        // Not counting the still moment before it plays again.
        let end = self.play.end();
        let time = format!("{} / {}", fine_clock(self.at.min(end)), fine_clock(end));
        let trimmed =
            self.document.options().from.is_some() || self.document.options().to.is_some();
        div()
            .h_flex()
            .gap(px(10.))
            .h(px(34.))
            .child(
                Button::new("play")
                    .primary()
                    .size(px(34.))
                    .rounded(px(17.))
                    .icon(icon)
                    .accessibility_label(label)
                    .tooltip(format!("{label} (Space)"))
                    .on_click(cx.listener(|this, _, _, cx| this.play_or_pause(cx))),
            )
            .child(
                div()
                    .font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
                    .child(time),
            )
            .child(div().flex_1())
            .map(|row| match self.selection {
                Some((from, to)) => row
                    .child(soft(format!("{} selected", seconds(to - from)), cx))
                    .child(
                        button("cut", "Cut out")
                            .tooltip("Remove it (Delete)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.remove_selection(false, window, cx);
                            })),
                    )
                    .child(
                        button("skip", "Skip ahead")
                            .tooltip("Remove the wait but keep what it printed")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.remove_selection(true, window, cx);
                            })),
                    )
                    .child(button("trim", "Keep only this").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.selection = None;
                            this.set_trim(from, to, cx);
                        },
                    ))),
                None => row
                    .when(trimmed, |row| {
                        row.child(button("untrim", "Undo trim").ghost().on_click(cx.listener(
                            |this, _, _, cx| {
                                let end = this.timeline.end;
                                this.set_trim(0.0, end, cx);
                            },
                        )))
                    })
                    .child(
                        button("mark", "Add mark")
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| this.add_mark(window, cx))),
                    ),
            })
            .child(
                Button::new("events")
                    .ghost()
                    .small()
                    .h(px(30.))
                    .label("Events")
                    .toggled(self.events_shown())
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_events(window, cx))),
            )
    }

    fn lanes(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let timeline = Rc::clone(&self.timeline);
        let (from, to) = self.trim();
        let (from_x, to_x) = (self.along(from), self.along(to));
        let head = self.along(self.play.to_recorded(self.at));

        // How busy each sliver of the lane is; a log keeps typing visible
        // next to a wall of build output.
        let mut bars = vec![0usize; BARS];
        for &(time, printed) in &timeline.activity {
            let i = (self.along(time) * BARS as f32) as usize;
            bars[i.min(BARS - 1)] += printed;
        }
        let most = (bars.iter().copied().max().unwrap_or(0) as f32 + 1.0)
            .ln()
            .max(1.0);
        let bars: Vec<f32> = bars.iter().map(|n| (*n as f32 + 1.0).ln() / most).collect();

        let lanes = Rc::clone(&self.lanes);
        let editor = cx.entity();
        let activity = canvas(
            move |bounds, _, _| lanes.set(bounds),
            move |bounds, (), window, _| {
                let step = bounds.size.width / BARS as f32;
                for (i, height) in bars.iter().enumerate().filter(|(_, h)| **h > 0.0) {
                    let height = (ACTIVITY * *height).max(px(1.));
                    let corner = point(bounds.left() + step * i as f32, bounds.bottom() - height);
                    let bar = Bounds::new(corner, size((step - px(1.)).max(px(1.)), height));
                    window.paint_quad(fill(bar, p.soft.opacity(0.55)));
                }
                // Followed across the whole window, so a drag can stray, and
                // always, as a tap can be over before the next repaint.
                let view = editor.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && view.read(cx).drag.is_some() {
                        view.update(cx, |this, cx| match e.dragging() {
                            true => this.drag_to(e.position.x, cx),
                            false => this.release(cx),
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && editor.read(cx).drag.is_some() {
                        editor.update(cx, |this, cx| this.release(cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();

        let at = |x: f32| relative(x.clamp(0.0, 1.0));
        let covered = |from: f32, to: f32| {
            div()
                .absolute()
                .left(at(from))
                .w(relative((to - from).clamp(0.0, 1.0)))
        };
        let spans = timeline.spans.iter().enumerate().map(|(i, span)| {
            let typed = span.command.is_some();
            covered(self.along(span.from), self.along(span.to))
                .id(("span", i))
                .top_0()
                .h(COMMANDS)
                .pr(px(1.))
                .child(
                    div()
                        .size_full()
                        .rounded(px(5.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .font_family(MONO)
                        .text_size(px(12.))
                        .bg(if typed { p.amber } else { p.field })
                        .text_color(if typed { p.on_amber } else { p.soft })
                        .children(span.command.clone()),
                )
        });
        let pauses = timeline.pauses.iter().map(|&(from, to)| {
            covered(self.along(from), self.along(to))
                .top(COMMANDS + px(6.))
                .h(ACTIVITY)
                .bg(pattern_slash(p.line, 3., 6.))
        });
        let marks = timeline.marks.iter().enumerate().map(|(i, (time, label))| {
            let (time, label) = (*time, label.clone());
            div()
                .absolute()
                .left(at(self.along(time)))
                .top(px(-3.))
                .bottom_0()
                .w(px(2.))
                .bg(p.ink)
                .child(
                    div()
                        .id(("mark", i))
                        .role(Role::Button)
                        .aria_label(format!("Go to {label}"))
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(px(9.))
                        .bg(p.ink)
                        .cursor_pointer()
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label.clone())
                                .build(window, cx)
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.go_to(this.play.to_play(time), cx);
                        })),
                )
        });
        // Listens for itself, as half of it is outside the lanes at either end.
        let press = cx.listener(Self::press);
        let press = Rc::new(press);
        let handle = |x: f32| {
            let press = Rc::clone(&press);
            div()
                .absolute()
                .left(at(x))
                .ml(px(-GRAB))
                .top_0()
                .bottom_0()
                .w(px(GRAB * 2.))
                .flex()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    press(event, window, cx);
                })
                .child(div().w(px(7.)).h_full().rounded(px(3.)).bg(p.ink))
        };
        let faded = |from: f32, to: f32| {
            covered(from, to)
                .top_0()
                .bottom_0()
                .bg(p.paper.opacity(0.72))
        };
        div()
            .id("timeline")
            .role(Role::Slider)
            .aria_label("Timeline")
            .relative()
            .mx(px(9.))
            .h(COMMANDS + px(6.) + ACTIVITY)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .children(pauses)
            .child(activity)
            .children(spans)
            .children(self.selection.map(|(from, to)| {
                covered(self.along(from), self.along(to))
                    .top(px(-3.))
                    .bottom(px(-3.))
                    .rounded(px(5.))
                    .border_2()
                    .border_color(p.ink)
                    .bg(p.ink.opacity(0.08))
            }))
            .child(faded(0.0, from_x))
            .child(faded(to_x, 1.0))
            .children(marks)
            .child(handle(from_x))
            .child(handle(to_x))
            .child(
                div()
                    .absolute()
                    .left(at(head))
                    .ml(px(-1.))
                    .top(px(-4.))
                    .bottom(px(-4.))
                    .w(px(2.))
                    .bg(p.red)
                    .child(
                        div()
                            .absolute()
                            .left(px(-5.))
                            .top(px(-3.))
                            .w(px(12.))
                            .h(px(9.))
                            .rounded(px(3.))
                            .bg(p.red),
                    ),
            )
    }
}

/// Handles land on hundredths, which read better in the Motion tab.
fn round(time: f64) -> f64 {
    (time * 100.0).round() / 100.0
}

fn fine_clock(time: f64) -> String {
    let tenths = (time.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}
