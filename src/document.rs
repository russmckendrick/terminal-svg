//! A recording open for editing: its events, how it should look, undo and
//! redo, and every way of writing it out. No user interface in here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::cast::{self, Event, EventData, Header};
use crate::edit::{self, EditOps};
use crate::embed::{self, EmbeddedSource, SourceKind};
use crate::options::RenderOptions;
use crate::pipeline::{self, Preview, SourceInput, render_svg};
use crate::png;

/// Changes to one control in quick succession undo as one.
const SAME_CHANGE: Duration = Duration::from_millis(900);
const MAX_UNDO: usize = 200;

/// Everything that undo restores. Cheap to copy: events are shared.
#[derive(Clone)]
pub struct State {
    pub header: Arc<Header>,
    pub events: Arc<Vec<Event>>,
    pub options: RenderOptions,
    /// Themes for an SVG that follows the reader's light or dark mode.
    pub pair: (String, String),
}

impl State {
    fn same(&self, other: &State) -> bool {
        self.same_recording(other) && self.options == other.options && self.pair == other.pair
    }

    fn same_recording(&self, other: &State) -> bool {
        Arc::ptr_eq(&self.header, &other.header) && Arc::ptr_eq(&self.events, &other.events)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Animated, or still when the source has no timeline.
    Svg,
    LightAndDark,
    StillSvg,
    Png,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            _ => "svg",
        }
    }
}

#[derive(Clone, Default)]
struct Made {
    dual: bool,
    /// A still, and the moment it shows if not the last.
    still: Option<Option<f64>>,
}

pub struct Document {
    pub name: String,
    /// Where it was read from, and where saving goes.
    pub path: Option<PathBuf>,
    pub kind: SourceKind,
    /// How an SVG was made when it was opened, so saving makes the same kind.
    made: Made,
    /// The bytes as read; written back untouched until events are edited.
    data: Arc<Vec<u8>>,
    opened: State,
    state: State,
    saved: State,
    undo: Vec<State>,
    redo: Vec<State>,
    last_change: Option<(&'static str, Instant)>,
}

impl Document {
    pub fn open(path: &Path, defaults: &RenderOptions) -> Result<Self> {
        let data =
            std::fs::read(path).with_context(|| format!("failed to read {}", path.display()))?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut document = Self::from_bytes(&name, data, defaults)?;
        document.path = Some(path.to_path_buf());
        Ok(document)
    }

