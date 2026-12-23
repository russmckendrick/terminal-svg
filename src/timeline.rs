//! What a recording looks like as a timeline: how recorded time maps to
//! played time, which stretches are commands, and where nothing happens.

use crate::anim::{AnimOptions, DEFAULT_IDLE_LIMIT, TRAILING_PAUSE};
use crate::cast::{Event, EventData, Header};
use crate::edit::VisibleText;
use crate::term::Interpreter;

/// A silence at least this long is a pause worth showing.
pub const PAUSE: f64 = 0.5;
/// Longest command label kept.
const MAX_LABEL: usize = 200;

/// Recorded seconds to played seconds and back, with pauses capped, speed
/// applied and the trim window taken off — the same arithmetic as
/// `anim::build_frames`.
#[derive(Debug, Clone)]
pub struct Retime {
    /// (recorded, played), ascending; the first is where playback starts.
    points: Vec<(f64, f64)>,
    limit: f64,
    speed: f64,
}

impl Retime {
    pub fn new(header: &Header, events: &[Event], opts: &AnimOptions) -> Self {
        let limit = opts
            .idle_time_limit
            .or(header.idle_time_limit)
            .unwrap_or(DEFAULT_IDLE_LIMIT)
            .max(0.0);
        let speed = if opts.speed > 0.0 { opts.speed } else { 1.0 };
        let from = opts.from.unwrap_or(0.0).max(0.0);
        let to = opts.to.unwrap_or(f64::INFINITY);

        let mut points = vec![(from, 0.0)];
        for event in events {
            if matches!(event.data, EventData::Other { .. }) || event.time < from {
                continue;
            }
            if event.time > to {
                break;
            }
            let (raw, played) = points[points.len() - 1];
            let time = event.time.max(raw);
            points.push((time, played + (time - raw).min(limit) / speed));
        }
        Self {
            points,
            limit,
            speed,
        }
    }

    pub fn to_play(&self, recorded: f64) -> f64 {
        let after = self.points.partition_point(|p| p.0 <= recorded);
        if after == 0 {
            return 0.0;
        }
        let (raw, played) = self.points[after - 1];
        // Past the last event only the closing hold is left.
        let room = match self.points.get(after) {
            Some(_) => self.limit / self.speed,
            None => TRAILING_PAUSE,
        };
        played + ((recorded - raw) / self.speed).min(room)
    }

    pub fn to_recorded(&self, played: f64) -> f64 {
        let after = self.points.partition_point(|p| p.1 <= played).max(1);
        let (raw, at) = self.points[after - 1];
        let time = raw + (played - at).max(0.0) * self.speed;
        self.points.get(after).map_or(time, |next| time.min(next.0))
    }

    /// When the last event plays; the closing hold follows it.
    pub fn end(&self) -> f64 {
        self.points[self.points.len() - 1].1
    }

    pub fn duration(&self) -> f64 {
        self.end() + TRAILING_PAUSE
    }
}

/// A stretch of recorded time.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
    /// What was typed. None for the output between commands.
    pub command: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Timeline {
    pub spans: Vec<Span>,
    /// Silences of at least `PAUSE`, as (from, to).
    pub pauses: Vec<(f64, f64)>,
    /// Marks set while recording, as (time, label).
    pub marks: Vec<(f64, String)>,
    /// How much each output event printed, as (time, characters).
    pub activity: Vec<(f64, usize)>,
    /// Time of the last thing that happened.
    pub end: f64,
}

impl Timeline {
    /// What a click at this moment means: a command with everything it
    /// printed, up to where the next one is typed, or just the output.
    pub fn stretch_at(&self, time: f64) -> Option<(f64, f64)> {
        let i = self.spans.iter().rposition(|s| s.from <= time)?;
        let span = &self.spans[i];
        if span.command.is_none() {
            return Some((span.from, span.to));
        }
        let next = self.spans[i + 1..].iter().find(|s| s.command.is_some());
        Some((span.from, next.map_or(self.end, |s| s.from)))
    }
}

