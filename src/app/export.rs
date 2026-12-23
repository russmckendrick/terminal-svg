//! The export sheet: every format with the size it really comes to.

use std::sync::Arc;

use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{Selectable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::editor::{Editor, folder_of, markdown_path};
use super::inspector::PairTheme;
use super::palette::Palette;
use super::shell::{complain, confirm};
use super::widgets::*;
use crate::document::{Format, write_atomically};

const SCALES: [f32; 3] = [1.0, 2.0, 3.0];

pub struct ExportSheet {
    editor: WeakEntity<Editor>,
    focus: FocusHandle,
    /// The moment to export as a still, in recorded time.
    still: Option<f64>,
    formats: Vec<Format>,
    chosen: usize,
    scale: usize,
    /// What each format came to, once rendered.
    ready: Vec<Option<Result<Arc<Vec<u8>>, String>>>,
    rendering: Option<Task<()>>,
}

impl ExportSheet {
    pub fn new(
        editor: WeakEntity<Editor>,
        still: Option<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut formats = vec![Format::Svg, Format::LightAndDark];
        if still.is_some() {
            formats.push(Format::StillSvg);
        }
        formats.push(Format::Png);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // The editor is busy opening this sheet, so its document can't be
        // read until it's done.
        cx.defer_in(window, |this, _, cx| this.render_all(cx));
        Self {
            editor,
            focus,
            still,
            ready: vec![None; formats.len()],
            formats,
            chosen: 0,
            scale: 1,
            rendering: None,
        }
    }

    fn render_all(&mut self, cx: &mut Context<Self>) {
        self.ready = vec![None; self.formats.len()];
        let (still, scale) = (self.still, SCALES[self.scale]);
        let formats = self.formats.clone();
        let Ok(document) = self
            .editor
            .read_with(cx, |editor, _| editor.document.for_export())
        else {
            return;
        };
        let document = Arc::new(document);
        self.rendering = Some(cx.spawn(async move |this, cx| {
            for (i, format) in formats.into_iter().enumerate() {
                let document = Arc::clone(&document);
                let made = cx
                    .background_spawn(async move {
                        let bytes = document.export(format, still, scale);
                        bytes.map(Arc::new).map_err(|e| format!("{e:#}"))
                    })
                    .await;
                let kept = this.update(cx, |this, cx| {
                    this.ready[i] = Some(made);
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn format(&self) -> Format {
        self.formats[self.chosen]
    }

    fn bytes(&self) -> Option<Arc<Vec<u8>>> {
        self.ready[self.chosen].clone()?.ok()
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        let _ = self
            .editor
            .update(cx, |editor, cx| editor.close_export(window, cx));
    }

    fn file_name(&self, cx: &App) -> String {
        let name = self
            .editor
            .read_with(cx, |editor, _| editor.name().to_string())
            .unwrap_or_else(|_| "recording".into());
        format!("{name}.{}", self.format().extension())
    }

    fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bytes) = self.bytes() else { return };
        let Ok(folder) = self
            .editor
            .read_with(cx, |editor, cx| folder_of(&editor.document, cx))
        else {
            return;
        };
        let chosen = cx.prompt_for_new_path(&folder, Some(&self.file_name(cx)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match write_atomically(&path, &bytes) {
                    Ok(()) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        confirm(format!("Saved {name}"), window, cx);
                        this.close(window, cx);
                    }
                    Err(e) => complain(format!("{e:#}"), window, cx),
                }
            });
        })
        .detach();
    }

    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.format() == Format::Png {
            let Some(bytes) = self.bytes() else { return };
            let image = Image::from_bytes(ImageFormat::Png, bytes.to_vec());
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
            return confirm("Image copied", window, cx);
        }
        let file = self.file_name(cx);
        let name = file.trim_end_matches(".svg");
        let markdown = format!("![{name}]({})", markdown_path(&file));
        cx.write_to_clipboard(ClipboardItem::new_string(markdown));
        confirm("Markdown copied", window, cx);
    }

    fn row(&self, i: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::get(cx);
        let (title, detail) = match (self.formats[i], self.still) {
            (Format::Svg, Some(_)) => ("Animated SVG", "Plays in a README or web page"),
            (Format::Svg, None) => ("SVG", "Sharp at any size"),
            (Format::LightAndDark, _) => ("Light and dark SVG", "Follows the reader’s setting"),
            (Format::StillSvg, _) => ("Still SVG", "The moment under the playhead"),
            (Format::Png, Some(_)) => ("PNG", "The moment under the playhead"),
            (Format::Png, None) => ("PNG", "For places that don’t take SVG"),
        };
        let size = match &self.ready[i] {
            None => "…".to_string(),
            Some(Ok(bytes)) => file_size(bytes.len()),
            Some(Err(_)) => "Can’t be made".to_string(),
        };
        let on = i == self.chosen;
        reachable(div().id(title), cx)
            .border_1()
            .border_color(p.ink.opacity(0.))
            .role(Role::RadioButton)
            .aria_label(title)
            .aria_selected(on)
            .h_flex()
            .gap(px(12.))
            .px(px(12.))
            .py(px(9.))
            .rounded(px(8.))
            .when(on, |s| s.bg(p.field))
            .child(
                div()
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_color(if on { p.red } else { p.soft })
                    .map(|s| if on { s.border_4() } else { s.border_1() }),
            )
            .child(
                div()
                    .flex_1()
                    .child(div().font_medium().child(title))
                    .child(soft(detail, cx)),
            )
            .child(soft(size, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = i;
                cx.notify();
            }))
    }

    /// What can be set for the chosen format.
    fn extras(&self, cx: &mut Context<Self>) -> Option<Div> {
        match self.format() {
            Format::LightAndDark => {
                let editor = self.editor.upgrade()?;
                Some(editor.update(cx, |editor, cx| {
                    let (light, dark) = editor.document.state().pair.clone();
                    div()
                        .v_flex()
                        .gap(px(6.))
                        .child(field(
                            "On light pages",
                            editor.theme_menu("light", &light, true, cx),
                        ))
                        .child(field(
                            "On dark pages",
                            editor.theme_menu("dark", &dark, false, cx),
                        ))
                }))
            }
            Format::Png => Some(field(
                "Scale",
                div().h_flex().gap(px(6.)).children(
                    ["1×", "2×", "3×"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| {
                            button(label, label)
                                .selected(i == self.scale)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.scale = i;
                                    this.render_all(cx);
                                }))
                        }),
                ),
            )),
            _ => None,
        }
    }
}

