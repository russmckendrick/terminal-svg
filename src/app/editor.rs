//! The editor: a recording on its stage, the inspector that styles it, and
//! the timeline under it. The document does the work; this keeps the view
//! of it current.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::events::EventTable;
use super::export::ExportSheet;
use super::inspector::Controls;
use super::palette::Palette;
use super::player::{Drag, Lanes};
use super::settings::Services;
use super::shell::{complain, confirm};
use super::stage::Scene;
use super::widgets::*;
use super::*;
use crate::anim;
use crate::document::{Document, State};
use crate::pipeline::anim_options;
use crate::secrets::{self, Finding};
use crate::timeline::{Retime, Timeline, analyse};

/// The preview never grows past this, so small recordings stay crisp.
const MAX_ZOOM: f32 = 2.0;

pub struct Editor {
    pub(super) document: Document,
    pub(super) focus: FocusHandle,
    scene: Option<Rc<Scene>>,
    problem: Option<String>,
    /// How recorded time plays, trim and speed included.
    pub(super) play: Retime,
    /// How recorded time is laid out on the timeline: everything, pauses
    /// capped, at normal speed.
    pub(super) axis: Retime,
    pub(super) timeline: Rc<Timeline>,
    pub(super) secrets: Vec<Finding>,
    /// Seconds into playback.
    pub(super) at: f64,
    playing: Option<(Instant, f64)>,
    /// Recorded time picked out on the timeline.
    pub(super) selection: Option<(f64, f64)>,
    pub(super) drag: Option<Drag>,
    pub(super) lanes: Lanes,
    pub(super) controls: Controls,
    pub(super) tab: usize,
    actual_size: bool,
    events: Option<Entity<EventTable>>,
    export: Option<Entity<ExportSheet>>,
    drawing: Option<Task<()>>,
    /// Changed again while a preview was being drawn.
    outdated: bool,
}

impl Editor {
    pub fn new(document: Document, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let controls = Controls::new(&document, window, cx);
        let (play, axis) = retimes(&document);
        let mut this = Self {
            focus,
            scene: None,
            problem: None,
            play,
            axis,
            timeline: Rc::default(),
            secrets: Vec::new(),
            at: 0.0,
            playing: None,
            selection: None,
            drag: None,
            lanes: Lanes::default(),
            controls,
            tab: 0,
            actual_size: false,
            events: None,
            export: None,
            drawing: None,
            outdated: false,
            document,
        };
        this.recording_changed();
        this.redraw(cx);
        if this.document.has_timeline() && !cx.reduce_motion() {
            this.playing = Some((Instant::now(), 0.0));
        }
        this
    }

    pub fn name(&self) -> &str {
        &self.document.name
    }

    /// Whether leaving would lose something. The look of a `.cast` is kept
    /// without asking; an SVG carries its look, so there it counts.
    pub fn has_unsaved_edits(&self) -> bool {
        match &self.document.path {
            Some(path) if crate::document::is_svg(path) => self.document.is_edited(),
            _ => self.document.recording_is_edited(),
        }
    }