pub fn analyse(header: &Header, events: &[Event]) -> Timeline {
    let mut out = Timeline::default();
    let mut previous = 0.0;
    for event in events {
        match &event.data {
            EventData::Other { code, data } if code == "m" => {
                out.marks.push((event.time, data.clone()));
                continue;
            }
            EventData::Other { .. } => continue,
            EventData::Output(_) => {
                let shown = VisibleText::collect(std::slice::from_ref(event), |_| true);
                out.activity.push((event.time, shown.text.chars().count()));
            }
            EventData::Resize { .. } => {}
        }
        if event.time - previous >= PAUSE {
            out.pauses.push((previous, event.time));
        }
        previous = event.time;
    }
    out.end = previous;
    out.spans = spans(header, events, previous);
    out
}

/// Someone typing moves the cursor along one row a character at a time;
/// pressing Return ends the command.
struct Typing {
    from: f64,
    start: (usize, usize),
    keys: usize,
    text: String,
}

fn spans(header: &Header, events: &[Event], end: f64) -> Vec<Span> {
    let mut commands: Vec<Span> = Vec::new();
    let mut term = Interpreter::new(header.width, header.height);
    let mut typing: Option<Typing> = None;
    let mut now = 0.0;
    for event in events {
        let previous = std::mem::replace(&mut now, event.time);
        let data = match &event.data {
            EventData::Output(data) => data,
            EventData::Resize { cols, rows } => {
                term.resize(*cols, *rows);
                continue;
            }
            EventData::Other { .. } => continue,
        };
        // The Return's own echo may carry the command's first output, so
        // what was typed is read before feeding it.
        if data.contains('\n') {
            if let Some(typed) = typing.take()
                && typed.keys >= 2
                && typed.text.chars().any(char::is_alphanumeric)
            {
                commands.push(Span {
                    from: typed.from,
                    to: event.time,
                    command: Some(typed.text.chars().take(MAX_LABEL).collect()),
                });
            }
            term.feed(data);
            continue;
        }
        let before = term.cursor_position();
        term.feed(data);
        let after = term.cursor_position();
        let step = after.0.abs_diff(before.0);
        // Two columns at once is a wide character, or two quick keys once
        // typing is under way; on its own it's more likely a short prompt.
        let wide = step == 2 && term.row_text(after.1, before.0, after.0).chars().count() == 1;
        let keystroke = step == 1 || wide || (step == 2 && typing.is_some());
        if after.1 != before.1 || !keystroke {
            continue;
        }
        let typed = typing.get_or_insert_with(|| Typing {
            // Just before the first key, so cutting from here takes it too
            // and leaves the prompt.
            from: event.time - ((event.time - previous) / 2.0).clamp(0.0, 0.1),
            start: before,
            keys: 0,
            text: String::new(),
        });
        if typed.start.1 != after.1 || after.0 < typed.start.0 {
            // Another row, or back past where it began: something else.
            typing = None;
            continue;
        }
        typed.keys += 1;
        typed.text = term.row_text(after.1, typed.start.0, after.0);
    }

    // Fill the gaps between commands with the output they led to.
    let mut all = Vec::new();
    let mut at = 0.0;
    for command in commands {
        if command.from - at >= PAUSE {
            all.push(Span {
                from: at,
                to: command.from,
                command: None,
            });
        }
        at = command.to;
        all.push(command);
    }
    if end > at || all.is_empty() {
        all.push(Span {
            from: at,
            to: end,
            command: None,
        });
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build_frames;

    fn header() -> Header {
        crate::capture::session::new_header(40, 5, None)
    }

    fn out(time: f64, data: &str) -> Event {
        Event {
            time,
            data: EventData::Output(data.into()),
        }
    }

    fn opts(from: Option<f64>, to: Option<f64>, speed: f64) -> AnimOptions {
        AnimOptions {
            idle_time_limit: None,
            speed,
            from,
            to,
        }
    }

    #[test]
    fn mapping_agrees_with_the_frames_that_are_drawn() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/assets/demo.cast");
        let (header, events) = crate::cast::read(path.as_ref()).unwrap();
        for o in [
            opts(None, None, 1.0),
            opts(None, None, 2.5),
            opts(Some(1.0), Some(5.0), 1.0),
        ] {
            let anim = build_frames(&header, &events, &o);
            let map = Retime::new(&header, &events, &o);
            assert!((anim.duration - map.duration()).abs() < 1e-9);
            for frame in &anim.frames {
                let there = map.to_recorded(frame.time);
                assert!(
                    (map.to_play(there) - frame.time).abs() < 1e-9,
                    "frame at {} came back as {}",
                    frame.time,
                    map.to_play(there)
                );
            }
        }
    }

    #[test]
    fn long_pauses_are_capped_both_ways() {
        let events = [out(1.0, "a"), out(11.0, "b")];
        let map = Retime::new(&header(), &events, &opts(None, None, 1.0));
        assert_eq!(map.to_play(11.0), 3.0);
        // Inside the pause time runs normally, then jumps.
        assert_eq!(map.to_play(2.0), 2.0);
        assert_eq!(map.to_play(9.0), 3.0);
        assert_eq!(map.to_recorded(2.0), 2.0);
        assert_eq!(map.to_recorded(3.0), 11.0);
        assert_eq!(map.duration(), 4.5);
    }

    #[test]
    fn typed_commands_are_found_and_labelled() {
        let mut events = vec![out(0.1, "$ ")];
        for (i, c) in "ls -la".chars().enumerate() {
            events.push(out(1.0 + i as f64 * 0.1, &c.to_string()));
        }
        events.push(out(2.0, "\r\ntotal 8\r\nCargo.toml\r\n$ "));
        // A correction: "gix", backspace, "t".
        for (i, s) in ["g", "i", "x", "\x08 \x08", "t"].iter().enumerate() {
            events.push(out(4.0 + i as f64 * 0.1, s));
        }
        events.push(out(5.0, "\r\n"));

        let t = analyse(&header(), &events);
        let commands: Vec<_> = t.spans.iter().filter_map(|s| s.command.clone()).collect();
        assert_eq!(commands, ["ls -la", "git"]);
        assert_eq!((t.spans[1].from, t.spans[1].to), (0.9, 2.0));
        assert_eq!(t.spans[2].command, None, "its output follows");
        assert_eq!(t.end, 5.0);
    }

    #[test]
    fn cutting_a_clicked_command_leaves_a_clean_prompt() {
        let mut events = vec![out(0.1, "$ ")];
        let mut type_at = |from: f64, text: &str, printed: &str| {
            for (i, c) in text.chars().enumerate() {
                events.push(out(from + i as f64 * 0.1, &c.to_string()));
            }
            events.push(out(from + 1.0, "\r\n"));
            events.push(out(from + 1.2, printed));
        };
        type_at(1.0, "first", "one\r\n$ ");
        type_at(4.0, "wrong", "two\r\n$ ");
        type_at(7.0, "last", "three\r\n$ ");
        let (mut header, t) = (header(), analyse(&header(), &events));
        let cuts = vec![t.stretch_at(4.2).unwrap()];
        let ops = crate::edit::EditOps {
            cuts,
            ..Default::default()
        };
        crate::edit::apply(&mut header, &mut events, &ops).unwrap();
        let mut term = Interpreter::new(40, 10);
        for event in &events {
            if let EventData::Output(data) = &event.data {
                term.feed(data);
            }
        }
        assert_eq!(term.screen_text(), "$ first\none\n$ last\nthree\n$");
        assert_eq!(t.stretch_at(8.0).unwrap().1, t.end);
    }

    #[test]
    fn progress_is_not_mistaken_for_typing() {
        let mut events = vec![out(0.0, "Working ")];
        for i in 0..20 {
            events.push(out(0.1 * i as f64, "."));
        }
        events.push(out(3.0, "\r\n"));
        for i in 0..20 {
            events.push(out(3.0 + 0.1 * i as f64, &format!("\r\x1b[K{i}%")));
        }
        events.push(out(6.0, "\r\n"));
        let t = analyse(&header(), &events);
        assert!(t.spans.iter().all(|s| s.command.is_none()), "{:?}", t.spans);
    }

    #[test]
    fn pauses_and_marks_are_listed() {
        let mark = Event {
            time: 1.2,
            data: EventData::Other {
                code: "m".into(),
                data: "Build".into(),
            },
        };
        let events = [out(0.1, "a"), out(1.0, "b"), mark, out(1.3, "c")];
        let t = analyse(&header(), &events);
        assert_eq!(t.pauses, [(0.1, 1.0)]);
        assert_eq!(t.marks, [(1.2, "Build".to_string())]);
        assert_eq!(t.activity.len(), 3);
    }
}
