//! Home: a field to start recording from, and everything recorded so far.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::palette::{MONO, Palette};
use super::settings::Services;
use super::shell::{Shell, complain};
use super::updates::Updates;
use super::widgets::*;
use super::{About, Preferences, stage};
use crate::library::Recording;
use crate::options::RenderOptions;
use crate::{live, png};

const SIZES: [(u16, u16); 5] = [(60, 16), (80, 24), (100, 30), (120, 36), (140, 40)];

/// Something chosen from a recording's menu.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = terminal_svg, no_json)]
struct CardAction {
    path: PathBuf,
    what: What,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Rename,
    Reveal,
    Trash,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = terminal_svg, no_json)]
struct SetSize(u16, u16);

/// What a thumbnail was made from.
type Stamp = (std::time::SystemTime, u64);

pub struct LibraryView {
    shell: WeakEntity<Shell>,
    command: Entity<InputState>,
    focus: FocusHandle,
    recordings: Vec<Recording>,
    /// Being recorded right now by an assistant.
    live: Vec<PathBuf>,
    loaded: bool,
    filter: usize,
    thumbs: HashMap<PathBuf, (Stamp, Option<Arc<RenderImage>>)>,
    drawing: Option<Task<()>>,
    problem: Option<String>,
    _poll: Task<()>,
    _enter: Subscription,
}

