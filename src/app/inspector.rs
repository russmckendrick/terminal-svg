//! The panel beside the stage: Style, Motion and Clean up.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::editor::Editor;
use super::palette::{Palette, color};
use super::shell::{complain, confirm};
use super::widgets::*;
use crate::anim::DEFAULT_IDLE_LIMIT;
use crate::document::Document;
use crate::options::RenderOptions;
use crate::render::{ChromeStyle, CursorStyle as TermCursor};
use crate::theme::{Theme, builtin};

/// A number set by dragging.
#[derive(Clone, Copy, PartialEq)]
enum Dial {
    FontSize,
    LineHeight,
    Padding,
    Margin,
    Speed,
    LongestPause,
}

impl Dial {
    const ALL: [Dial; 6] = [
        Dial::FontSize,
        Dial::LineHeight,
        Dial::Padding,
        Dial::Margin,
        Dial::Speed,
        Dial::LongestPause,
    ];

    fn label(self) -> &'static str {
        match self {
            Dial::FontSize => "Text size",
            Dial::LineHeight => "Line height",
            Dial::Padding => "Padding",
            Dial::Margin => "Margin",
            Dial::Speed => "Speed",
            Dial::LongestPause => "Longest pause",
        }
    }

    /// Smallest, largest, step.
    fn range(self) -> (f32, f32, f32) {
        match self {
            Dial::FontSize => (8.0, 32.0, 1.0),
            Dial::LineHeight => (1.0, 2.0, 0.05),
            Dial::Padding => (0.0, 60.0, 1.0),
            Dial::Margin => (0.0, 120.0, 1.0),
            Dial::Speed => (0.25, 4.0, 0.25),
            Dial::LongestPause => (0.1, 5.0, 0.1),
        }
    }

    fn get(self, document: &Document) -> f32 {
        let o = document.options();
        match self {
            Dial::FontSize => o.font_size(),
            Dial::LineHeight => o.line_height(),
            Dial::Padding => o.padding(),
            Dial::Margin => o.margin(),
            Dial::Speed => o.speed() as f32,
            Dial::LongestPause => o
                .idle_time_limit
                .or(document.header().idle_time_limit)
                .unwrap_or(DEFAULT_IDLE_LIMIT) as f32,
        }
    }

    fn set(self, o: &mut RenderOptions, value: f32) {
        // Sliders land a hair off their steps.
        let precise = (value as f64 * 100.0).round() / 100.0;
        let value = precise as f32;
        match self {
            Dial::FontSize => o.font_size = Some(value),
            Dial::LineHeight => o.line_height = Some(value),
            Dial::Padding => o.padding = Some(value),
            Dial::Margin => o.margin = Some(value),
            Dial::Speed => o.speed = Some(precise),
            Dial::LongestPause => o.idle_time_limit = Some(precise),
        }
    }

    fn show(self, value: f32) -> String {
        match self {
            Dial::FontSize | Dial::Padding | Dial::Margin => format!("{value:.0} px"),
            Dial::LineHeight => format!("{value:.2}"),
            Dial::Speed => format!("{value:.2}×"),
            Dial::LongestPause => format!("{value:.1} s"),
        }
    }
}

/// Something typed. Empty means automatic.
#[derive(Clone, Copy, PartialEq)]
enum Entry {
    Title,
    Emoji,
    FontFamily,
    Cols,
    Rows,
    From,
    To,
}

impl Entry {
    const ALL: [Entry; 7] = [
        Entry::Title,
        Entry::Emoji,
        Entry::FontFamily,
        Entry::Cols,
        Entry::Rows,
        Entry::From,
        Entry::To,
    ];