    /// A `.cast`, an SVG made here (which brings its own look), or raw
    /// terminal output.
    pub fn from_bytes(name: &str, data: Vec<u8>, defaults: &RenderOptions) -> Result<Self> {
        let source = sniff(name, data, defaults.clone())?;
        let (header, events) = match source.kind {
            SourceKind::Cast => cast::parse(&source.data[..])?,
            SourceKind::Ansi => {
                let size = (source.options.cols() as u16, source.options.rows() as u16);
                let title = source.options.title_fallback.clone();
                let header = crate::capture::session::new_header(size.0, size.1, title);
                let output = String::from_utf8_lossy(&source.data).into_owned();
                let event = Event {
                    time: 0.0,
                    data: EventData::Output(output),
                };
                (header, vec![event])
            }
        };
        let mut options = source.options;
        let made = Made {
            dual: options.dual_themes().is_some(),
            still: options.static_.then_some(options.at),
        };
        let pair = match (options.theme_light.take(), options.theme_dark.take()) {
            (Some(light), Some(dark)) => {
                options.theme = Some(dark.clone());
                (light, dark)
            }
            _ => default_pair(options.theme()),
        };
        // Stills are a way of exporting here, not a property of the document.
        options.static_ = false;
        options.at = None;
        let state = State {
            header: Arc::new(header),
            events: Arc::new(events),
            options,
            pair,
        };
        Ok(Self {
            name: name.to_string(),
            path: None,
            kind: source.kind,
            made,
            data: Arc::new(source.data),
            opened: state.clone(),
            saved: state.clone(),
            state,
            undo: Vec::new(),
            redo: Vec::new(),
            last_change: None,
        })
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn header(&self) -> &Header {
        &self.state.header
    }

    pub fn events(&self) -> &[Event] {
        &self.state.events
    }

    pub fn options(&self) -> &RenderOptions {
        &self.state.options
    }

    /// Use a theme. In an SVG that has a light and a dark one it replaces
    /// the one it's like, or choosing it would make no difference there.
    pub fn set_theme(&mut self, theme: String) {
        let dual = self.made.dual;
        let light = crate::theme::builtin::load(&theme).is_ok_and(|t| t.is_light());
        self.change("", |state| {
            if dual && light {
                state.pair.0 = theme.clone();
            } else if dual {
                state.pair.1 = theme.clone();
            }
            state.options.theme = Some(theme);
        });
    }

    /// Whether there is a timeline to play and edit.
    pub fn has_timeline(&self) -> bool {
        self.kind == SourceKind::Cast
    }

    pub fn is_edited(&self) -> bool {
        !self.state.same(&self.saved)
    }

    /// Whether the recording itself, rather than its look, has unsaved edits.
    pub fn recording_is_edited(&self) -> bool {
        !self.state.same_recording(&self.saved)
    }

    // --- changing it -----------------------------------------------------

    /// Apply a change that undoes in one step. Changes sharing a `key` in
    /// quick succession, such as a slider being dragged, count as one.
    pub fn change(&mut self, key: &'static str, change: impl FnOnce(&mut State)) {
        let mut next = self.state.clone();
        change(&mut next);
        self.commit(key, next);
    }

    fn commit(&mut self, key: &'static str, next: State) {
        if next.same(&self.state) {
            return;
        }
        let now = Instant::now();
        let continues = !key.is_empty()
            && self
                .last_change
                .is_some_and(|(last, at)| last == key && now - at < SAME_CHANGE);
        if !continues {
            self.undo.push(self.state.clone());
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.state = next;
        self.last_change = Some((key, now));
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, previous));
        self.last_change = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.state, next));
        self.last_change = None;
        true
    }

    /// Rewrite the events, keeping them in time order.
    fn edit_events(&mut self, edit: impl FnOnce(&mut Vec<Event>)) {
        let mut events = self.state.events.to_vec();
        edit(&mut events);
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.change("", |state| state.events = Arc::new(events));
    }

    fn apply(&mut self, ops: &EditOps) -> Result<edit::EditStats> {
        let mut header = (*self.state.header).clone();
        let mut events = self.state.events.to_vec();
        let stats = edit::apply(&mut header, &mut events, ops)?;
        self.change("", |state| {
            state.header = Arc::new(header);
            state.events = Arc::new(events);
        });
        Ok(stats)
    }

    /// Mask matches with asterisks. Returns how many were found; with none
    /// the document is left as it was.
    pub fn redact(&mut self, patterns: Vec<String>) -> Result<usize> {
        let ops = EditOps {
            redact: patterns,
            ..Default::default()
        };
        let mut trial = self.state.events.to_vec();
        let mut header = (*self.state.header).clone();
        let found = edit::apply(&mut header, &mut trial, &ops)?.redactions;
        if found > 0 {
            self.change("", |state| {
                state.header = Arc::new(header);
                state.events = Arc::new(trial);
            });
        }
        Ok(found)
    }

    /// Remove a stretch of time and everything printed in it.
    pub fn cut(&mut self, from: f64, to: f64) -> Result<()> {
        self.check_range(from, to)?;
        let trim = self.trim_after_removing(from, to);
        self.apply(&EditOps {
            cuts: vec![(from, to)],
            ..Default::default()
        })?;
        self.set_trim_quietly(trim);
        Ok(())
    }

    /// Remove a stretch of time but keep what it printed, so playback jumps
    /// straight to how the screen ends up.
    pub fn skip(&mut self, from: f64, to: f64) -> Result<()> {
        self.check_range(from, to)?;
        let trim = self.trim_after_removing(from, to);
        self.edit_events(|events| {
            for event in events {
                if event.time > to {
                    event.time -= to - from;
                } else if event.time > from {
                    event.time = from;
                }
            }
        });
        self.set_trim_quietly(trim);
        Ok(())
    }

    /// Bake a longest pause into the recording.
    pub fn shorten_pauses(&mut self, longest: f64) -> Result<f64> {
        let before = crate::timeline::Retime::new(
            self.header(),
            self.events(),
            &crate::anim::AnimOptions {
                idle_time_limit: Some(longest),
                speed: 1.0,
                from: None,
                to: None,
            },
        );
        let (from, to) = (self.state.options.from, self.state.options.to);
        let stats = self.apply(&EditOps {
            max_pause: Some(longest),
            ..Default::default()
        })?;
        self.set_trim_quietly((
            from.map(|t| before.to_play(t)),
            to.map(|t| before.to_play(t)),
        ));
        Ok(stats.time_removed)
    }

    fn check_range(&self, from: f64, to: f64) -> Result<()> {
        if !(from >= 0.0 && to > from) {
            bail!("select a stretch of the timeline first");
        }
        Ok(())
    }

    fn trim_after_removing(&self, from: f64, to: f64) -> (Option<f64>, Option<f64>) {
        let moved = |t: f64| {
            if t > to { t - (to - from) } else { t.min(from) }
        };
        let options = &self.state.options;
        let (start, end) = (options.from.map(moved), options.to.map(moved));
        // A trim whose whole window went with the cut means nothing now.
        match (start, end) {
            (s, Some(e)) if e <= s.unwrap_or(0.0) => (None, None),
            both => both,
        }
    }

    /// Part of the change just made, not one of its own.
    fn set_trim_quietly(&mut self, (from, to): (Option<f64>, Option<f64>)) {
        self.state.options.from = from.filter(|t| *t > 0.0);
        self.state.options.to = to;
    }

    pub fn set_trim(&mut self, from: Option<f64>, to: Option<f64>) {
        self.change("trim", |state| {
            state.options.from = from.filter(|t| *t > 0.0);
            state.options.to = to;
        });
    }

    pub fn set_event(&mut self, index: usize, event: Event) {
        self.edit_events(|events| {
            if let Some(slot) = events.get_mut(index) {
                *slot = event;
            }
        });
    }

    pub fn insert_event(&mut self, index: usize, event: Event) {
        self.edit_events(|events| events.insert(index.min(events.len()), event));
    }

    pub fn remove_event(&mut self, index: usize) {
        self.edit_events(|events| {
            if index < events.len() {
                events.remove(index);
            }
        });
    }

    /// Swap an event with its neighbour. Order only matters between events
    /// at the same moment, so the two trade times as well as places.
    pub fn move_event(&mut self, index: usize, down: bool) -> usize {
        let other = if down {
            index + 1
        } else {
            index.wrapping_sub(1)
        };
        if index.max(other) >= self.events().len() {
            return index;
        }
        self.edit_events(|events| {
            let (a, b) = (events[index].time, events[other].time);
            events.swap(index, other);
            events[index].time = a;
            events[other].time = b;
        });
        other
    }

    pub fn add_mark(&mut self, time: f64, label: String) {
        let event = Event {
            time,
            data: EventData::Other {
                code: "m".into(),
                data: label,
            },
        };
        let index = self.events().partition_point(|e| e.time <= time);
        self.insert_event(index, event);
    }

    pub fn set_header(&mut self, key: &'static str, change: impl FnOnce(&mut Header)) {
        let mut header = (*self.state.header).clone();
        change(&mut header);
        self.change(key, |state| state.header = Arc::new(header));
    }

    /// The work of drawing a preview, for doing on another thread.
    pub fn preview(&self) -> impl FnOnce() -> Result<Preview> + Send + 'static {
        let (state, kind, data) = (self.state.clone(), self.kind, Arc::clone(&self.data));
        move || {
            let input = match kind {
                SourceKind::Cast => SourceInput::Cast {
                    header: &state.header,
                    events: &state.events,
                },
                SourceKind::Ansi => SourceInput::Ansi { bytes: &data },
            };
            pipeline::preview(&input, &state.options)
        }
    }

    // --- writing it out --------------------------------------------------

    /// The recording's own bytes: exactly as read unless it was edited.
    pub fn recording(&self) -> Result<Vec<u8>> {
        if self.state.same_recording(&self.opened) {
            return Ok(self.data.to_vec());
        }
        let mut bytes = Vec::new();
        cast::write(&mut bytes, self.header(), self.events())?;
        Ok(bytes)
    }

    /// The options a format is rendered with.
    fn options_for(&self, format: Format, at: Option<f64>) -> RenderOptions {
        let mut options = self.state.options.clone();
        match format {
            Format::Svg => {}
            Format::LightAndDark => {
                options.theme = None;
                options.theme_light = Some(self.state.pair.0.clone());
                options.theme_dark = Some(self.state.pair.1.clone());
            }
            Format::StillSvg | Format::Png if self.has_timeline() => {
                options.static_ = true;
                options.at = at.or(options.to);
            }
            Format::StillSvg | Format::Png => {}
        }
        options
    }

    /// The document as it is now, without its history, for exporting on
    /// another thread.
    pub fn for_export(&self) -> Self {
        Self {
            name: self.name.clone(),
            path: self.path.clone(),
            kind: self.kind,
            made: self.made.clone(),
            data: Arc::clone(&self.data),
            opened: self.opened.clone(),
            state: self.state.clone(),
            saved: self.saved.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            last_change: None,
        }
    }

    /// Render to a file's bytes. `at` picks the moment for a still.
    pub fn export(&self, format: Format, at: Option<f64>, scale: f32) -> Result<Vec<u8>> {
        self.render(format, self.options_for(format, at), scale)
    }

    fn render(&self, format: Format, options: RenderOptions, scale: f32) -> Result<Vec<u8>> {
        let recording = self.recording()?;
        let input = match self.kind {
            SourceKind::Cast => SourceInput::Cast {
                header: self.header(),
                events: self.events(),
            },
            SourceKind::Ansi => SourceInput::Ansi { bytes: &recording },
        };
        let svg = render_svg(&input, &options)?;
        if format == Format::Png {
            return png::from_svg(&svg, png::Size::Scale(scale));
        }
        let source = EmbeddedSource {
            kind: self.kind,
            data: recording,
            options,
        };
        Ok(embed::embed(&svg, &source).into_bytes())
    }

    /// Write back to where it came from: a `.cast` gets the recording, an
    /// SVG is rendered again with the edited recording inside.
    pub fn save(&mut self) -> Result<()> {
        let path = self
            .path
            .clone()
            .context("this has not been saved before")?;
        let bytes = if is_svg(&path) {
            let format = match self.made.dual {
                true => Format::LightAndDark,
                false => Format::Svg,
            };
            let mut options = self.options_for(format, None);
            if let Some(at) = self.made.still {
                options.static_ = true;
                options.at = at;
            }
            self.render(format, options, 1.0)?
        } else if self.has_timeline() {
            self.recording()?
        } else {
            bail!("captured output can't be edited; export an image instead");
        };
        write_atomically(&path, &bytes)?;
        self.saved = self.state.clone();
        Ok(())
    }

    /// Take on a look kept from last time, as if the file had carried it.
    pub fn restore_look(&mut self, options: RenderOptions, pair: (String, String)) {
        for state in [&mut self.opened, &mut self.state, &mut self.saved] {
            state.options = options.clone();
            state.pair = pair.clone();
        }
    }
}