impl Focusable for ExportSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ExportSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::get(cx);
        let secrets = self
            .editor
            .read_with(cx, |editor, _| editor.secrets.len())
            .unwrap_or(0);
        let problem = match &self.ready[self.chosen] {
            Some(Err(e)) => Some(e.clone()),
            _ => None,
        };
        let png = self.format() == Format::Png;
        let warning = (secrets > 0).then(|| {
            let found = match secrets {
                1 => "What looks like a password or key is".to_string(),
                n => format!("{n} things that look like passwords or keys are"),
            };
            div()
                .rounded(px(9.))
                .bg(p.wash)
                .px(px(14.))
                .py(px(12.))
                .h_flex()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().child(match png {
                    true => format!("{found} in this recording."),
                    false => format!("{found} in this recording, and an SVG carries all of it."),
                }))
                .child(button("mask", "Mask").danger().on_click(cx.listener(
                    |this, _, window, cx| {
                        let _ = this
                            .editor
                            .update(cx, |editor, cx| editor.redact_secrets(window, cx));
                        this.render_all(cx);
                    },
                )))
        });
        div()
            .id("export-backdrop")
            .key_context("Editor")
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(0.35))
            .flex()
            .items_center()
            .justify_center()
            .on_action(cx.listener(|this, action: &PairTheme, _, cx| {
                let _ = this.editor.update(cx, |editor, cx| {
                    editor.change("", cx, |s| match action.light {
                        true => s.pair.0 = action.theme.clone(),
                        false => s.pair.1 = action.theme.clone(),
                    });
                });
                this.render_all(cx);
            }))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .child(
                div()
                    .id("export-sheet")
                    .role(Role::Dialog)
                    .aria_label("Export")
                    .occlude()
                    .w(px(460.))
                    .rounded(px(12.))
                    .bg(p.paper)
                    .shadow_xl()
                    .p(px(18.))
                    .v_flex()
                    .gap(px(14.))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(div().text_size(px(17.)).font_semibold().child("Export"))
                    .children(warning)
                    .child(
                        div()
                            .v_flex()
                            .gap(px(2.))
                            .children((0..self.formats.len()).map(|i| self.row(i, cx))),
                    )
                    .children(self.extras(cx).map(|e| e.px(px(12.))))
                    .children(problem.map(|text| soft(text, cx)))
                    .child(
                        div()
                            .h_flex()
                            .gap(px(8.))
                            .mt(px(4.))
                            .child(
                                button("copy", if png { "Copy image" } else { "Copy Markdown" })
                                    .ghost()
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.copy(window, cx)),
                                    ),
                            )
                            .child(div().flex_1())
                            .child(button("cancel", "Cancel").on_click(
                                cx.listener(|this, _, window, cx| this.close(window, cx)),
                            ))
                            .child(
                                button("save-as", "Save as…")
                                    .primary()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_as(window, cx);
                                    })),
                            ),
                    ),
            )
    }
}
