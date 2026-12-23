//! PNG output: the static SVG, rasterized in-process.
//!
//! For places that won't take an SVG, and for the MCP server, whose client
//! needs to see what it made. The renderer reads neither embedded WOFF2 nor
//! `prefers-color-scheme`, so the bundled font is handed to it directly
//! under the family name the SVG asks for, and dual-theme documents are
//! refused rather than silently half-drawn.

use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result, bail};
use resvg::{tiny_skia, usvg};

use crate::font;

/// Longest side of an image this module will draw. A scrollback thousands
/// of lines long would otherwise ask for gigabytes.
const MAX_SIDE: f32 = 16_384.0;

/// How large to draw.
#[derive(Debug, Clone, Copy)]
pub enum Size {
    /// Pixels per SVG unit.
    Scale(f32),
    /// Up to this many pixels per unit, shrunk so neither side is longer
    /// than the limit.
    Within { scale: f32, longest: f32 },
}

/// Rasterize an SVG written by this crate.
pub fn from_svg(svg: &str, size: Size) -> Result<Vec<u8>> {
    Ok(pixels(svg, size)?.encode_png()?)
}

/// The same, as premultiplied RGBA pixels.
pub fn pixels(svg: &str, size: Size) -> Result<tiny_skia::Pixmap> {
    if svg.contains("prefers-color-scheme") {
        bail!("a PNG holds one theme; use --theme instead of --theme-light/--theme-dark");
    }
    let options = usvg::Options {
        fontdb: fonts(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).context("failed to rasterize the SVG")?;

    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = match size {
        Size::Scale(scale) => {
            if !(scale > 0.0 && scale.is_finite()) {
                bail!("--scale must be greater than 0");
            }
            if w.max(h) * scale > MAX_SIDE {
                bail!(
                    "the PNG would be {:.0}x{:.0} pixels; the limit is {MAX_SIDE} a side \
                     (lower --scale, or write an SVG)",
                    w * scale,
                    h * scale
                );
            }
            scale
        }
        Size::Within { scale, longest } => scale.min(longest / w.max(h)),
    };

    let side = |v: f32| (v * scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(side(w), side(h)).context("the image is too large")?;
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(pixmap)
}

/// The bundled faces plus the system's, for titles and emoji. Scanning the
/// system's takes a moment, so it happens once per process.
fn fonts() -> Arc<usvg::fontdb::Database> {
    static CELL: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    Arc::clone(CELL.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(font::assets::regular().to_vec());
        db.load_font_data(font::assets::bold().to_vec());
        // Register them again under the name the @font-face blocks declare.
        let bundled: Vec<_> = db.faces().cloned().collect();
        for mut face in bundled {
            for family in &mut face.families {
                family.0 = font::EMBEDDED_FAMILY.to_string();
            }
            db.push_face_info(face);
        }
        db.load_system_fonts();
        db.set_monospace_family(font::EMBEDDED_FAMILY);

        // Text whose family is missing is dropped, so point the generic
        // names at something installed; a bare container has only ours.
        let installed = |name: &&str| {
            db.faces()
                .any(|f| f.families.iter().any(|(family, _)| family == name))
        };
        let sans = [
            "Helvetica Neue",
            "Arial",
            "Segoe UI",
            "Liberation Sans",
            "DejaVu Sans",
            "Noto Sans",
        ]
        .into_iter()
        .find(installed)
        .unwrap_or(font::EMBEDDED_FAMILY);
        db.set_sans_serif_family(sans);
        db.set_serif_family(sans);
        Arc::new(db)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::RenderOptions;
    use crate::pipeline::{SourceInput, render_svg};

    fn svg(text: &str, opts: &RenderOptions) -> String {
        let bytes = text.as_bytes();
        render_svg(&SourceInput::Ansi { bytes }, opts).unwrap()
    }

    fn decode(png: &[u8]) -> tiny_skia::Pixmap {
        tiny_skia::Pixmap::decode_png(png).unwrap()
    }

    /// No window, one theme: every pixel is background or text.
    fn bare() -> RenderOptions {
        RenderOptions {
            no_window: true,
            no_shadow: true,
            cols: Some(4),
            ..Default::default()
        }
    }

    #[test]
    fn scale_sets_the_pixel_size() {
        let doc = svg("hi", &bare());
        let one = decode(&from_svg(&doc, Size::Scale(1.0)).unwrap());
        let two = decode(&from_svg(&doc, Size::Scale(2.0)).unwrap());
        assert!((two.width() as i32 - 2 * one.width() as i32).abs() <= 1);
        assert!((two.height() as i32 - 2 * one.height() as i32).abs() <= 1);
    }

    #[test]
    fn text_is_drawn_with_the_bundled_font() {
        // U+E0B0 exists only in the bundled Nerd Font, so ink there proves
        // the family name resolved to it.
        let blank = from_svg(&svg(" ", &bare()), Size::Scale(2.0)).unwrap();
        for text in ["M", "\u{e0b0}", "\x1b[1mM\x1b[0m"] {
            let drawn = from_svg(&svg(text, &bare()), Size::Scale(2.0)).unwrap();
            let (a, b) = (decode(&blank), decode(&drawn));
            let changed = a
                .pixels()
                .iter()
                .zip(b.pixels())
                .filter(|(x, y)| x != y)
                .count();
            assert!(changed > 40, "{text:?} left only {changed} pixels");
        }
    }

    #[test]
    fn neighbouring_backgrounds_leave_no_seam() {
        // Black, then dark grey, joining part-way through a pixel.
        let text = "\x1b[48;2;0;0;0m        \x1b[48;2;31;31;31m        \x1b[0m";
        let mut opts = bare();
        opts.theme = Some("github-light".into());
        opts.cols = Some(16);
        let image = decode(&from_svg(&svg(text, &opts), Size::Scale(1.0)).unwrap());
        let y = image.height() / 2;
        let row: Vec<u8> = (0..image.width())
            .map(|x| image.pixel(x, y).unwrap().red())
            .collect();
        let start = row.iter().position(|&r| r == 0).unwrap();
        let end = row.iter().rposition(|&r| r == 31).unwrap();
        assert!(row[start..=end].iter().all(|&r| r <= 31), "{row:?}");
    }

    #[test]
    fn within_shrinks_to_fit() {
        let doc = svg(&"line\n".repeat(200), &bare());
        let size = Size::Within {
            scale: 2.0,
            longest: 900.0,
        };
        let image = decode(&from_svg(&doc, size).unwrap());
        assert!(image.height() <= 901 && image.height() > 800);
    }

    #[test]
    fn oversized_and_dual_documents_are_refused() {
        let doc = svg(&"line\n".repeat(200), &bare());
        let err = from_svg(&doc, Size::Scale(50.0)).unwrap_err().to_string();
        assert!(err.contains("limit"), "{err}");
        assert!(from_svg(&doc, Size::Scale(0.0)).is_err());

        let dual = RenderOptions {
            theme_light: Some("github-light".into()),
            theme_dark: Some("github-dark".into()),
            ..bare()
        };
        let err = from_svg(&svg("hi", &dual), Size::Scale(1.0)).unwrap_err();
        assert!(err.to_string().contains("one theme"), "{err}");
    }
}