pub fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// Replace a file in one step, so a failure part way leaves the old one.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path.file_name().context("not a file")?.to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)
        .and_then(|()| std::fs::rename(&temporary, path))
        .with_context(|| {
            let _ = std::fs::remove_file(&temporary);
            format!("failed to write {}", path.display())
        })
}

/// A light and a dark theme that go together, starting from the one chosen.
fn default_pair(theme: &str) -> (String, String) {
    let is_light = crate::theme::builtin::load(theme).is_ok_and(|t| t.is_light());
    let (light, dark) = match (theme, is_light) {
        ("auto", _) => ("github-light", "github-dark"),
        (light, true) => (light, "github-dark"),
        (dark, false) => ("github-light", dark),
    };
    (light.to_string(), dark.to_string())
}

/// Classify bytes: a terminal-svg SVG (which carries its own source and
/// options), an asciicast, or raw ANSI.
pub fn sniff(name: &str, data: Vec<u8>, options: RenderOptions) -> Result<EmbeddedSource> {
    let text = String::from_utf8_lossy(&data);
    let head = text.trim_start();
    if head.starts_with("<?xml") || head.starts_with("<svg") {
        return match embed::extract(&text)? {
            Some(source) => Ok(source),
            None => bail!(
                "{name} has no embedded terminal-svg source (rendered with \
                 --no-embed-source, or a foreign SVG?)"
            ),
        };
    }
    let kind = if head.starts_with('{') && cast::parse(head.as_bytes()).is_ok() {
        SourceKind::Cast
    } else {
        SourceKind::Ansi
    };
    Ok(EmbeddedSource {
        kind,
        data,
        options,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/assets/demo.cast");

    fn demo() -> Document {
        Document::open(DEMO.as_ref(), &RenderOptions::default()).unwrap()
    }

    fn output(d: &Document) -> String {
        d.events()
            .iter()
            .filter_map(|e| match &e.data {
                EventData::Output(s) => Some(s.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_untouched_recording_keeps_its_bytes() {
        let d = demo();
        assert!(!d.is_edited());
        assert_eq!(d.recording().unwrap(), std::fs::read(DEMO).unwrap());
        let svg = String::from_utf8(d.export(Format::Svg, None, 1.0).unwrap()).unwrap();
        let inside = embed::extract(&svg).unwrap().unwrap();
        assert_eq!(inside.data, std::fs::read(DEMO).unwrap());
    }

    #[test]
    fn undo_and_redo_walk_through_changes() {
        let mut d = demo();
        d.change("theme", |s| s.options.theme = Some("nord".into()));
        d.cut(1.0, 2.0).unwrap();
        assert!(d.recording_is_edited());
        d.undo();
        assert!(d.is_edited() && !d.recording_is_edited());
        d.undo();
        assert!(!d.is_edited() && !d.can_undo());
        d.redo();
        d.redo();
        assert!(!d.can_redo() && d.recording_is_edited());
        assert_eq!(d.options().theme(), "nord");
    }

    #[test]
    fn dragging_a_slider_is_one_step() {
        let mut d = demo();
        for size in 10..20 {
            d.change("font", |s| s.options.font_size = Some(size as f32));
        }
        d.change("padding", |s| s.options.padding = Some(30.0));
        d.undo();
        assert_eq!(d.options().font_size(), 19.0);
        d.undo();
        assert_eq!(d.options().font_size, None);
    }

    #[test]
    fn cut_drops_output_and_skip_keeps_it() {
        let (mut cut, mut skip) = (demo(), demo());
        let whole = output(&cut);
        let end = cut.events().last().unwrap().time;
        cut.cut(2.0, 4.0).unwrap();
        skip.skip(2.0, 4.0).unwrap();
        assert!(output(&cut).len() < whole.len());
        assert_eq!(output(&skip), whole);
        for d in [&cut, &skip] {
            assert!((d.events().last().unwrap().time - (end - 2.0)).abs() < 1e-9);
        }
        assert!(cut.cut(3.0, 3.0).is_err());
    }

    #[test]
    fn trim_follows_what_is_cut_from_under_it() {
        let mut d = demo();
        d.set_trim(Some(1.0), Some(6.0));
        d.cut(2.0, 3.0).unwrap();
        assert_eq!((d.options().from, d.options().to), (Some(1.0), Some(5.0)));
        d.undo();
        assert_eq!((d.options().from, d.options().to), (Some(1.0), Some(6.0)));
        d.cut(0.5, 6.5).unwrap();
        assert_eq!((d.options().from, d.options().to), (None, None));
    }

    #[test]
    fn redaction_reports_what_it_found() {
        let mut d = demo();
        assert_eq!(d.redact(vec!["no such text".into()]).unwrap(), 0);
        assert!(!d.can_undo(), "finding nothing changes nothing");
        assert!(d.redact(vec!["deploy".into()]).unwrap() > 0);
        assert!(!output(&d).contains("deploy"));
        assert!(d.redact(vec!["(".into()]).is_err());
    }

    #[test]
    fn events_can_be_edited_one_by_one() {
        let mut d = demo();
        let count = d.events().len();
        let extra = Event {
            time: 1.0,
            data: EventData::Output("X".into()),
        };
        d.insert_event(0, extra.clone());
        let at = d.events().iter().position(|e| *e == extra).unwrap();
        assert!(at > 0, "it goes where its time puts it");
        let after = d.move_event(at, true);
        assert_eq!(after, at + 1);
        assert_eq!(d.events()[after].data, extra.data);
        d.remove_event(after);
        assert_eq!(d.events().len(), count);
        d.add_mark(3.0, "Build".into());
        assert_eq!(
            crate::timeline::analyse(d.header(), d.events()).marks.len(),
            1
        );
    }

    #[test]
    fn a_dual_svg_opens_with_its_pair() {
        let mut d = demo();
        d.change("", |s| s.pair = ("github-light".into(), "nord".into()));
        let svg = d.export(Format::LightAndDark, None, 1.0).unwrap();
        assert!(String::from_utf8_lossy(&svg).contains("prefers-color-scheme:dark"));
        let again = Document::from_bytes("x", svg, &RenderOptions::default()).unwrap();
        assert_eq!(again.state().pair, ("github-light".into(), "nord".into()));
        assert_eq!(again.options().theme(), "nord");
        assert!(again.options().dual_themes().is_none());

        // Saving it again must not flatten it.
        let dir = std::env::temp_dir().join(format!("tsvg-dual-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.svg");
        for format in [Format::LightAndDark, Format::StillSvg] {
            std::fs::write(&path, d.export(format, Some(3.0), 1.0).unwrap()).unwrap();
            let mut s = Document::open(&path, &RenderOptions::default()).unwrap();
            s.set_theme("solarized-dark".into());
            s.save().unwrap();
            let saved = std::fs::read_to_string(&path).unwrap();
            let options = embed::extract(&saved).unwrap().unwrap().options;
            if format == Format::LightAndDark {
                let pair = Some(("github-light", "solarized-dark"));
                assert_eq!(options.dual_themes(), pair);
            } else {
                assert_eq!((options.static_, options.at), (true, Some(3.0)));
                assert!(!saved.contains("@keyframes"));
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stills_match_the_command_line() {
        let d = demo();
        let still = d.export(Format::StillSvg, Some(3.0), 1.0).unwrap();
        let still = String::from_utf8(still).unwrap();
        assert!(!still.contains("@keyframes"));
        let (header, events) = cast::read(DEMO.as_ref()).unwrap();
        let input = SourceInput::Cast {
            header: &header,
            events: &events,
        };
        let options = RenderOptions {
            static_: true,
            at: Some(3.0),
            ..Default::default()
        };
        let direct = render_svg(&input, &options).unwrap();
        let body = |s: &str| s[s.find("<style>").unwrap()..].to_string();
        assert_eq!(body(&still), body(&direct));
        assert!(
            d.export(Format::Png, None, 1.0)
                .unwrap()
                .starts_with(b"\x89PNG")
        );
    }

    #[test]
    fn saving_writes_back_what_was_opened() {
        let dir = std::env::temp_dir().join(format!("tsvg-document-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (cast_path, svg_path) = (dir.join("a.cast"), dir.join("a.svg"));
        std::fs::copy(DEMO, &cast_path).unwrap();
        let mut d = Document::open(&cast_path, &RenderOptions::default()).unwrap();
        std::fs::write(&svg_path, d.export(Format::Svg, None, 1.0).unwrap()).unwrap();
        d.cut(1.0, 2.0).unwrap();
        d.save().unwrap();
        assert!(!d.is_edited());
        assert_eq!(cast::read(&cast_path).unwrap().1.len(), d.events().len());

        let mut s = Document::open(&svg_path, &RenderOptions::default()).unwrap();
        s.change("", |s| s.options.theme = Some("nord".into()));
        s.save().unwrap();
        let again = Document::open(&svg_path, &RenderOptions::default()).unwrap();
        assert_eq!(again.options().theme(), "nord");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            2,
            "nothing left over"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