    fn label(self) -> &'static str {
        match self {
            Entry::Title => "Title",
            Entry::Emoji => "Emoji",
            Entry::FontFamily => "Font",
            Entry::Cols => "Columns",
            Entry::Rows => "Rows",
            Entry::From => "Start at",
            Entry::To => "End at",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Entry::Title | Entry::Emoji | Entry::Cols | Entry::Rows => "Automatic",
            Entry::FontFamily => "Monospace",
            Entry::From => "Beginning",
            Entry::To => "End",
        }
    }

    fn get(self, o: &RenderOptions) -> String {
        fn show(value: Option<impl ToString>) -> String {
            value.map(|v| v.to_string()).unwrap_or_default()
        }
        match self {
            Entry::Title => o.title.clone().unwrap_or_default(),
            Entry::Emoji => o.title_emoji.clone().unwrap_or_default(),
            Entry::FontFamily => o.font_family.clone().unwrap_or_default(),
            Entry::Cols => show(o.cols),
            Entry::Rows => show(o.rows),
            Entry::From => show(o.from),
            Entry::To => show(o.to),
        }
    }

    /// None when the text can't be used (yet).
    fn set(self, o: &mut RenderOptions, text: &str) -> Option<()> {
        let text = text.trim();
        let words = || (!text.is_empty()).then(|| text.to_string());
        // Blank clears the number; anything unusable leaves it alone.
        fn number<T: std::str::FromStr>(text: &str, ok: impl Fn(&T) -> bool) -> Option<Option<T>> {
            match text {
                "" => Some(None),
                _ => text.parse().ok().filter(ok).map(Some),
            }
        }
        let time = |t: &f64| t.is_finite() && *t >= 0.0;
        match self {
            Entry::Title => o.title = words(),
            Entry::Emoji => o.title_emoji = words(),
            Entry::FontFamily => o.font_family = words(),
            Entry::Cols => o.cols = number(text, |n| (10..=500).contains(n))?,
            Entry::Rows => o.rows = number(text, |n| (2..=200).contains(n))?,
            Entry::From => {
                let from = number(text, time)?.filter(|t| *t > 0.0);
                if from.is_some_and(|f| o.to.is_some_and(|to| f >= to)) {
                    return None;
                }
                o.from = from;
            }
            Entry::To => {
                let to = number(text, |t| time(t) && *t > o.from.unwrap_or(0.0))?;
                o.to = to;
            }
        }
        Some(())
    }
}

pub struct Controls {
    dials: Vec<Entity<SliderState>>,
    entries: Vec<Entity<InputState>>,
    hide: Entity<InputState>,
    themes: Vec<(&'static str, Theme)>,
    _changes: Vec<Subscription>,
}

impl Controls {
    pub fn new(document: &Document, window: &mut Window, cx: &mut Context<Editor>) -> Self {
        let mut changes = Vec::new();
        let dials = Dial::ALL.map(|dial| {
            let (min, max, step) = dial.range();
            let state = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(dial.get(document).clamp(min, max))
            });
            changes.push(cx.subscribe(&state, move |this, _, event, cx| {
                let SliderEvent::Change(value) = event else {
                    return;
                };
                // Showing a value that was set elsewhere isn't a change.
                let shown = dial.get(&this.document).clamp(min, max);
                if (value.start() - shown).abs() > step / 4.0 {
                    this.change(dial.label(), cx, |s| {
                        dial.set(&mut s.options, value.start())
                    });
                }
            }));
            state
        });
        let entries = Entry::ALL.map(|entry| {
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(entry.placeholder())
                    .default_value(entry.get(document.options()))
            });
            changes.push(
                cx.subscribe_in(&state, window, move |this, input, event, window, cx| {
                    match event {
                        InputEvent::Change => {
                            let text = input.read(cx).value();
                            this.change(entry.label(), cx, |s| {
                                let _ = entry.set(&mut s.options, &text);
                            });
                        }
                        // Put back what is really in effect.
                        InputEvent::Blur => this.sync_controls(window, cx),
                        InputEvent::PressEnter { .. } => this.focus.focus(window, cx),
                        InputEvent::Focus => {}
                    }
                }),
            );
            state
        });
        let hide = cx.new(|cx| InputState::new(window, cx).placeholder("Text or pattern"));
        changes.push(
            cx.subscribe_in(&hide, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.hide_text(window, cx);
                }
            }),
        );
        let themes = builtin::names()
            .filter_map(|name| Some((name, builtin::load(name).ok()?)))
            .collect();
        Self {
            dials: dials.into(),
            entries: entries.into(),
            hide,
            themes,
            _changes: changes,
        }
    }
}

impl Editor {
    /// Show what the document says, after something other than the controls
    /// changed it.
    pub(super) fn sync_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (dial, state) in Dial::ALL.iter().zip(self.controls.dials.clone()) {
            let (min, max, _) = dial.range();
            let value = dial.get(&self.document).clamp(min, max);
            state.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        for (entry, state) in Entry::ALL.iter().zip(self.controls.entries.clone()) {
            let value = entry.get(self.document.options());
            state.update(cx, |state, cx| {
                if state.value() != value {
                    state.set_value(value, window, cx);
                }
            });
        }
    }

