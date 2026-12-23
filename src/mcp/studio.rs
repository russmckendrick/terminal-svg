//! Everything done to a finished recording: rendering, editing, listing —
//! and one-shot captures, which are finished the moment they start.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use rmcp::schemars;
use serde::Deserialize;

use super::{CaptureParams, EditParams, ListParams, RenderParams, Reply};
use crate::capture::pty;
use crate::cast::{self, Event, EventData, Header};
use crate::edit::{self, EditOps};
use crate::embed::{self, EmbeddedSource, SourceKind};
use crate::library::Library;
use crate::options::RenderOptions;
use crate::pipeline::{SourceInput, render_frame, render_svg};
use crate::render::{ChromeStyle, CursorStyle};
use crate::{png, secrets};

/// Sharp enough to judge, small enough not to be scaled down on arrival.
const PREVIEW: png::Size = png::Size::Within {
    scale: 2.0,
    longest: 1400.0,
};
const PNG_SCALE: f32 = 2.0;

/// How the image looks. Anything left out follows the user's own defaults
#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Style {
    /// Theme name or path to a theme .toml
    theme: Option<String>,
    /// With theme_dark: one SVG that follows the reader's light or dark
    /// mode, ideal for a GitHub README
    theme_light: Option<String>,
    /// The dark half of the pair
    theme_dark: Option<String>,
    /// Window frame: macos, windows, ubuntu or none
    chrome: Option<String>,
    /// Window title. An empty string removes it
    title: Option<String>,
    /// Text size in pixels (default 14)
    font_size: Option<f32>,
    /// Space between the window edge and the text, in pixels (default 10)
    padding: Option<f32>,
    /// Space around the window, in pixels (default 24)
    margin: Option<f32>,
    no_shadow: Option<bool>,
    /// Transparent, with no window at all
    no_background: Option<bool>,
    /// Cursor shape in an animation: block, bar, underline or none
    cursor: Option<String>,
    /// Playback speed, e.g. 1.5
    speed: Option<f64>,
    /// Longest pause to keep in an animation, in seconds (default 2)
    idle_time_limit: Option<f64>,
    /// Play once and hold the last frame
    no_loop: Option<bool>,
    /// Start the animation this many seconds into the recording
    from: Option<f64>,
    /// End the animation this many seconds into the recording
    to: Option<f64>,
    /// A still of the finished output instead of an animation
    #[serde(rename = "static")]
    still: Option<bool>,
    /// A still of the output as of this many seconds in
    at: Option<f64>,
}

impl Style {
    fn apply(self, o: &mut RenderOptions) -> Result<()> {
        if self.theme_light.is_some() != self.theme_dark.is_some() {
            bail!("theme_light and theme_dark must be given together");
        }
        if self.theme.is_some() && self.theme_light.is_some() {
            bail!("give either theme, or theme_light and theme_dark");
        }
        // Asking for one theme undoes an earlier pair, and the reverse.
        if self.theme.is_some() {
            (o.theme_light, o.theme_dark) = (None, None);
        }
        fn set<T>(slot: &mut Option<T>, value: Option<T>) {
            if value.is_some() {
                *slot = value;
            }
        }
        set(&mut o.theme, self.theme);
        set(&mut o.theme_light, self.theme_light);
        set(&mut o.theme_dark, self.theme_dark);
        set(&mut o.title, self.title);
        set(&mut o.font_size, self.font_size);
        set(&mut o.padding, self.padding);
        set(&mut o.margin, self.margin);
        set(&mut o.speed, self.speed);
        set(&mut o.idle_time_limit, self.idle_time_limit);
        set(&mut o.from, self.from);
        set(&mut o.to, self.to);
        if let Some(name) = &self.chrome {
            o.chrome = Some(choice::<ChromeStyle>("chrome", name)?);
            // Naming a frame means wanting one.
            o.no_window = false;
        }
        if let Some(name) = &self.cursor {
            o.cursor = Some(choice::<CursorStyle>("cursor", name)?);
        }
        for (slot, value) in [
            (&mut o.no_shadow, self.no_shadow),
            (&mut o.no_background, self.no_background),
            (&mut o.no_loop, self.no_loop),
        ] {
            if let Some(value) = value {
                *slot = value;
            }
        }
        if let Some(still) = self.still {
            o.static_ = still;
            o.at = None;
        }
        set(&mut o.at, self.at);

        for (name, value) in [
            ("font_size", o.font_size.map(f64::from)),
            ("speed", o.speed),
        ] {
            if value.is_some_and(|v| !(v > 0.0 && v <= 1000.0)) {
                bail!("{name} must be greater than 0");
            }
        }
        for (name, value) in [
            ("padding", o.padding.map(f64::from)),
            ("margin", o.margin.map(f64::from)),
            ("idle_time_limit", o.idle_time_limit),
        ] {
            if value.is_some_and(|v| !(0.0..=10_000.0).contains(&v)) {
                bail!("{name} must not be negative");
            }
        }
        Ok(())
    }
}