    /// Tidy up before this screen goes.
    pub fn leaving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.playing = None;
        // Edits that weren't saved take their look, trim included, with them.
        if self.document.is_edited() && !self.document.recording_is_edited() {
            Services::keep_look(&self.document, cx);
        }
        if let Some(scene) = self.scene.take() {
            scene.release(window, cx);
        }
    }

    // --- changing the document -------------------------------------------

    /// Change the look or the recording, and show the result.
    pub(super) fn change(
        &mut self,
        key: &'static str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut State),
    ) {
        self.document.change(key, change);
        self.changed(cx);
    }

    pub(super) fn use_theme(&mut self, theme: String, cx: &mut Context<Self>) {
        self.document.set_theme(theme);
        self.changed(cx);
    }

    /// Run an edit that can be refused.
    pub(super) fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Document) -> anyhow::Result<()>,
    ) {
        if let Err(e) = edit(&mut self.document) {
            return complain(format!("{e:#}"), window, cx);
        }
        self.after_edit(window, cx);
    }

    /// Bring everything in line after the recording itself changed.
    pub(super) fn after_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = None;
        self.recording_changed();
        self.changed(cx);
        self.sync_controls(window, cx);
        if let Some(events) = &self.events {
            let rows = self.document.state().events.clone();
            events.update(cx, |table, cx| table.set_events(rows, window, cx));
        }
        window.set_window_edited(self.has_unsaved_edits());
    }

    /// The same, for a caller the editor is about to call back.
    pub(super) fn after_edit_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, window, cx| this.after_edit(window, cx));
    }

    fn recording_changed(&mut self) {
        let (header, events) = (self.document.header(), self.document.events());
        if self.document.has_timeline() {
            self.timeline = Rc::new(analyse(header, events));
        }
        self.secrets = secrets::scan(header, events);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        // Stay at the same moment of the recording, however it now plays.
        let moment = self.play.to_recorded(self.at);
        (self.play, self.axis) = retimes(&self.document);
        self.at = self.play.to_play(moment);
        if self.playing.is_some() {
            self.playing = Some((Instant::now(), self.at));
        }
        self.redraw(cx);
        cx.notify();
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        if self.drawing.is_some() {
            self.outdated = true;
            return;
        }
        let draw = self.document.preview();
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let scene = cx
                .background_spawn(async move { Scene::new(draw()?) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.drawing = None;
                match scene {
                    Ok(scene) => {
                        this.problem = None;
                        if let Some(old) = this.scene.replace(Rc::new(scene)) {
                            old.release_later(cx);
                        }
                    }
                    Err(e) => this.problem = Some(format!("{e:#}")),
                }
                if std::mem::take(&mut this.outdated) {
                    this.redraw(cx);
                }
                cx.notify();
            });
        }));
    }

    fn undo_or_redo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let done = match redo {
            true => self.document.redo(),
            false => self.document.undo(),
        };
        if done {
            self.after_edit(window, cx);
        }
    }

    // --- playback --------------------------------------------------------

    pub(super) fn duration(&self) -> f64 {
        self.play.duration()
    }

    pub(super) fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    pub(super) fn play_or_pause(&mut self, cx: &mut Context<Self>) {
        if self.playing.take().is_none() && self.document.has_timeline() {
            // From the top again once it has reached the end.
            if self.at >= self.play.end() {
                self.at = 0.0;
            }
            self.playing = Some((Instant::now(), self.at));
        }
        cx.notify();
    }

    pub(super) fn go_to(&mut self, at: f64, cx: &mut Context<Self>) {
        self.playing = None;
        self.at = at.clamp(0.0, self.duration());
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(scene) = &self.scene else { return };
        let mut times = scene.preview.animation.frames.iter().map(|f| f.time);
        let to = match forward {
            true => times.find(|t| *t > self.at + 1e-6),
            false => times.rfind(|t| *t < self.at - 1e-6),
        };
        self.go_to(to.unwrap_or(self.at), cx);
    }

    /// Move the playhead along if it's playing.
    fn advance(&mut self, window: &mut Window) {
        let Some((since, from)) = self.playing else {
            return;
        };
        let (at, duration) = (from + since.elapsed().as_secs_f64(), self.duration());
        if at < duration {
            self.at = at;
        } else if self.document.options().no_loop {
            self.at = self.play.end();
            self.playing = None;
            return;
        } else {
            self.at = at % duration;
        }
        window.request_animation_frame();
    }

    // --- saving and exporting --------------------------------------------

    /// Save to where it came from. False if that failed.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_unsaved_edits() {
            return true;
        }
        if let Err(e) = self.document.save() {
            complain(format!("{e:#}"), window, cx);
            return false;
        }
        Services::keep_look(&self.document, cx);
        window.set_window_edited(false);
        confirm("Saved", window, cx);
        cx.notify();
        true
    }

    pub(super) fn show_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.playing = None;
        let editor = cx.weak_entity();
        let still = self
            .document
            .has_timeline()
            .then(|| self.play.to_recorded(self.at));
        let sheet = cx.new(|cx| ExportSheet::new(editor, still, window, cx));
        self.export = Some(sheet);
        cx.notify();
    }

    pub(super) fn close_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.export = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn redact_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut found = 0;
        self.edit(window, cx, |d| {
            found = d.redact(secrets::patterns().collect())?;
            Ok(())
        });
        let done = match found {
            1 => "Masked it in one place".to_string(),
            n => format!("Masked them in {n} places"),
        };
        confirm(done, window, cx);
    }

    fn copy_markdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = &self.document.name;
        let markdown = format!("![{name}]({})", markdown_path(&format!("{name}.svg")));
        cx.write_to_clipboard(ClipboardItem::new_string(markdown));
        confirm("Markdown copied", window, cx);
    }

    pub(super) fn toggle_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.events = match self.events {
            Some(_) => None,
            None => {
                let editor = cx.weak_entity();
                let events = self.document.state().events.clone();
                Some(cx.new(|cx| EventTable::new(editor, events, window, cx)))
            }
        };
        cx.notify();
    }

    pub(super) fn events_shown(&self) -> bool {
        self.events.is_some()
    }

    // --- drawing ---------------------------------------------------------

    fn stage(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let actual = self.actual_size;
        let content = match (&self.scene, &self.problem) {
            (_, Some(problem)) => soft(problem.clone(), cx).p(px(40.)).into_any_element(),
            (None, None) => soft("Drawing…", cx).into_any_element(),
            (Some(scene), None) => {
                let (scene, at, natural) = (Rc::clone(scene), self.at, scene.size());
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let room = bounds.size.map(|v| v - px(48.));
                        let fit = (room.width / natural.width).min(room.height / natural.height);
                        let zoom = if actual {
                            1.0
                        } else {
                            fit.clamp(0.05, MAX_ZOOM)
                        };
                        let taken = natural.map(|v| v * zoom);
                        let origin = bounds.origin
                            + point(
                                ((bounds.size.width - taken.width) / 2.).max(px(0.)),
                                ((bounds.size.height - taken.height) / 2.).max(px(0.)),
                            );
                        scene.paint(at, origin, zoom, window, cx);
                    },
                )
                .map(|c| match actual {
                    // The scroll area needs the size it scrolls over.
                    true => c
                        .min_w(natural.width)
                        .min_h(natural.height)
                        .size_full()
                        .flex_shrink_0(),
                    false => c.size_full(),
                })
                .into_any_element()
            }
        };
        div()
            .id("stage")
            .role(Role::Image)
            .aria_label(format!("Preview of {}", self.document.name))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .bg(p.stage)
            .flex()
            .items_center()
            .justify_center()
            .map(|s| match actual {
                true => s.overflow_scroll().items_start().justify_start(),
                false => s.overflow_hidden(),
            })
            .child(content)
    }

    fn top(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let header = self.document.header();
        let mut detail = format!("{} × {}", header.width, header.height);
        if self.document.has_timeline() {
            detail = format!("{}, {detail}", seconds(self.play.end()));
        }
        let unsaved = self.has_unsaved_edits();
        toolbar()
            .child(
                toolbar_left()
                    .child(
                        button("back", "Library")
                            .ghost()
                            .icon(gpui_kit::assets::IconName::ChevronLeft)
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(ShowLibrary), cx);
                            }),
                    )
                    .child(
                        div()
                            .font_semibold()
                            .truncate()
                            .child(self.document.name.clone()),
                    )
                    .child(soft(detail, cx).whitespace_nowrap())
                    .when(unsaved, |s| s.child(soft("Edited", cx))),
            )
            .child(
                div()
                    .h_flex()
                    .gap(px(8.))
                    .when(unsaved, |s| {
                        s.child(button("save", "Save").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.save(window, cx);
                            },
                        )))
                    })
                    .child(
                        button("export", "Export…").primary().on_click(
                            cx.listener(|this, _, window, cx| this.show_export(window, cx)),
                        ),
                    ),
            )
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance(window);
        let p = Palette::get(cx);
        let timeline = self.document.has_timeline();
        div()
            .key_context("Editor")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .v_flex()
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| this.play_or_pause(cx)))
            .on_action(cx.listener(|this, _: &PreviousFrame, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &NextFrame, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &ToStart, _, cx| this.go_to(0.0, cx)))
            .on_action(cx.listener(|this, _: &ToEnd, _, cx| this.go_to(this.play.end(), cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                this.undo_or_redo(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Redo, window, cx| {
                this.undo_or_redo(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.save(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Export, window, cx| this.show_export(window, cx)))
            .on_action(cx.listener(|this, _: &CopyMarkdown, window, cx| {
                this.copy_markdown(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CutOut, window, cx| {
                this.remove_selection(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SkipAhead, window, cx| {
                this.remove_selection(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &AddMark, window, cx| this.add_mark(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomActual, _, cx| {
                this.actual_size = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ZoomFit, _, cx| {
                this.actual_size = false;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                match this.export.is_some() {
                    true => this.close_export(window, cx),
                    false => this.selection = None,
                }
                cx.notify();
            }))
            .child(self.top(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .v_flex()
                            .child(self.stage(cx))
                            .children(self.events.clone().map(|table| {
                                div()
                                    .h(px(230.))
                                    .flex_shrink_0()
                                    .border_t_1()
                                    .border_color(p.line)
                                    .child(table)
                            }))
                            .when(timeline, |s| s.child(self.player(cx))),
                    )
                    .child(self.inspector(window, cx)),
            )
            .children(self.export.clone())
    }
}

fn retimes(document: &Document) -> (Retime, Retime) {
    let options = anim_options(document.options());
    let axis = anim::AnimOptions {
        speed: 1.0,
        from: None,
        to: None,
        ..options
    };
    let (header, events) = (document.header(), document.events());
    (
        Retime::new(header, events, &options),
        Retime::new(header, events, &axis),
    )
}

/// A file name as it goes in a Markdown link.
pub(super) fn markdown_path(name: &str) -> String {
    match name.contains([' ', '(', ')']) {
        true => format!("<{name}>"),
        false => name.to_string(),
    }
}

/// Where to suggest exporting: beside the recording.
pub(super) fn folder_of(document: &Document, cx: &App) -> PathBuf {
    match document.path.as_deref().and_then(|p| p.parent()) {
        Some(folder) => folder.to_path_buf(),
        None => Services::library(cx).dir().to_path_buf(),
    }
}