    fn hide_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.controls.hide.clone();
        let text = input.read(cx).value().to_string();
        if text.is_empty() {
            return;
        }
        match self.document.redact(vec![text]) {
            Ok(0) => complain("That text isn’t in the recording".into(), window, cx),
            Ok(found) => {
                self.after_edit(window, cx);
                input.update(cx, |input, cx| input.set_value("", window, cx));
                let times = if found == 1 { "place" } else { "places" };
                confirm(format!("Masked in {found} {times}"), window, cx);
            }
            Err(e) => complain(format!("{e:#}"), window, cx),
        }
    }

    fn choose_theme_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use Theme".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first().map(|p| p.to_string_lossy().into_owned()) else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| match builtin::load(&path) {
                Ok(_) => this.use_theme(path, cx),
                Err(e) => complain(format!("{e:#}"), window, cx),
            });
        })
        .detach();
    }

    // --- drawing ---------------------------------------------------------

    pub(super) fn inspector(
        &self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let tabs: &[&'static str] = match self.document.has_timeline() {
            true => &["Style", "Motion", "Clean up"],
            false => &["Style"],
        };
        let view = cx.weak_entity();
        let pick: Pick = Rc::new(move |i, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.tab = i;
                cx.notify();
            });
        });
        let content = match self.tab {
            1 => self.motion(cx).into_any_element(),
            2 => self.clean_up(cx).into_any_element(),
            _ => self.style(cx).into_any_element(),
        };
        div()
            .w(px(288.))
            .flex_shrink_0()
            .h_full()
            .border_l_1()
            .border_color(p.line)
            .bg(p.side)
            .v_flex()
            .child(
                div()
                    .p(px(14.))
                    .pb(px(6.))
                    .child(segmented("tabs", tabs, self.tab, pick)),
            )
            .child(
                div().flex_1().min_h_0().child(
                    div()
                        .id("controls")
                        .size_full()
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .p(px(14.))
                                .pt(px(10.))
                                .pb(px(28.))
                                .v_flex()
                                .gap(px(20.))
                                .child(content),
                        ),
                ),
            )
    }

    fn dial(&self, dial: Dial, cx: &mut Context<Self>) -> Div {
        let i = Dial::ALL.iter().position(|d| *d == dial).unwrap_or(0);
        field(
            dial.label(),
            div()
                .h_flex()
                .gap(px(10.))
                .child(
                    // The arrow keys are its own while it has the focus.
                    div().key_context("Slider").w(px(104.)).child(
                        Slider::new(&self.controls.dials[i]).accessibility_label(dial.label()),
                    ),
                )
                .child(
                    soft(dial.show(dial.get(&self.document)), cx)
                        .w(px(44.))
                        .text_right()
                        .whitespace_nowrap(),
                ),
        )
    }

    fn entry(&self, entry: Entry, width: f32) -> Div {
        let i = Entry::ALL.iter().position(|e| *e == entry).unwrap_or(0);
        let input = Input::new(&self.controls.entries[i])
            .small()
            .aria_label(entry.label())
            .w(px(width));
        field(entry.label(), input)
    }

    fn toggle(
        &self,
        label: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut RenderOptions, bool) + 'static,
    ) -> Div {
        let red = Palette::get(cx).red;
        let switch = Switch::new(label)
            .checked(on)
            .color(red)
            .accessibility_label(label)
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                this.change("", cx, |s| set(&mut s.options, *on));
            }));
        field(label, switch)
    }

    fn style(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let o = self.document.options();
        let title_bar = o.chrome() != ChromeStyle::None;
        div()
            .v_flex()
            .gap(px(20.))
            .child(self.themes(cx))
            .child(self.chromes(cx))
            .child(
                div()
                    .when(title_bar, |s| {
                        s.child(self.entry(Entry::Title, 164.))
                            .child(self.entry(Entry::Emoji, 164.))
                    })
                    .child(self.toggle("Shadow", !o.no_shadow, cx, |o, on| o.no_shadow = !on))
                    .child(
                        self.toggle("Transparent background", o.no_background, cx, |o, on| {
                            o.no_background = on
                        }),
                    ),
            )
            .child(
                div()
                    .child(self.dial(Dial::FontSize, cx))
                    .child(self.dial(Dial::LineHeight, cx))
                    .child(self.dial(Dial::Padding, cx))
                    .child(self.dial(Dial::Margin, cx)),
            )
            .child(
                div()
                    .child(
                        self.toggle("Include the font", !o.no_font_embed, cx, |o, on| {
                            o.no_font_embed = !on;
                        }),
                    )
                    .when(o.no_font_embed, |s| {
                        s.child(self.entry(Entry::FontFamily, 164.))
                    })
                    .child(self.cursors(cx)),
            )
            .child(
                div()
                    .child(self.entry(Entry::Cols, 100.))
                    .child(self.entry(Entry::Rows, 100.)),
            )
    }

    fn themes(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let current = self.document.options().theme().to_string();
        let own_file = builtin::names().all(|name| name != current) && current != "auto";
        let aside = match own_file {
            true => std::path::Path::new(&current)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            false => theme_name(&current),
        };
        let swatches = self.controls.themes.iter().map(|(name, theme)| {
            let name = *name;
            let bar = |c, width| div().h(px(4.)).w(px(width)).rounded(px(2.)).bg(color(c));
            let swatch = reachable(div().id(name), cx)
                .role(Role::RadioButton)
                .aria_label(theme_name(name))
                .aria_selected(name == current)
                .rounded(px(9.))
                .p(px(2.))
                .child(
                    div()
                        .h(px(42.))
                        .rounded(px(6.))
                        .bg(color(theme.background))
                        .border_1()
                        .border_color(p.soft.opacity(0.35))
                        .pl(px(9.))
                        .v_flex()
                        .justify_center()
                        .gap(px(4.))
                        .child(bar(theme.palette[2], 34.))
                        .child(bar(theme.foreground, 46.))
                        .child(bar(theme.palette[4], 24.)),
                )
                .tooltip(move |window, cx| {
                    component::tooltip::Tooltip::new(theme_name(name)).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.use_theme(name.into(), cx);
                }));
            ring(swatch, name == current, cx)
        });
        let has_own_theme = self.document.header().theme.is_some();
        div()
            .child(heading("Theme", aside, cx))
            .child(
                div()
                    .grid()
                    .grid_cols(3)
                    .gap(px(4.))
                    .mx(px(-4.))
                    .children(swatches),
            )
            .child(
                div()
                    .h_flex()
                    .gap(px(8.))
                    .mt(px(10.))
                    .child(button("theme-file", "Theme file…").on_click(
                        cx.listener(|this, _, window, cx| this.choose_theme_file(window, cx)),
                    ))
                    .when(has_own_theme, |s| {
                        s.child(
                            button("theme-auto", "As recorded")
                                .toggled(current == "auto")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.use_theme("auto".into(), cx);
                                })),
                        )
                    }),
            )
    }

    fn chromes(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let current = self.document.options().chrome();
        let choices = [
            (ChromeStyle::Macos, "macOS"),
            (ChromeStyle::Windows, "Windows"),
            (ChromeStyle::Ubuntu, "Ubuntu"),
            (ChromeStyle::None, "None"),
        ];
        let see_through = self.document.options().no_background;
        let options = choices.map(|(chrome, label)| {
            let on = chrome == current;
            let choice = reachable(div().id(label), cx)
                .role(Role::RadioButton)
                .aria_label(label)
                .aria_selected(on)
                .rounded(px(8.))
                .bg(p.field)
                .py(px(8.))
                .v_flex()
                .items_center()
                .gap(px(6.))
                .child(chrome_picture(chrome, p))
                .child(div().text_size(px(12.)).child(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change("", cx, |s| {
                        s.options.no_window = false;
                        s.options.chrome = Some(chrome);
                    });
                }));
            ring(choice, on, cx)
        });
        let aside = if see_through {
            "Off while transparent"
        } else {
            ""
        };
        div().child(heading("Window", aside, cx)).child(
            div()
                .grid()
                .grid_cols(4)
                .gap(px(6.))
                .when(see_through, |s| s.opacity(0.45))
                .children(options),
        )
    }

    fn cursors(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const CURSORS: [(TermCursor, &str); 4] = [
            (TermCursor::Block, "Block"),
            (TermCursor::Bar, "Bar"),
            (TermCursor::Underline, "Line"),
            (TermCursor::None, "Off"),
        ];
        let current = self.document.options().cursor();
        let current = CURSORS.iter().position(|c| c.0 == current).unwrap_or(0);
        let view = cx.weak_entity();
        let pick: Pick = Rc::new(move |i, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.change("", cx, |s| s.options.cursor = Some(CURSORS[i].0));
            });
        });
        div()
            .mt(px(10.))
            .child(heading("Cursor", "", cx))
            .child(segmented("cursor", &CURSORS.map(|c| c.1), current, pick))
    }

    fn motion(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let o = self.document.options();
        div()
            .v_flex()
            .gap(px(20.))
            .child(
                div()
                    .child(self.dial(Dial::Speed, cx))
                    .child(self.dial(Dial::LongestPause, cx))
                    .child(self.toggle("Repeat", !o.no_loop, cx, |o, on| o.no_loop = !on)),
            )
            .child(
                div()
                    .child(heading("Trim", "Seconds", cx))
                    .child(self.entry(Entry::From, 100.))
                    .child(self.entry(Entry::To, 100.)),
            )
            .child(soft(
                "None of this changes the recording. Drag the ends of the timeline to trim it \
                 by eye.",
                cx,
            ))
    }

    fn clean_up(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let found = self.secrets.iter().enumerate().map(|(i, finding)| {
            let time = finding.time;
            reachable(div().id(("secret", i)), cx)
                .role(Role::Button)
                .aria_label(format!("Go to the {}", finding.kind))
                .h_flex()
                .justify_between()
                .gap(px(8.))
                .py(px(3.))
                .child(
                    div()
                        .truncate()
                        .child(format!("{}: {}", finding.kind, finding.hint)),
                )
                .child(soft(clock(time), cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.go_to(this.play.to_play(time), cx);
                }))
        });
        let secrets = match self.secrets.is_empty() {
            true => div()
                .child(heading("Passwords and keys", "", cx))
                .child(soft(
                    "None found. Check for anything private yourself too.",
                    cx,
                )),
            false => div()
                .rounded(px(9.))
                .bg(p.wash)
                .p(px(12.))
                .child(heading("Passwords and keys", "", cx))
                .children(found)
                .child(
                    button("redact", "Mask them all")
                        .danger()
                        .mt(px(10.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.redact_secrets(window, cx);
                        })),
                ),
        };
        let longest = self
            .timeline
            .pauses
            .iter()
            .map(|(a, b)| b - a)
            .fold(0.0, f64::max);
        let keep = Dial::LongestPause.get(&self.document) as f64;
        let hidden: f64 = self
            .timeline
            .pauses
            .iter()
            .map(|(from, to)| (to - from - keep).max(0.0))
            .sum();
        let pauses = match longest > keep + 0.05 {
            true => format!(
                "The recording holds {} of waiting that playback skips. Take it out for good:",
                seconds(hidden)
            ),
            false => "No pauses are longer than playback allows.".to_string(),
        };
        div()
            .v_flex()
            .gap(px(22.))
            .child(secrets)
            .child(
                div()
                    .child(heading("Mask text", "", cx))
                    .child(
                        div()
                            .h_flex()
                            .gap(px(8.))
                            .child(
                                Input::new(&self.controls.hide)
                                    .small()
                                    .aria_label("Text or pattern to mask")
                                    .flex_1(),
                            )
                            .child(button("hide", "Mask").on_click(
                                cx.listener(|this, _, window, cx| this.hide_text(window, cx)),
                            )),
                    )
                    .child(
                        soft(
                            "Replaces it with asterisks everywhere. Regular expressions work.",
                            cx,
                        )
                        .mt(px(8.)),
                    ),
            )
            .child(
                div()
                    .child(heading("Pauses", "", cx))
                    .child(soft(pauses, cx))
                    .when(longest > keep + 0.05, |s| {
                        s.child(button("shorten", "Shorten pauses").mt(px(10.)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.edit(window, cx, |d| d.shorten_pauses(keep).map(drop));
                            }),
                        ))
                    }),
            )
            .child(soft(
                "To remove part of the recording, click a command on the timeline or drag along \
                 the top row, then choose Cut out.",
                cx,
            ))
    }

    /// A button that opens a menu of themes.
    pub(super) fn theme_menu(
        &self,
        id: &'static str,
        current: &str,
        light: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let current = current.to_string();
        Button::new(id)
            .h(px(30.))
            .label(theme_name(&current))
            .dropdown_caret(true)
            .on_click(cx.listener(move |_, event: &ClickEvent, window, cx| {
                let menu = builtin::names().fold(NativeMenu::new(), |menu, name| {
                    let action = PairTheme {
                        light,
                        theme: name.into(),
                    };
                    menu.menu_with_check(theme_name(name), name == current, Box::new(action))
                });
                menu.show(event.position(), window, cx);
            }))
    }
}

