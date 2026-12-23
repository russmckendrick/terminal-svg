//! The app's colours: the paper, ink and red of terminal-svg.dev. Red only
//! ever means recording, the playhead, or the current choice.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, WindowAppearance, px, rgb};

#[derive(Clone, Copy)]
pub struct Palette {
    pub paper: Hsla,
    pub side: Hsla,
    pub stage: Hsla,
    pub ink: Hsla,
    pub soft: Hsla,
    pub line: Hsla,
    pub field: Hsla,
    pub red: Hsla,
    pub wash: Hsla,
    /// Typed commands on the timeline, and the ink that goes on them.
    pub amber: Hsla,
    pub on_amber: Hsla,
}

impl Global for Palette {}

pub const MONO: &str = "JetBrainsMono Nerd Font Mono";

impl Palette {
    fn new(dark: bool) -> Self {
        let pick = |light: u32, dark_: u32| rgb(if dark { dark_ } else { light }).into();
        Self {
            paper: pick(0xfffdf8, 0x24211d),
            side: pick(0xf8f5ed, 0x1e1c18),
            stage: pick(0xdfdacf, 0x12110f),
            ink: pick(0x1a1917, 0xf3eee4),
            soft: pick(0x625f58, 0xb3ab9e),
            line: pick(0xddd8cf, 0x3a362f),
            field: pick(0xf0ece2, 0x312d27),
            red: pick(0xc23a24, 0xd4452d),
            wash: pick(0xf8dfda, 0x4a251d),
            amber: pick(0xf1c46f, 0xc99b45),
            on_amber: rgb(0x1a1917).into(),
        }
    }

    pub fn get(cx: &App) -> Self {
        *cx.global::<Self>()
    }
}

/// Which appearance the user asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Colour GPUI Kit's own components to match, and redraw everything.
pub fn apply(appearance: Appearance, cx: &mut App) {
    let dark = match appearance {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    let p = Palette::new(dark);
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    // Changing mode loads the Kit's own colours, so it comes first.
    Theme::change(mode, None, cx);
    Theme::update(cx, |kit| {
        kit.font_size = px(13.);
        kit.mono_font_family = MONO.into();
        kit.mono_font_size = px(13.);
        kit.radius = px(7.);
        kit.radius_lg = px(11.);
        let c = &mut kit.colors;
        (c.background, c.foreground) = (p.paper, p.ink);
        (c.popover, c.popover_foreground) = (p.paper, p.ink);
        (c.muted, c.muted_foreground) = (p.field, p.soft);
        (c.border, c.input) = (p.line, p.line);
        (c.caret, c.ring, c.link) = (p.red, p.red, p.red);
        (c.title_bar, c.title_bar_border) = (p.paper, p.line);
        c.selection = p.amber.opacity(0.45);
        (c.primary, c.primary_foreground) = (p.ink, p.paper);
        (c.primary_hover, c.primary_active) = (p.ink.opacity(0.86), p.ink.opacity(0.74));
        c.button_primary = p.ink;
        c.button_primary_foreground = p.paper;
        c.button_primary_hover = p.ink.opacity(0.86);
        c.button_primary_active = p.ink.opacity(0.74);
        (c.secondary, c.secondary_foreground) = (p.field, p.ink);
        (c.secondary_hover, c.secondary_active) = (p.line, p.line);
        (c.button, c.button_foreground) = (p.field, p.ink);
        (c.button_hover, c.button_active) = (p.line, p.line);
        c.button_secondary = p.field;
        c.button_secondary_foreground = p.ink;
        (c.button_secondary_hover, c.button_secondary_active) = (p.line, p.line);
        let on_red: Hsla = rgb(0xffffff).into();
        (c.danger, c.danger_foreground) = (p.red, on_red);
        (c.danger_hover, c.danger_active) = (p.red.opacity(0.88), p.red.opacity(0.76));
        c.button_danger = p.red;
        c.button_danger_foreground = on_red;
        (c.button_danger_hover, c.button_danger_active) =
            (p.red.opacity(0.88), p.red.opacity(0.76));
        (c.accent, c.accent_foreground) = (p.field, p.ink);
        (c.switch, c.switch_thumb) = (p.line, on_red);
        (c.slider_bar, c.slider_thumb) = (p.red, p.red);
        c.scrollbar = p.paper.opacity(0.);
        (c.scrollbar_thumb, c.scrollbar_thumb_hover) = (p.line, p.soft);
    });
    cx.set_global(p);
    cx.refresh_windows();
}

pub fn color(c: crate::theme::Rgb) -> Hsla {
    rgb(u32::from_be_bytes([0, c.r, c.g, c.b])).into()
}