impl LibraryView {
    pub fn new(shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let command = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Command to record, or blank for a shell")
        });
        let enter = cx.subscribe_in(&command, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.record(window, cx);
            }
        });
        cx.observe(&Updates::shared(cx), |_, _, cx| cx.notify())
            .detach();
        // The command line and assistants add recordings too, so keep looking.
        let poll = cx.spawn(async move |this, cx| {
            loop {
                let Ok((library, known)) = this.read_with(cx, |this, cx| {
                    (Services::library(cx), this.recordings.clone())
                }) else {
                    return;
                };
                let found = cx
                    .background_spawn(async move {
                        let found = library.relist(&known)?;
                        let live = found
                            .iter()
                            .filter(|r| r.from_ai && live::watch(&r.path).is_some())
                            .map(|r| r.path.clone())
                            .collect();
                        anyhow::Ok((found, live))
                    })
                    .await;
                if this.update(cx, |this, cx| this.found(found, cx)).is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(700))
                    .await;
            }
        });
        Self {
            shell,
            command,
            focus: cx.focus_handle(),
            recordings: Vec::new(),
            live: Vec::new(),
            loaded: false,
            filter: 0,
            thumbs: HashMap::new(),
            drawing: None,
            problem: None,
            _poll: poll,
            _enter: enter,
        }
    }

    fn found(
        &mut self,
        found: anyhow::Result<(Vec<Recording>, Vec<PathBuf>)>,
        cx: &mut Context<Self>,
    ) {
        let (recordings, live) = match found {
            Ok(found) => {
                self.problem = None;
                found
            }
            Err(e) => {
                self.problem = Some(format!("{e:#}"));
                Default::default()
            }
        };
        if !self.loaded || self.recordings != recordings || self.live != live {
            self.recordings = recordings;
            self.live = live;
            self.loaded = true;
            cx.notify();
        }
        self.draw_next(cx);
    }

    /// Looks may have changed while another screen was up: draw afresh.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        for (stamp, _) in self.thumbs.values_mut() {
            stamp.1 = u64::MAX;
        }
        self.draw_next(cx);
    }

    /// Draw one missing or outdated thumbnail at a time, out of the way.
    fn draw_next(&mut self, cx: &mut Context<Self>) {
        if self.drawing.is_some() {
            return;
        }
        let stale = self.recordings.iter().find(|r| {
            !self.live.contains(&r.path)
                && self
                    .thumbs
                    .get(&r.path)
                    .is_none_or(|(stamp, _)| *stamp != (r.modified, r.bytes))
        });
        let Some(recording) = stale else { return };
        let (path, stamp) = (
            recording.path.clone(),
            (recording.modified, recording.bytes),
        );
        let options = Services::open(&path, cx).map(|d| d.options().clone());
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let from = path.clone();
            let image = cx
                .background_spawn(async move { options.and_then(|o| thumbnail(&from, &o)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let image = image.ok().and_then(stage::render_image);
                if let Some((_, Some(old))) = this.thumbs.insert(path, (stamp, image)) {
                    cx.drop_image(old, None);
                }
                this.drawing = None;
                cx.notify();
                this.draw_next(cx);
            });
        }));
    }

    fn record(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.command.read(cx).value().to_string();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.record(command, window, cx));
    }

    fn open(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open(path, window, cx));
    }

    fn act(&mut self, action: &CardAction, window: &mut Window, cx: &mut Context<Self>) {
        let path = action.path.clone();
        match action.what {
            What::Reveal => cx.reveal_path(&path),
            What::Rename => self.ask_for_name(path, window, cx),
            What::Trash => {
                if let Err(e) = move_to_trash(&path) {
                    complain(format!("{e:#}"), window, cx);
                }
                self.recordings.retain(|r| r.path != path);
                cx.notify();
            }
        }
    }

    fn ask_for_name(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let old = path.file_stem().unwrap_or_default().to_string_lossy();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(old.to_string()));
        let view = cx.weak_entity();
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            }
            let (view, path, name) = (view.clone(), path.clone(), input.clone());
            dialog
                .title("Rename recording")
                .w(px(380.))
                .child(Input::new(&input).aria_label("New name"))
                .button_props(
                    component::dialog::DialogButtonProps::default()
                        .ok_text("Rename")
                        .show_cancel(true),
                )
                .on_ok(move |_, window, cx| {
                    let name = name.read(cx).value();
                    match Services::library(cx).rename(&path, &name) {
                        Ok(to) => {
                            Services::look_moved(&path, &to, cx);
                            let _ = view.update(cx, |view, cx| {
                                view.recordings.retain(|r| r.path != path);
                                cx.notify();
                            });
                            true
                        }
                        Err(e) => {
                            complain(format!("{e:#}"), window, cx);
                            false
                        }
                    }
                })
        });
    }

    fn card(&self, recording: &Recording, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let live = self.live.contains(&recording.path);
        let thumb = self.thumbs.get(&recording.path).and_then(|t| t.1.clone());
        let path = recording.path.clone();
        let (open, menu) = (path.clone(), path.clone());
        let who = if recording.from_ai { "AI" } else { "You" };
        let detail = if live {
            "Recording now".to_string()
        } else {
            format!("{who}, {}", seconds(recording.duration))
        };
        reachable(div().id(ElementId::Name(recording.name.clone().into())), cx)
            .rounded(px(13.))
            // Room for the focus outline without moving the picture.
            .m(px(-6.))
            .p(px(4.))
            .border_2()
            .border_color(p.ink.opacity(0.))
            .role(Role::Button)
            .aria_label(recording.name.clone())
            .v_flex()
            .gap(px(8.))
            .on_click(cx.listener(move |this, _, window, cx| this.open(&open, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    card_menu(&menu).show(event.position, window, cx);
                }),
            )
            .child(
                div()
                    .h(px(158.))
                    .rounded(px(9.))
                    .bg(p.stage)
                    .p(px(12.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(p.line))
                    .when_some(thumb, |s, image| {
                        s.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    })
                    .when(live, |s| {
                        s.child(
                            div()
                                .h_flex()
                                .gap(px(8.))
                                .font_medium()
                                .child(dot(cx))
                                .child("Watch live"),
                        )
                    }),
            )
            .child(
                div()
                    .child(
                        div()
                            .font_semibold()
                            .truncate()
                            .child(recording.name.clone()),
                    )
                    .child(soft(detail, cx).truncate()),
            )
    }

    fn record_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let (cols, rows) = Services::recording_size(cx);
        div()
            .h_flex()
            .gap(px(10.))
            .p(px(8.))
            .rounded(px(10.))
            .bg(p.field)
            .child(
                Input::new(&self.command)
                    .appearance(false)
                    .aria_label("Command to record")
                    .font_family(MONO)
                    .flex_1(),
            )
            .child(
                Button::new("size")
                    .ghost()
                    .h(px(30.))
                    .label(format!("{cols} × {rows}"))
                    .tooltip("Terminal size for new recordings")
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.focus.focus(window, cx);
                        let menu = SIZES.iter().fold(NativeMenu::new(), |menu, &(c, r)| {
                            let action = Box::new(SetSize(c, r));
                            menu.menu_with_check(
                                format!("{c} × {r}"),
                                (c, r) == (cols, rows),
                                action,
                            )
                        });
                        menu.show(event.position(), window, cx);
                    })),
            )
            .child(
                Button::new("record")
                    .danger()
                    .h(px(30.))
                    .label("Record")
                    .on_click(cx.listener(|this, _, window, cx| this.record(window, cx))),
            )
    }

    fn banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = Palette::get(cx);
        let path = self.live.first()?.clone();
        let name = path.file_stem()?.to_string_lossy().into_owned();
        Some(
            div()
                .h_flex()
                .gap(px(10.))
                .px(px(14.))
                .py(px(9.))
                .rounded(px(10.))
                .bg(p.wash)
                .child(dot(cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(format!("An AI assistant is recording {name}")),
                )
                .child(button("watch", "Watch").primary().on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.open(&path, window, cx);
                    },
                ))),
        )
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let update = Updates::shared(cx).read(cx).phase.waiting();
        let settings = match update {
            true => "About, with an update waiting",
            false => "Settings",
        };
        let p = Palette::get(cx);
        let shown: Vec<_> = self
            .recordings
            .iter()
            .filter(|r| match self.filter {
                1 => !r.from_ai,
                2 => r.from_ai,
                _ => true,
            })
            .cloned()
            .collect();
        let columns = ((window.viewport_size().width - px(36.)) / px(250.)).floor() as u16;
        let view = cx.weak_entity();
        let pick: Pick = Rc::new(move |i, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.filter = i;
                cx.notify();
            });
        });
        let empty = match (&self.problem, self.recordings.is_empty()) {
            (Some(problem), _) => Some(problem.clone()),
            (None, true) if self.loaded => Some(
                "Nothing recorded yet. Type a command above, or press Record for a shell.".into(),
            ),
            (None, false) if shown.is_empty() => Some("None of these yet.".into()),
            _ => None,
        };

        div()
            .track_focus(&self.focus)
            .size_full()
            .v_flex()
            .on_action(cx.listener(|this, action: &CardAction, window, cx| {
                this.act(action, window, cx);
            }))
            .on_action(cx.listener(|_, size: &SetSize, _, cx| {
                Services::update(cx, |s| s.size = Some((size.0, size.1)));
                cx.notify();
            }))
            .child(
                toolbar()
                    .child(
                        toolbar_left()
                            // Clear of the window buttons, as a back button's padding is.
                            .ml(px(10.))
                            .child(div().font_semibold().child("Terminal SVG")),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap(px(10.))
                            .child(segmented(
                                "filter",
                                &["All", "Mine", "From AI"],
                                self.filter,
                                pick,
                            ))
                            .child(button("open", "Open…").on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(super::Open), cx);
                            }))
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        Button::new("settings")
                                            .ghost()
                                            .small()
                                            .icon(IconName::Settings)
                                            .accessibility_label(settings)
                                            .tooltip(settings)
                                            .on_click(move |_, window, cx| match update {
                                                true => cx.dispatch_action(&About),
                                                false => {
                                                    window
                                                        .dispatch_action(Box::new(Preferences), cx);
                                                }
                                            }),
                                    )
                                    .when(update, |s| {
                                        s.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .right_0()
                                                .size(px(8.))
                                                .rounded_full()
                                                .bg(p.amber),
                                        )
                                    }),
                            ),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    div().size_full().overflow_y_scrollbar().child(
                        div()
                            .p(px(18.))
                            .v_flex()
                            .gap(px(18.))
                            .child(self.record_bar(cx))
                            .children(self.banner(cx))
                            .children(
                                empty
                                    .map(|text| soft(text, cx).py(px(60.)).flex().justify_center()),
                            )
                            .child(
                                div()
                                    .grid()
                                    .grid_cols(columns.max(1))
                                    .gap(px(18.))
                                    .children(shown.iter().map(|r| self.card(r, cx))),
                            ),
                    ),
                ),
            )
    }
}

fn card_menu(path: &Path) -> NativeMenu {
    let action = |what| {
        Box::new(CardAction {
            path: path.to_path_buf(),
            what,
        })
    };
    NativeMenu::new()
        .menu("Rename…", action(What::Rename))
        .menu("Show in Finder", action(What::Reveal))
        .separator()
        .menu("Move to Trash", action(What::Trash))
}

/// The end of a recording, small.
fn thumbnail(path: &Path, options: &RenderOptions) -> anyhow::Result<resvg::tiny_skia::Pixmap> {
    let (header, events) = crate::cast::read(path)?;
    let options = RenderOptions {
        margin: Some(18.0),
        ..options.clone()
    };
    let svg = crate::pipeline::render_frame(&header, &events, &options, options.to)?;
    let size = png::Size::Within {
        scale: 2.0,
        longest: 560.0,
    };
    png::pixels(&svg, size)
}

fn move_to_trash(path: &Path) -> anyhow::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))
}
