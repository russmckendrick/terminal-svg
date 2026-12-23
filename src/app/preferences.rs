//! Settings: where recordings go, how the app looks, and connecting an AI
//! assistant. And About: the version, and updates to it.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::link::Link;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::palette::{self, Appearance, MONO, Palette};
use super::settings::Services;
use super::shell::{complain, confirm};
use super::stage;
use super::update::{Install, UPGRADE};
use super::updates::{Phase, Updates};
use super::widgets::*;
use crate::png;

const SITE: &str = "https://terminal-svg.dev";
const SOURCE: &str = "https://github.com/russmckendrick/terminal-svg";

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Settings,
    About,
}

pub struct PreferencesView {
    focus: FocusHandle,
    page: Page,
}

impl PreferencesView {
    pub fn new(page: Page, cx: &mut Context<Self>) -> Self {
        cx.observe(&Updates::shared(cx), |_, _, cx| cx.notify())
            .detach();
        Self {
            focus: cx.focus_handle(),
            page,
        }
    }

    pub fn turn_to(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    fn choose_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use Folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut folders))) = chosen.await else {
                return;
            };
            let Some(folder) = folders.pop() else { return };
            let _ = this.update_in(cx, |_, window, cx| {
                if let Err(e) = Services::use_library(cx, folder) {
                    complain(format!("{e:#}"), window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// How an assistant should start the server: by name when the command is
/// installed, else by where this app is.
fn server_command() -> String {
    let installed = ["/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .any(|dir| std::path::Path::new(dir).join("terminal-svg").exists());
    let program = match std::env::current_exe() {
        Ok(path) if !installed => path.to_string_lossy().into_owned(),
        _ => "terminal-svg".into(),
    };
    match program.contains(' ') {
        true => format!("\"{program}\" mcp"),
        false => format!("{program} mcp"),
    }
}

/// The logo, drawn once.
fn logo() -> Option<Arc<RenderImage>> {
    static LOGO: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    LOGO.get_or_init(|| {
        let mark = include_str!("../../docs/assets/logo-mark.svg");
        let size = png::Size::Within {
            scale: 4.0,
            longest: 256.0,
        };
        stage::render_image(png::pixels(mark, size).ok()?)
    })
    .clone()
}

/// The licences of everything the app is built from, which its bundle holds.
fn notices() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let file = program
        .parent()?
        .parent()?
        .join("Resources/THIRD-PARTY-NOTICES.txt");
    file.is_file().then_some(file)
}

impl PreferencesView {
    fn settings(&self, cx: &mut Context<Self>) -> Div {
        const CHOICES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
        let p = Palette::get(cx);
        let current = Services::get(cx).settings.appearance;
        let library = Services::library(cx).dir().to_path_buf();
        let config = Services::get(cx).config.clone();
        let pick: Pick = Rc::new(|i, _, cx| {
            Services::update(cx, |s| s.appearance = CHOICES[i]);
            palette::apply(CHOICES[i], cx);
        });
        let add = format!(
            "claude mcp add --scope user terminal-svg -- {}",
            server_command()
        );
        let copied = add.clone();
        let shown = library.clone();
        div()
            .v_flex()
            .gap(px(34.))
            .child(
                div()
                    .child(heading("Recordings folder", "", cx))
                    .child(
                        div()
                            .h_flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(library.display().to_string()),
                            )
                            .child(button("reveal", "Show").on_click(move |_, _, cx| {
                                let _ = std::fs::create_dir_all(&shown);
                                cx.reveal_path(&shown);
                            }))
                            .child(button("choose", "Change…").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.choose_library(window, cx);
                                },
                            ))),
                    )
                    .child(
                        soft("The command line and AI assistants save here too.", cx).mt(px(6.)),
                    ),
            )
            .child(
                div()
                    .child(heading("Appearance", "", cx))
                    .child(div().flex().child(segmented(
                        "appearance",
                        &["Match system", "Light", "Dark"],
                        CHOICES.iter().position(|c| *c == current).unwrap_or(0),
                        pick,
                    ))),
            )
            .child(
                div()
                    .child(heading("Record with AI", "", cx))
                    .child(soft(
                        "Run this once in a terminal to set up Claude Code. Then ask it to \
                         record something, and watch it here.",
                        cx,
                    ))
                    .child(
                        div()
                            .h_flex()
                            .gap(px(8.))
                            .mt(px(10.))
                            .p(px(8.))
                            .pl(px(14.))
                            .rounded(px(9.))
                            .bg(p.field)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(MONO)
                                    .text_size(px(12.))
                                    .child(add),
                            )
                            .child(button("copy", "Copy").primary().on_click(
                                move |_, window, cx| {
                                    let text = copied.clone();
                                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    confirm("Command copied", window, cx);
                                },
                            )),
                    )
                    .child(div().flex().mt(px(10.)).child(
                        button("others", "Set up another assistant").on_click(|_, _, cx| {
                            cx.open_url(&format!("{SITE}/docs/mcp/"));
                        }),
                    )),
            )
            .child(div().child(heading("Defaults", "", cx)).child(soft(
                format!(
                    "New recordings start with the theme and style set in {}, \
                                     the same as on the command line.",
                    config.display()
                ),
                cx,
            )))
    }

    fn about(&self, cx: &mut Context<Self>) -> Div {
        let links = [
            ("terminal-svg.dev", SITE.to_string()),
            ("Docs", format!("{SITE}/docs/")),
            ("Source code", SOURCE.to_string()),
            ("Releases", format!("{SOURCE}/releases")),
            ("Report a problem", format!("{SOURCE}/issues")),
        ];
        let ink = Palette::get(cx).ink;
        div()
            .v_flex()
            .gap(px(34.))
            .child(
                div()
                    .h_flex()
                    .gap(px(20.))
                    .when_some(logo(), |s, logo| s.child(img(logo).size(px(84.))))
                    .child(
                        div()
                            .v_flex()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_semibold()
                                    .child("Terminal SVG"),
                            )
                            .child(format!("Version {}", env!("CARGO_PKG_VERSION")))
                            .child(soft(
                                "Record a terminal and turn it into an animated SVG.",
                                cx,
                            ))
                            .child(div().h_flex().flex_wrap().gap(px(16.)).mt(px(6.)).children(
                                links.map(|(label, url)| {
                                    Link::new(label)
                                        .href(url)
                                        .underline()
                                        .text_color(ink)
                                        .child(label)
                                }),
                            )),
                    ),
            )
            .child(self.updates(cx))
            .child(
                div()
                    .v_flex()
                    .gap(px(10.))
                    .child(soft(
                        "© 2026 Russ McKendrick. MIT licence. The font is JetBrains Mono, \
                         under the SIL Open Font License.",
                        cx,
                    ))
                    .when_some(notices(), |s, file| {
                        s.child(
                            div().flex().child(
                                button("licences", "Licences")
                                    .on_click(move |_, _, cx| cx.open_with_system(&file)),
                            ),
                        )
                    }),
            )
    }

    fn updates(&self, cx: &mut Context<Self>) -> Div {
        let p = Palette::get(cx);
        let updates = Updates::shared(cx);
        let Updates { install, phase } = updates.read(cx);
        let (install, phase) = (install.clone(), phase.clone());
        let next = updates.read(cx).next();
        let on = Services::get(cx).settings.check_for_updates;
        let part = match &phase {
            Phase::Downloading(r, got) if r.size > 0 => Some(*got as f32 / r.size as f32),
            _ => None,
        };
        let by_brew = install == Install::Homebrew && matches!(phase, Phase::Available(_));
        let notes = matches!(phase, Phase::Available(_) | Phase::Failed(Some(_), _));
        let what = match install {
            Install::NotInstalled => "Only an installed copy looks for updates.",
            Install::Translocated => {
                "macOS is running this from a temporary place. Move it to Applications, and \
                 open it from there to get updates."
            }
            _ => "Asks GitHub when the app opens, and once a day.",
        };
        let section = div()
            .v_flex()
            .gap(px(10.))
            .p(px(18.))
            .rounded(px(12.))
            .bg(p.side)
            .border_1()
            .border_color(p.line)
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .child(div().font_semibold().child("Look for updates"))
                    .when(install.can_check(), |s| {
                        s.child(
                            Switch::new("updates")
                                .checked(on)
                                .color(p.red)
                                .accessibility_label("Look for updates")
                                .on_click(cx.listener(|_, on: &bool, _, cx| {
                                    let on = *on;
                                    Services::update(cx, |s| s.check_for_updates = on);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(soft(what, cx));
        if !install.can_check() {
            return section;
        }
        let words = phase.words();
        section
            .child(
                div()
                    .id("update-status")
                    .role(Role::Status)
                    .aria_label(words.clone())
                    .pt(px(8.))
                    .child(words),
            )
            .when(by_brew, |s| {
                s.child(soft("Homebrew installed this copy, so update it with:", cx))
                    .child(
                        div()
                            .p(px(10.))
                            .rounded(px(8.))
                            .bg(p.field)
                            .font_family(MONO)
                            .text_size(px(12.))
                            .child(UPGRADE),
                    )
            })
            .when_some(part, |s, part| {
                s.child(
                    div().h(px(6.)).rounded_full().bg(p.field).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(p.ink)
                            .w(relative(part.clamp(0.02, 1.0))),
                    ),
                )
            })
            .when(
                !matches!(phase, Phase::Downloading(..) | Phase::Installing(_)),
                |s| {
                    s.child(
                        div()
                            .h_flex()
                            .gap(px(8.))
                            .when_some(next, |s, label| {
                                s.child(button("next", label).primary().on_click(|_, _, cx| {
                                    Updates::shared(cx).update(cx, |updates, cx| updates.go_on(cx));
                                }))
                            })
                            .when(notes, |s| {
                                s.child(button("notes", "Release notes").on_click(|_, _, cx| {
                                    let page = Updates::shared(cx).read(cx).page();
                                    cx.open_url(&page);
                                }))
                            })
                            .when(next.is_none(), |s| {
                                s.child(
                                    button("look", "Check now").disabled(phase.busy()).on_click(
                                        |_, _, cx| {
                                            Updates::shared(cx)
                                                .update(cx, |updates, cx| updates.look(true, cx));
                                        },
                                    ),
                                )
                            }),
                    )
                },
            )
    }
}

impl Render for PreferencesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const PAGES: [Page; 2] = [Page::Settings, Page::About];
        let view = cx.weak_entity();
        let pick: Pick = Rc::new(move |i, _, cx| {
            let _ = view.update(cx, |view, cx| view.turn_to(PAGES[i], cx));
        });
        let page = match self.page {
            Page::Settings => self.settings(cx),
            Page::About => self.about(cx),
        };
        div()
            .track_focus(&self.focus)
            .size_full()
            .v_flex()
            .child(
                toolbar()
                    .child(
                        toolbar_left().child(
                            button("back", "Library")
                                .ghost()
                                .icon(gpui_kit::assets::IconName::ChevronLeft)
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(super::ShowLibrary), cx);
                                }),
                        ),
                    )
                    .child(div().flex_shrink_0().child(segmented(
                        "page",
                        &["Settings", "About"],
                        PAGES.iter().position(|p| *p == self.page).unwrap_or(0),
                        pick,
                    )))
                    // As wide as the left, so the choice is in the middle.
                    .child(div().flex_1()),
            )
            .child(
                div().flex_1().min_h_0().child(
                    div().size_full().overflow_y_scrollbar().child(
                        div()
                            .flex()
                            .justify_center()
                            .child(div().w(px(620.)).py(px(36.)).child(page)),
                    ),
                ),
            )
    }
}
