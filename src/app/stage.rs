//! Drawing a terminal natively. The window frame is the SVG renderer's own
//! output, rasterized; the text is painted from the same screens, metrics
//! and font the SVG uses. So the preview can't drift from the export.

use std::cell::RefCell;
use std::sync::Arc;

use gpui_kit::*;

use super::palette::{MONO, color};
use crate::pipeline::Preview;
use crate::png;
use crate::render::shapes::Step;
use crate::render::svg::{Layout, layout, render_window};
use crate::render::text::{resolved_fg, shape, space_free_segments};
use crate::render::{CursorStyle, metrics::Metrics};
use crate::term::screen::Screen;
use crate::theme::Theme;

/// A preview with its geometry worked out, ready to paint at any size.
pub struct Scene {
    pub preview: Preview,
    pub layout: Layout,
    window: RefCell<Option<(f32, Arc<RenderImage>)>>,
}

impl Scene {
    pub fn new(preview: Preview) -> anyhow::Result<Self> {
        let layout = layout(
            preview.animation.cols,
            preview.animation.rows,
            &preview.config,
        )?;
        Ok(Self {
            preview,
            layout,
            window: RefCell::new(None),
        })
    }

    pub fn size(&self) -> Size<Pixels> {
        size(px(self.layout.total_w), px(self.layout.total_h))
    }

    /// The window frame at `scale` device pixels per unit, made once.
    fn window(&self, scale: f32, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
        let mut cached = self.window.borrow_mut();
        if let Some((at, image)) = &*cached
            && *at == scale
        {
            return Some(Arc::clone(image));
        }
        let svg = render_window(&self.layout, &self.preview.theme, &self.preview.config);
        let longest = 4096.0;
        let pixels = png::pixels(&svg, png::Size::Within { scale, longest }).ok()?;
        let image = render_image(pixels)?;
        if let Some((_, old)) = cached.replace((scale, Arc::clone(&image))) {
            cx.drop_image(old, Some(window));
        }
        Some(image)
    }

    /// The same, when no window is at hand.
    pub fn release_later(&self, cx: &mut App) {
        if let Some((_, image)) = self.window.borrow_mut().take() {
            cx.drop_image(image, None);
        }
    }

    /// Free the frame's place on the graphics card.
    pub fn release(&self, window: &mut Window, cx: &mut App) {
        if let Some((_, image)) = self.window.borrow_mut().take() {
            cx.drop_image(image, Some(window));
        }
    }

    /// Paint the moment `time` seconds into playback, `zoom` times its
    /// natural size, with its top left at `origin`.
    pub fn paint(
        &self,
        time: f64,
        origin: Point<Pixels>,
        zoom: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Half steps, so dragging a zoom doesn't redraw it every frame.
        let scale = ((zoom * window.scale_factor() * 2.0).ceil() / 2.0).max(1.0);
        let bounds = Bounds::new(origin, self.size().map(|v| v * zoom));
        if let Some(image) = self.window(scale, window, cx) {
            let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
        }
        let l = &self.layout;
        let frame = self.preview.animation.frame_at(time);
        paint_screen(
            &frame.screen,
            frame.cursor.map(|at| (at, self.preview.config.cursor)),
            &self.preview.theme,
            &l.m,
            origin + point(px(l.origin_x * zoom), px(l.origin_y * zoom)),
            zoom,
            window,
            cx,
        );
    }
}