/// Choose one side of the light and dark pair.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = terminal_svg, no_json)]
pub struct PairTheme {
    pub light: bool,
    pub theme: String,
}

/// "tokyo-night" as "Tokyo Night".
pub fn theme_name(name: &str) -> String {
    match name {
        "auto" => return "As recorded".into(),
        "github-dark" => return "GitHub Dark".into(),
        "github-light" => return "GitHub Light".into(),
        "powershell" => return "PowerShell".into(),
        _ => {}
    }
    let stem = name.rsplit('/').next().unwrap_or(name);
    stem.trim_end_matches(".toml")
        .split('-')
        .map(|word| {
            let mut chars = word.chars();
            let first = chars.next().map(|c| c.to_uppercase().to_string());
            first.unwrap_or_default() + chars.as_str()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A tiny window in the style.
fn chrome_picture(chrome: ChromeStyle, p: Palette) -> Div {
    let light = |c: u32| div().size(px(4.)).rounded_full().bg(rgb(c));
    let window = div()
        .w(px(40.))
        .h(px(25.))
        .border_1()
        .border_color(p.soft)
        .overflow_hidden()
        .bg(p.paper);
    let bar = |bg: Hsla| {
        div()
            .h(px(7.))
            .px(px(3.))
            .flex()
            .items_center()
            .gap(px(2.))
            .bg(bg)
    };
    match chrome {
        ChromeStyle::Macos => window.rounded(px(4.)).child(
            bar(p.line)
                .child(light(0xff5f57))
                .child(light(0xfebc2e))
                .child(light(0x28c840)),
        ),
        ChromeStyle::Windows => window.child(
            bar(p.line)
                .justify_end()
                .children([0, 1, 2].map(|_| div().w(px(4.)).h(px(1.5)).bg(p.ink))),
        ),
        ChromeStyle::Ubuntu => window.rounded_t(px(4.)).child(
            bar(p.soft)
                .justify_end()
                .child(light(0xffffff))
                .child(light(0xffffff))
                .child(light(0xe95420)),
        ),
        ChromeStyle::None => window.rounded(px(4.)),
    }
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` of its own, which `super::*` brings along.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn typed_values_are_checked_before_use() {
        let mut o = RenderOptions::default();
        assert!(Entry::Cols.set(&mut o, "100").is_some());
        assert!(Entry::Cols.set(&mut o, "1").is_none());
        assert_eq!(o.cols, Some(100), "what was there stays");
        assert!(Entry::Cols.set(&mut o, " ").is_some());
        assert_eq!(o.cols, None);
        assert!(Entry::To.set(&mut o, "4").is_some());
        assert!(Entry::From.set(&mut o, "5").is_none());
        assert!(Entry::From.set(&mut o, "nan").is_none());
        assert!(Entry::From.set(&mut o, "1.5").is_some());
        assert_eq!((o.from, o.to), (Some(1.5), Some(4.0)));
        assert_eq!(Entry::From.get(&o), "1.5");
    }

    #[test]
    fn every_dial_keeps_what_it_is_given() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/assets/demo.cast");
        let mut d = Document::open(path.as_ref(), &RenderOptions::default()).unwrap();
        for dial in Dial::ALL {
            let (min, max, step) = dial.range();
            assert!((min..=max).contains(&dial.get(&d)), "{}", dial.label());
            d.change("", |s| dial.set(&mut s.options, min + step));
            assert!((dial.get(&d) - (min + step)).abs() < 1e-4);
        }
    }

    #[test]
    fn themes_are_named_for_people() {
        assert_eq!(theme_name("tokyo-night"), "Tokyo Night");
        assert_eq!(theme_name("/a/b/my-theme.toml"), "My Theme");
    }
}