fn choice<T: ValueEnum>(what: &str, name: &str) -> Result<T> {
    T::from_str(name, true).map_err(|_| {
        let names: Vec<_> = T::value_variants()
            .iter()
            .filter_map(|v| Some(v.to_possible_value()?.get_name().to_string()))
            .collect();
        anyhow::anyhow!("unknown {what} {name:?}; use one of: {}", names.join(", "))
    })
}

/// A recording loaded and ready to draw.
struct Source {
    kind: SourceKind,
    data: Vec<u8>,
    header: Header,
    /// For raw terminal output, one event holding all of it.
    events: Vec<Event>,
    options: RenderOptions,
}

impl Source {
    fn cast(data: Vec<u8>, options: RenderOptions) -> Result<Self> {
        let (header, events) = cast::parse(&data[..])?;
        Ok(Self {
            kind: SourceKind::Cast,
            data,
            header,
            events,
            options,
        })
    }

    fn ansi(data: Vec<u8>, options: RenderOptions) -> Self {
        let (cols, rows) = (options.cols() as u16, options.rows() as u16);
        let text = String::from_utf8_lossy(&data).into_owned();
        Self {
            kind: SourceKind::Ansi,
            header: crate::capture::session::new_header(cols, rows, options.title_fallback.clone()),
            events: vec![Event {
                time: 0.0,
                data: EventData::Output(text),
            }],
            data,
            options,
        }
    }

    fn svg(&self, options: &RenderOptions) -> Result<String> {
        let input = match self.kind {
            SourceKind::Cast => SourceInput::Cast {
                header: &self.header,
                events: &self.events,
            },
            SourceKind::Ansi => SourceInput::Ansi { bytes: &self.data },
        };
        render_svg(&input, options)
    }
}

pub struct Studio {
    library: Library,
    defaults: RenderOptions,
    /// Files written since the server started, which are ours to replace.
    /// An SVG says who made it; a PNG can't.
    written: Mutex<HashSet<PathBuf>>,
}

impl Studio {
    pub fn new(library: Library, defaults: RenderOptions) -> Self {
        Self {
            library,
            defaults,
            written: Mutex::default(),
        }
    }

    pub fn capture(&self, p: CaptureParams) -> Result<Reply> {
        let (cols, rows) = terminal_size(p.cols, p.rows)?;
        let mut options = RenderOptions {
            cols: Some(cols as usize),
            rows: Some(rows as usize),
            title_fallback: Some(p.command.clone()),
            ..self.defaults.clone()
        };
        p.style.apply(&mut options)?;
        // Settle where it goes before running anything.
        let cwd = working_dir(p.cwd.as_deref())?;
        let (output, claimed) = match &p.output {
            Some(path) => (self.check_output(path, p.overwrite)?, false),
            None => (self.library.claim_as(&p.command, "svg")?.1, true),
        };
        let timeout = p.timeout_seconds.unwrap_or(30).clamp(1, 100);
        let result = self.capture_to(&output, &p.command, &cwd, (cols, rows), timeout, options);
        if result.is_err() && claimed {
            let _ = std::fs::remove_file(&output);
        }
        result
    }

    fn capture_to(
        &self,
        output: &Path,
        command: &str,
        cwd: &Path,
        (cols, rows): (u16, u16),
        timeout: u64,
        options: RenderOptions,
    ) -> Result<Reply> {
        let command = shell_command(Some(command));
        let ran = pty::run_in(&command, Some(cwd), cols, rows, Some(timeout))?;
        let status = match ran.exit_code {
            None => "The command was stopped at its timeout.".to_string(),
            Some(0) => "The command succeeded.".to_string(),
            Some(code) => format!("The command failed with exit code {code}."),
        };
        if ran.bytes.is_empty() {
            bail!("{status} It printed nothing, so there is no image.");
        }
        let source = Source::ansi(ran.bytes, options);
        let mut reply = self.write(&source, output, None)?;
        reply.text = format!("{status} {}", reply.text);
        Ok(reply)
    }

    pub fn render(&self, p: RenderParams) -> Result<Reply> {
        let path = self.library.resolve(&p.recording)?;
        let mut source = self.load(&path)?;
        p.style.apply(&mut source.options)?;
        let output = match &p.output {
            Some(output) => self.check_output(output, p.overwrite)?,
            None => {
                self.check_output(&path.with_extension("svg").to_string_lossy(), p.overwrite)?
            }
        };
        self.write(&source, &output, p.preview_at)
    }