/// Paint a grid of terminal text.
#[allow(clippy::too_many_arguments)]
pub fn paint_screen(
    screen: &Screen,
    cursor: Option<((usize, usize), CursorStyle)>,
    theme: &Theme,
    m: &Metrics,
    origin: Point<Pixels>,
    zoom: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let (cell_w, line_h) = (m.cell_w * zoom, m.line_h * zoom);
    let at = |col: f32, row: usize| origin + point(px(col * cell_w), px(row as f32 * line_h));
    // On whole device pixels, or neighbouring backgrounds show a seam.
    let device = window.scale_factor();
    let snap = |p: Point<Pixels>| p.map(|v| px((f32::from(v) * device).round() / device));
    // Backgrounds first, across every row, so no glyph is clipped by one.
    for (y, row) in screen.rows.iter().enumerate() {
        for run in row {
            if let Some(bg) = run.bg {
                let corner = at((run.col + run.width) as f32, y + 1);
                let area = Bounds::from_corners(snap(at(run.col as f32, y)), snap(corner));
                window.paint_quad(fill(area, color(bg.resolve(theme))));
            }
        }
    }
    for (y, row) in screen.rows.iter().enumerate() {
        for run in row {
            let fg = color(resolved_fg(run, theme));
            let place = at(run.col as f32, y);
            // In the pieces the SVG has, each at its own column.
            for (offset, segment) in space_free_segments(&run.text) {
                if let Some(outline) = shape(segment, m) {
                    // Between the same rows of pixels as the background.
                    let col = (run.col + offset) as f32;
                    let cell = Bounds::from_corners(snap(at(col, y)), snap(at(col + 1.0, y + 1)));
                    if let Some(path) = path(&outline, cell, m) {
                        window.paint_path(path, fg);
                    }
                    continue;
                }
                let mut font = font(MONO);
                font.features = FontFeatures::disable_ligatures();
                if run.bold {
                    font.weight = FontWeight::BOLD;
                }
                if run.italic {
                    font.style = FontStyle::Italic;
                }
                let style = TextRun {
                    len: segment.len(),
                    font,
                    color: fg,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let advance = cell_w * if run.wide { 2.0 } else { 1.0 };
                let line = window.text_system().shape_line(
                    segment.to_string().into(),
                    px(m.font_size * zoom),
                    &[style],
                    Some(px(advance)),
                );
                let place = place + point(px(offset as f32 * cell_w), px(0.));
                let _ = line.paint(place, px(line_h), TextAlign::Left, None, window, cx);
            }
            let baseline = m.baseline(0) * zoom;
            let width = run.width as f32 * cell_w;
            let thick = (m.underline_thickness * zoom).max(1.0);
            let mut rule = |offset: f32| {
                let top = place + point(px(0.), px(baseline + offset * zoom - thick / 2.0));
                window.paint_quad(fill(Bounds::new(top, size(px(width), px(thick))), fg));
            };
            if run.underline {
                rule(m.underline_offset);
            }
            if run.strikethrough {
                rule(-m.strikeout_offset);
            }
        }
    }
    let Some(((col, row), style)) = cursor else {
        return;
    };
    let place = at(col.min(screen.cols.saturating_sub(1)) as f32, row);
    let ink = color(theme.foreground);
    let (place, area, ink) = match style {
        CursorStyle::Block => (place, size(px(cell_w), px(line_h)), ink.opacity(0.55)),
        CursorStyle::Bar => (
            place,
            size(px((0.15 * m.cell_w).max(1.5) * zoom), px(line_h)),
            ink,
        ),
        CursorStyle::Underline => {
            let h = m.underline_thickness.max(2.0) * zoom;
            let place = place + point(px(0.), px(line_h - h));
            (place, size(px(cell_w), px(h)), ink)
        }
        CursorStyle::None => return,
    };
    window.paint_quad(fill(Bounds::new(place, area), ink));
}

/// A shape's outline, stretched over a cell.
fn path(outline: &[Step], cell: Bounds<Pixels>, m: &Metrics) -> Option<gpui_kit::Path> {
    let at = |x: f32, y: f32| {
        cell.origin
            + point(
                cell.size.width * (x / m.cell_w),
                cell.size.height * (y / m.line_h),
            )
    };
    let mut path = PathBuilder::fill();
    for step in outline {
        match *step {
            Step::Move(x, y) => path.move_to(at(x, y)),
            Step::Line(x, y) => path.line_to(at(x, y)),
            Step::Curve([a, b, c, d, x, y]) => path.cubic_bezier_to(at(x, y), at(a, b), at(c, d)),
        }
    }
    path.close();
    path.build().ok()
}

/// Pixels to an image GPUI can paint: straight alpha, blue first.
pub fn render_image(pixels: resvg::tiny_skia::Pixmap) -> Option<Arc<RenderImage>> {
    let (w, h) = (pixels.width(), pixels.height());
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for p in pixels.pixels() {
        let c = p.demultiply();
        bytes.extend([c.blue(), c.green(), c.red(), c.alpha()]);
    }
    let buffer = image::RgbaImage::from_raw(w, h, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}
