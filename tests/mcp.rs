#![cfg(all(unix, feature = "mcp"))]

//! The MCP server as a client sees it: the real binary, spoken to in
//! JSON-RPC over its stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use terminal_svg::{cast, embed};

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    dir: PathBuf,
    next: u64,
}

impl Client {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tsvg-mcp-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Resolved, so paths match on macOS where the temp folder is a link.
        let dir = dir.canonicalize().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_terminal-svg"))
            .args(["mcp", "--library"])
            .arg(dir.join("library"))
            .current_dir(&dir)
            // Nobody's own shell setup, prompt or config.
            .env("SHELL", "/bin/sh")
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("PS1", "$ ")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = Self {
            stdin: child.stdin.take().unwrap(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            child,
            dir,
            next: 0,
        };
        let hello = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"},
            }),
        );
        assert_eq!(hello["serverInfo"]["name"], "terminal-svg");
        assert!(hello["instructions"].as_str().unwrap().contains("dracula"));
        client.write(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn write(&mut self, message: Value) {
        writeln!(self.stdin, "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert_ne!(
                self.stdout.read_line(&mut line).unwrap(),
                0,
                "server hung up"
            );
            let message: Value = serde_json::from_str(&line).expect("stdout is only JSON-RPC");
            if message["id"] == id {
                assert!(message["error"].is_null(), "{message}");
                return message["result"].clone();
            }
        }
    }

    fn raw_call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": arguments}))
    }

    /// Call a tool that should work; returns its text.
    fn call(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.raw_call(tool, arguments);
        assert_ne!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    /// Call a tool that should refuse; returns why.
    fn refused(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.raw_call(tool, arguments);
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    fn library(&self, file: &str) -> PathBuf {
        self.dir.join("library").join(file)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn session_id(text: &str) -> String {
    let line = text.lines().find_map(|l| l.strip_prefix("session: "));
    line.expect("a session ID").to_string()
}

fn svg(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn records_an_interactive_program_then_restyles_it() {
    let mut c = Client::new("flow");
    std::fs::write(
        c.dir.join("setup.sh"),
        "printf 'Project name? '; read name; sleep 0.3; printf '\\033[32mCreated %s\\033[0m\\n' \"$name\"\n",
    )
    .unwrap();

    let id = session_id(&c.call(
        "record_start",
        json!({"name": "demo", "cols": 60, "rows": 12}),
    ));
    let screen = c.call(
        "record_input",
        json!({"session": id, "text": "sh setup.sh", "keys": ["Enter"], "wait_for": "Project name?"}),
    );
    assert!(screen.contains("\"Project name?\" appeared"), "{screen}");
    // "Created" isn't in what's typed, but "astro" is: the echo must not
    // count as the answer.
    let screen = c.call(
        "record_input",
        json!({"session": id, "text": "astro", "keys": ["Enter"], "wait_for": "astro"}),
    );
    assert!(screen.contains("Created astro"), "{screen}");
    assert!(
        c.call("list_recordings", json!({}))
            .contains("recording now")
    );
    assert!(
        c.call("record_stop", json!({"session": id}))
            .contains("\"demo\"")
    );
    assert!(
        c.refused("record_input", json!({"session": id}))
            .contains("no open session")
    );

    let (header, events) = cast::read(&c.library("demo.cast")).unwrap();
    assert_eq!((header.width, header.height), (60, 12));
    assert!(events.len() > 10, "typing is recorded key by key");

    let result = c.raw_call("render", json!({"recording": "demo"}));
    let kinds: Vec<_> = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["text", "image"], "a preview comes back");
    assert_eq!(result["content"][1]["mimeType"], "image/png");
    let first = svg(&c.library("demo.svg"));
    assert!(first.contains("@keyframes"));

    // Restyle from the SVG itself: its recording is inside.
    let from = c.library("demo.svg");
    c.call(
        "render",
        json!({"recording": from, "style": {"theme": "nord", "chrome": "windows", "static": true}}),
    );
    let second = svg(&from);
    assert_ne!(first, second);
    assert!(!second.contains("@keyframes"));
    let data = |s: &str| embed::extract(s).unwrap().unwrap().data;
    assert_eq!(data(&first), data(&second), "the recording is untouched");
}

#[test]
fn captures_a_command() {
    let mut c = Client::new("capture");
    let text = c.call(
        "capture",
        json!({"command": "printf '\\033[31mred\\033[0m\\n'; exit 3"}),
    );
    assert!(text.contains("exit code 3"), "{text}");
    assert!(text.contains("a still SVG"), "{text}");

    // The same command again doesn't replace the first picture.
    c.call("capture", json!({"command": "echo hi"}));
    c.call("capture", json!({"command": "echo hi"}));
    assert!(c.library("echo-hi.svg").exists() && c.library("echo-hi-2.svg").exists());

    assert!(
        c.refused("capture", json!({"command": "true"}))
            .contains("printed nothing")
    );
    assert!(
        !c.library("true.svg").exists(),
        "no empty file is left behind"
    );
    let slow = c.call(
        "capture",
        json!({"command": "echo a; sleep 20", "timeout_seconds": 1}),
    );
    assert!(slow.contains("stopped at its timeout"), "{slow}");
}

#[test]
fn other_peoples_files_are_safe() {
    let mut c = Client::new("overwrite");
    let logo = c.dir.join("logo.svg");
    std::fs::write(&logo, "<svg>mine</svg>").unwrap();
    let shot = |output: &Path, overwrite: bool| json!({"command": "echo hi", "output": output, "overwrite": overwrite});
    assert!(
        c.refused("capture", shot(&logo, false))
            .contains("already exists")
    );
    assert_eq!(svg(&logo), "<svg>mine</svg>");
    c.call("capture", shot(&logo, true));

    // Its own files it may redo, PNGs included.
    let png = c.dir.join("shot.png");
    c.call("capture", shot(&png, false));
    c.call("capture", shot(&png, false));
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));

    assert!(
        c.refused("capture", shot(&c.dir.join("notes.txt"), true))
            .contains(".svg or .png")
    );
    assert!(
        c.refused("capture", shot(&c.dir.join("no/such/a.svg"), true))
            .contains("not exist")
    );
}

#[test]
fn secrets_are_reported_and_can_be_masked() {
    let mut c = Client::new("secrets");
    // Assembled at run time so secret scanners don't flag this file.
    let token = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
    std::fs::write(c.dir.join("env"), &token).unwrap();
    let start = c.call(
        "record_start",
        json!({"name": "leak", "command": "cat env; echo; echo ok"}),
    );
    let stop = c.call("record_stop", json!({"session": session_id(&start)}));
    assert!(
        stop.contains("GitHub token") && stop.contains("redact_secrets"),
        "{stop}"
    );
    assert!(
        !stop.contains(&token),
        "the warning must not repeat the secret"
    );

    let edited = c.call("edit", json!({"recording": "leak", "redact_secrets": true}));
    assert!(
        edited.contains("leak-edited") && !edited.contains("WARNING"),
        "{edited}"
    );
    let read = |name: &str| std::fs::read_to_string(c.library(name)).unwrap();
    assert!(read("leak.cast").contains(&token), "the original is kept");
    assert!(!read("leak-edited.cast").contains(&token));
}

#[test]
fn the_app_can_watch_and_stop_a_recording() {
    use terminal_svg::live::{self, Step};
    let mut c = Client::new("watch");
    let id = session_id(&c.call("record_start", json!({"name": "demo"})));
    let path = c.library("demo.cast");
    c.call(
        "record_input",
        json!({"session": id, "text": "echo hi", "keys": ["Enter"], "wait_for": "hi"}),
    );
    let (info, steps) = live::watch(&path).unwrap();
    assert_eq!((info.pid, info.cols), (c.child.id(), 80));
    assert_eq!(steps[0], Step::Typed("echo hi".into()));
    assert_eq!(steps[3], Step::Saw("hi".into()));

    live::request_stop(&path).unwrap();
    let began = Instant::now();
    while live::watch(&path).is_some() {
        assert!(began.elapsed() < Duration::from_secs(5), "stop was ignored");
        std::thread::sleep(Duration::from_millis(50));
    }
    let why = c.refused("record_input", json!({"session": id, "text": "more"}));
    assert!(why.contains("user stopped"), "{why}");
    assert!(
        c.call("record_stop", json!({"session": id}))
            .contains("Saved")
    );
    assert!(!c.library(".demo.live").exists() && !c.library(".demo.stop").exists());
}

#[test]
fn mistakes_come_back_as_advice() {
    let mut c = Client::new("mistakes");
    assert!(
        c.refused("render", json!({"recording": "nope"}))
            .contains("no recording named")
    );
    let bad = json!({"command": "echo hi", "style": {"chrome": "beos"}});
    assert!(c.refused("capture", bad).contains("macos"));
    let id = session_id(&c.call("record_start", json!({})));
    let bad = json!({"session": id, "text": "typed?", "keys": ["Hyper+Q"]});
    assert!(c.refused("record_input", bad).contains("PageDown"));
    let screen = c.call("record_input", json!({"session": id}));
    assert!(
        !screen.contains("typed?"),
        "a bad key must stop the text too"
    );
    let gone = c.call("record_stop", json!({"session": id, "discard": true}));
    assert!(gone.contains("Discarded"));
    assert!(
        c.call("list_recordings", json!({}))
            .contains("No recordings yet")
    );
}

#[test]
fn being_stopped_saves_the_recording_and_ends_its_program() {
    for signal in ["-INT", "-TERM", "hang up"] {
        let mut c = Client::new(&format!("stop{signal}").replace(' ', ""));
        let command = "echo pid=$$; exec sleep 47.13";
        let start = c.call("record_start", json!({"name": "cut", "command": command}));
        let pid = start.rsplit("pid=").next().unwrap().trim().to_string();

        let began = Instant::now();
        if signal == "hang up" {
            // Closing stdin is how a client says goodbye.
            c.stdin = Command::new("cat")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
                .stdin
                .take()
                .unwrap();
        } else {
            let server = c.child.id().to_string();
            Command::new("/bin/kill")
                .args([signal, &server])
                .status()
                .unwrap();
        }
        c.child.wait().unwrap();
        assert!(
            began.elapsed() < Duration::from_millis(1500),
            "{signal}: slow to stop"
        );

        let alive = Command::new("/bin/kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!alive.success(), "{signal}: the program is still running");
        let (_, events) = cast::read(&c.library("cut.cast")).unwrap();
        assert!(!events.is_empty(), "{signal}: the recording is on disk");
    }
}