    pub fn edit(&self, p: EditParams) -> Result<String> {
        let mut redact = p.redact;
        if p.redact_secrets {
            redact.extend(secrets::patterns());
        }
        if redact.is_empty() && p.cut.is_empty() && p.max_pause.is_none() {
            bail!("nothing to do: give redact_secrets, redact, cut or max_pause");
        }
        if let Some(c) = p.cut.iter().find(|c| !(c.from >= 0.0 && c.to > c.from)) {
            bail!("cut from {} to {} is not a range", c.from, c.to);
        }
        let path = self.library.resolve(&p.recording)?;
        let mut source = self.load(&path)?;
        if source.kind != SourceKind::Cast {
            bail!("that image came from capture, which has no timeline to edit; capture it again");
        }
        let ops = EditOps {
            redact,
            cuts: p.cut.iter().map(|c| (c.from, c.to)).collect(),
            max_pause: p.max_pause,
        };
        let stats = edit::apply(&mut source.header, &mut source.events, &ops)?;

        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let wanted = p.name.unwrap_or_else(|| format!("{stem}-edited"));
        let (name, saved) = self.library.claim(&wanted)?;
        let file = std::fs::File::create(&saved)?;
        cast::write(
            std::io::BufWriter::new(file),
            &source.header,
            &source.events,
        )?;
        Ok(format!(
            "Saved {name:?}: {} masked, {:.1} seconds removed. The original is unchanged.\n\
             file: {}{}",
            stats.redactions,
            stats.time_removed,
            saved.display(),
            warn_about_secrets(&source.header, &source.events, FIX_BY_EDITING)
        ))
    }

    pub fn list(&self, p: ListParams, live: &[String]) -> Result<String> {
        let all = self.library.list()?;
        let dir = self.library.dir().display();
        if all.is_empty() {
            return Ok(format!("No recordings yet in {dir}."));
        }
        let limit = p.limit.unwrap_or(20).max(1);
        let mut out = format!("{} in {dir}, newest first:", plural(all.len(), "recording"));
        for r in all.iter().take(limit) {
            let state = if live.contains(&r.name) {
                ", recording now"
            } else {
                ""
            };
            out.push_str(&format!(
                "\n- {}: {:.1} seconds, {}x{}, {}{state}",
                r.name,
                r.duration,
                r.cols,
                r.rows,
                age(r.modified)
            ));
        }
        if all.len() > limit {
            out.push_str(&format!("\n...and {} more", all.len() - limit));
        }
        Ok(out)
    }

    /// Read a `.cast`, or the recording inside an SVG we made. An SVG's own
    /// look wins over the user's defaults, so re-rendering keeps it.
    fn load(&self, path: &Path) -> Result<Source> {
        if embed::looks_like_terminal_svg(path) {
            let svg = std::fs::read_to_string(path)?;
            let source = embed::extract(&svg)?
                .with_context(|| format!("{} doesn't carry its recording", path.display()))?;
            return match source.kind {
                SourceKind::Cast => Source::cast(source.data, source.options),
                SourceKind::Ansi => Ok(Source::ansi(source.data, source.options)),
            };
        }
        if !cast::looks_like_cast(path) {
            bail!(
                "{} is not a .cast recording or an SVG made by terminal-svg",
                path.display()
            );
        }
        let data = std::fs::read(path)?;
        Source::cast(data, self.defaults.clone())
            .with_context(|| format!("failed to read {}", path.display()))
    }

    /// Only .svg and .png, and never on top of someone else's file unless
    /// told to: a model picking "logo.svg" shouldn't cost anyone their logo.
    fn check_output(&self, output: &str, overwrite: bool) -> Result<PathBuf> {
        let path = std::path::absolute(output)?;
        let extension = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        if !matches!(extension.as_deref(), Some("svg" | "png")) {
            bail!("output must end in .svg or .png");
        }
        let folder = path.parent().context("output has no folder")?;
        if folder == self.library.dir() {
            self.library.create_dir()?;
        } else if !folder.is_dir() {
            bail!("the folder {} does not exist", folder.display());
        }
        let ours = || {
            self.written.lock().unwrap().contains(&path) || embed::looks_like_terminal_svg(&path)
        };
        if path.exists() && !overwrite && !ours() {
            bail!(
                "{} already exists and terminal-svg can't tell it made it; pass overwrite to \
                 replace it",
                path.display()
            );
        }
        Ok(path)
    }

