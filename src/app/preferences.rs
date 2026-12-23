//! Settings: where recordings go, how the app looks, and connecting an AI
//! assistant.

use std::rc::Rc;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::*;

use super::palette::{self, Appearance, MONO, Palette};
use super::settings::Services;
use super::shell::{complain, confirm};
use super::widgets::*;

pub struct PreferencesView {
    focus: FocusHandle,
}

impl PreferencesView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
        }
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

impl Render for PreferencesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .track_focus(&self.focus)
            .size_full()
            .v_flex()
            .child(
                toolbar().child(
                    toolbar_left()
                        .child(
                            button("back", "Library")
                                .ghost()
                                .icon(gpui_kit::assets::IconName::ChevronLeft)
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(super::ShowLibrary), cx);
                                }),
                        )
                        .child(div().font_semibold().child("Settings")),
                ),
            )
            .child(
                div().flex_1().min_h_0().flex().justify_center().child(
                    div()
                        .w(px(620.))
                        .py(px(36.))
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
                                        .child(button("reveal", "Show").on_click(
                                            move |_, _, cx| {
                                                let _ = std::fs::create_dir_all(&shown);
                                                cx.reveal_path(&shown);
                                            },
                                        ))
                                        .child(button("choose", "Change…").on_click(cx.listener(
                                            |this, _, window, cx| {
                                                this.choose_library(window, cx);
                                            },
                                        ))),
                                )
                                .child(
                                    soft("The command line and AI assistants save here too.", cx)
                                        .mt(px(6.)),
                                ),
                        )
                        .child(div().child(heading("Appearance", "", cx)).child(
                            div().flex().child(segmented(
                                "appearance",
                                &["Match system", "Light", "Dark"],
                                CHOICES.iter().position(|c| *c == current).unwrap_or(0),
                                pick,
                            )),
                        ))
                        .child(
                            div()
                                .child(heading("Record with Claude", "", cx))
                                .child(soft(
                                    "Run this once in a terminal. Then ask Claude to record \
                                     something, and watch it here.",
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
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text,
                                                ));
                                                confirm("Command copied", window, cx);
                                            },
                                        )),
                                ),
                        )
                        .child(div().child(heading("Defaults", "", cx)).child(soft(
                            format!(
                                "New recordings start with the theme and style set in {}, \
                                     the same as on the command line.",
                                config.display()
                            ),
                            cx,
                        ))),
                ),
            )
    }
}
