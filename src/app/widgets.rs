//! The few controls GPUI Kit doesn't have, or has in another shape.

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::palette::Palette;

/// The strip along the top of every screen, which also moves the window.
pub fn toolbar() -> TitleBar {
    TitleBar::new().h(px(48.)).pr(px(14.)).gap(px(12.))
}

/// The left half of a toolbar.
pub fn toolbar_left() -> Div {
    div().h_flex().gap(px(12.)).flex_1().min_w_0()
}

pub type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A row of choices, one of them current.
pub fn segmented(id: &'static str, items: &[&'static str], current: usize, pick: Pick) -> Div {
    div().children([Segmented {
        id,
        items: items.to_vec(),
        current,
        pick,
    }])
}

#[derive(IntoElement)]
struct Segmented {
    id: &'static str,
    items: Vec<&'static str>,
    current: usize,
    pick: Pick,
}

impl RenderOnce for Segmented {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Palette::get(cx);
        let (current, pick) = (self.current, self.pick);
        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .h_flex()
            .bg(p.field)
            .rounded(px(8.))
            .p(px(3.))
            .children(self.items.into_iter().enumerate().map(move |(i, label)| {
                let pick = Rc::clone(&pick);
                let pressed = Rc::clone(&pick);
                reachable(div().id(label), cx)
                    .border_1()
                    .border_color(p.ink.opacity(0.))
                    .role(Role::RadioButton)
                    .aria_label(label)
                    .aria_selected(i == current)
                    .flex_1()
                    .h(px(26.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .font_medium()
                    .whitespace_nowrap()
                    .when(i == current, |s| s.bg(p.paper).shadow_xs())
                    .when(i != current, |s| s.hover(|s| s.text_color(p.soft)))
                    // In a toolbar, a press that slips must not move the window.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| pick(i, window, cx))
                    // VoiceOver's press, which doesn't arrive as a click here.
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        pressed(i, window, cx);
                    })
                    .child(label)
            }))
    }
}

/// A labelled control in the inspector.
pub fn field(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .h_flex()
        .justify_between()
        .gap(px(12.))
        .min_h(px(30.))
        .child(div().flex_shrink_0().child(label.into()))
        .child(control)
}

/// A heading over a group of controls, with an aside on the right.
pub fn heading(label: &'static str, aside: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .h_flex()
        .justify_between()
        .mb(px(8.))
        .child(div().font_semibold().child(label))
        .child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(aside.into()),
        )
}

pub fn soft(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// The mark for something being recorded.
pub fn dot(cx: &App) -> Div {
    div()
        .size(px(9.))
        .flex_shrink_0()
        .rounded_full()
        .bg(Palette::get(cx).red)
}

/// A plain button of the app's usual height.
pub fn button(id: &'static str, label: &'static str) -> Button {
    Button::new(id).label(label).h(px(30.)).text_size(px(13.))
}

/// Let Tab reach something that is clicked, Return press it, and show when it
/// has the focus.
pub fn reachable<E: StatefulInteractiveElement + InteractiveElement + Styled>(
    element: E,
    cx: &App,
) -> E {
    let ink = Palette::get(cx).ink;
    element
        .tab_index(0)
        .cursor_pointer()
        .focus_visible(move |s| s.border_color(ink))
}

/// The ring round the current choice among pictures.
pub fn ring<E: Styled>(element: E, on: bool, cx: &App) -> E {
    let red = Palette::get(cx).red;
    element
        .border_2()
        .border_color(if on { red } else { red.opacity(0.) })
}

/// "7.9 s", or "1:23" from a minute up.
pub fn seconds(time: f64) -> String {
    if time < 60.0 {
        format!("{time:.1} s")
    } else {
        clock(time)
    }
}

pub fn clock(time: f64) -> String {
    let whole = time.max(0.0) as u64;
    match whole / 3600 {
        0 => format!("{}:{:02}", whole / 60, whole % 60),
        hours => format!("{hours}:{:02}:{:02}", whole / 60 % 60, whole % 60),
    }
}

pub fn file_size(bytes: usize) -> String {
    match bytes as f64 {
        b if b < 1e6 => format!("{:.1} KB", b / 1e3),
        b => format!("{:.1} MB", b / 1e6),
    }
}