    fn write(&self, source: &Source, output: &Path, preview_at: Option<f64>) -> Result<Reply> {
        let mut options = source.options.clone();
        let is_png = output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        if is_png && options.dual_themes().is_some() {
            bail!("a PNG holds one theme; give style.theme, or write an .svg");
        }
        options.static_ |= is_png;
        let animated = source.kind == SourceKind::Cast && !options.is_static();

        // The preview shows one theme; of a pair, the dark one.
        let mut shown = options.clone();
        let mut note = String::new();
        if let Some((_, dark)) = options.dual_themes() {
            shown.theme = Some(dark.to_string());
            (shown.theme_light, shown.theme_dark) = (None, None);
            note = " (dark half shown)".into();
        }

        let svg = source.svg(&options)?;
        let (document, preview) = if is_png {
            let full = png::from_svg(&svg, png::Size::Scale(PNG_SCALE))?;
            (full, png::from_svg(&svg, PREVIEW)?)
        } else {
            let still = if animated {
                let at = preview_at.or(options.to);
                render_frame(&source.header, &source.events, &shown, at)?
            } else {
                source.svg(&shown)?
            };
            let embedded = EmbeddedSource {
                kind: source.kind,
                data: source.data.clone(),
                options,
            };
            let document = embed::embed(&svg, &embedded).into_bytes();
            (document, png::from_svg(&still, PREVIEW)?)
        };
        std::fs::write(output, &document)
            .with_context(|| format!("failed to write {}", output.display()))?;
        self.written.lock().unwrap().insert(output.to_path_buf());

        let what = match (animated, is_png) {
            (true, _) => "an animated SVG",
            (false, false) => "a still SVG",
            (false, true) => "a PNG",
        };
        let fix = match source.kind {
            SourceKind::Cast => FIX_BY_EDITING,
            SourceKind::Ansi => FIX_BY_REPEATING,
        };
        Ok(Reply {
            text: format!(
                "Wrote {what}, {:.1} KB{note}.\nfile: {}{}",
                document.len() as f64 / 1000.0,
                output.display(),
                warn_about_secrets(&source.header, &source.events, fix)
            ),
            png: Some(preview),
        })
    }
}

/// A paragraph naming anything that looks like a credential, or nothing.
/// `fix` is what the client can do about it.
pub fn warn_about_secrets(header: &Header, events: &[Event], fix: &str) -> String {
    let found = secrets::scan(header, events);
    if found.is_empty() {
        return String::new();
    }
    let list: Vec<String> = found
        .iter()
        .map(|f| format!("- {} ({}) at {:.1} seconds", f.kind, f.hint, f.time))
        .collect();
    format!(
        "\n\nWARNING: this contains {}:\n{}\nAn SVG carries the whole recording inside it, not \
         just what it shows. Tell the user, and {fix} before anyone shares it.",
        plural(found.len(), "possible secret"),
        list.join("\n")
    )
}

pub const FIX_BY_EDITING: &str = "call edit with redact_secrets and render the copy";
const FIX_BY_REPEATING: &str = "capture it again without them";

/// The user's login shell, so the `PATH` is theirs even when the client was
/// started from the Dock — running `command`, or open for typing.
pub fn shell_command(command: Option<&str>) -> Vec<String> {
    if cfg!(windows) {
        let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
        return match command {
            Some(c) => vec![shell, "/C".into(), c.into()],
            None => vec![shell],
        };
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    match command {
        Some(c) => vec![shell, "-l".into(), "-c".into(), c.into()],
        None => vec![shell, "-l".into()],
    }
}

pub fn terminal_size(cols: Option<u16>, rows: Option<u16>) -> Result<(u16, u16)> {
    let (cols, rows) = (cols.unwrap_or(80), rows.unwrap_or(24));
    if !(20..=300).contains(&cols) || !(4..=120).contains(&rows) {
        bail!("cols must be 20 to 300 and rows 4 to 120");
    }
    Ok((cols, rows))
}

pub fn working_dir(cwd: Option<&str>) -> Result<PathBuf> {
    let dir = match cwd {
        Some(dir) => std::path::absolute(dir)?,
        None => std::env::current_dir()?,
    };
    if !dir.is_dir() {
        bail!("cwd {} is not a folder", dir.display());
    }
    Ok(dir)
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn age(when: std::time::SystemTime) -> String {
    let secs = when.elapsed().map_or(0, |d| d.as_secs());
    match secs {
        0..60 => "just now".into(),
        60..3600 => plural((secs / 60) as usize, "minute") + " ago",
        3600..86_400 => plural((secs / 3600) as usize, "hour") + " ago",
        _ => plural((secs / 86_400) as usize, "day") + " ago",
    }
}
