//! `terminal-svg mcp`: recording and rendering for AI assistants, over the
//! Model Context Protocol on stdin and stdout.
//!
//! This file is the protocol side: tool names, parameters and
//! descriptions. The work happens in `recorder` (live sessions) and
//! `studio` (everything done to a finished recording).

mod recorder;
mod studio;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde::Deserialize;

use crate::library::Library;
use crate::options::RenderOptions;
use crate::theme;
use recorder::Recorder;
use studio::{Studio, Style};

/// What a tool hands back: text for the model, and sometimes a picture.
struct Reply {
    text: String,
    png: Option<Vec<u8>>,
}

impl From<String> for Reply {
    fn from(text: String) -> Self {
        Self { text, png: None }
    }
}

#[derive(Clone)]
struct Server {
    recorder: Arc<Recorder>,
    studio: Arc<Studio>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CaptureParams {
    /// Shell command to run once, e.g. "cargo test --color always"
    command: String,
    /// Where to write the image; .svg or .png. Defaults to an SVG in the
    /// recordings folder
    output: Option<String>,
    /// Directory to run in. Defaults to the server's own
    cwd: Option<String>,
    /// Terminal width in columns (default 80)
    cols: Option<u16>,
    /// Terminal height in rows (default 24). The image is as tall as the
    /// output, whatever this is
    rows: Option<u16>,
    /// Stop the command after this long and use what it printed (default
    /// 30, at most 100)
    timeout_seconds: Option<u64>,
    /// Allow replacing an existing file that terminal-svg didn't write
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    style: Style,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordStartParams {
    /// Short name for the recording, e.g. "readme-quickstart"
    name: Option<String>,
    /// Shell command to record on its own. Leave out to record the user's
    /// shell and type into it with record_input
    command: Option<String>,
    /// Directory to start in. Defaults to the server's own
    cwd: Option<String>,
    /// Terminal width in columns (default 80). 60 to 90 reads well in a README
    cols: Option<u16>,
    /// Terminal height in rows (default 24). An animation is always this
    /// tall, so pick a height the output roughly fills
    rows: Option<u16>,
    /// End the session after this long whatever happens (default 600, at
    /// most 3600)
    time_limit_seconds: Option<u64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordInputParams {
    /// The session ID from record_start
    session: String,
    /// Text to type. It is not submitted: add "Enter" to keys for that
    text: Option<String>,
    /// Keys to press after the text, in order: Enter, Tab, Escape, Space,
    /// Backspace, Up, Down, Left, Right, Home, End, PageUp, PageDown,
    /// F1-F12, Ctrl+C, Alt+B, or any single character
    #[serde(default)]
    keys: Vec<String>,
    /// Text that shows the program is ready for what comes next. The call
    /// returns when it newly appears. Without it, the call returns once the
    /// output has been quiet for half a second
    wait_for: Option<String>,
    /// Longest to wait (default 30, at most 100). Running out is not an
    /// error: the session carries on
    timeout_seconds: Option<u64>,
    /// Paste the text at once instead of typing it at a human pace
    #[serde(default)]
    instant: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecordStopParams {
    /// The session ID from record_start
    session: String,
    /// Delete the recording instead of keeping it
    #[serde(default)]
    discard: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditParams {
    /// Recording name, or a path to a .cast file or an SVG made from one
    recording: String,
    /// Mask everything that looks like a credential
    #[serde(default)]
    redact_secrets: bool,
    /// Regular expressions to mask with asterisks
    #[serde(default)]
    redact: Vec<String>,
    /// Stretches of time to remove, in seconds on the original's timeline
    #[serde(default)]
    cut: Vec<CutRange>,
    /// Shorten every pause longer than this many seconds
    max_pause: Option<f64>,
    /// Name for the edited copy (default: the original's plus "-edited")
    name: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct CutRange {
    from: f64,
    to: f64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderParams {
    /// Recording name, or a path to a .cast file or an SVG made by
    /// terminal-svg (which keeps its look except where style changes it)
    recording: String,
    /// Where to write the image. .svg is animated unless style says
    /// otherwise; .png is a still. Defaults to an SVG beside the recording
    output: Option<String>,
    /// Allow replacing an existing file that terminal-svg didn't write
    #[serde(default)]
    overwrite: bool,
    /// Which moment of an animation the returned preview shows, in seconds
    /// into the recording (default: the end)
    preview_at: Option<f64>,
    #[serde(default)]
    style: Style,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListParams {
    /// Most recordings to list (default 20)
    limit: Option<usize>,
}

#[tool_router]
impl Server {
    /// Run one command and save a picture of its output. Use this for a
    /// still screenshot of something that finishes by itself; use
    /// record_start for anything interactive or animated. Returns a preview.
    #[tool(annotations(title = "Capture a command"))]
    async fn capture(&self, Parameters(p): Parameters<CaptureParams>) -> CallToolResult {
        let studio = Arc::clone(&self.studio);
        blocking(move || studio.capture(p)).await
    }

    /// Open a terminal and start recording it. Returns a session ID for
    /// record_input and record_stop, and the screen as text.
    #[tool(annotations(title = "Start recording"))]
    async fn record_start(&self, Parameters(p): Parameters<RecordStartParams>) -> CallToolResult {
        let recorder = Arc::clone(&self.recorder);
        blocking(move || recorder.start(p)).await
    }

    /// Type into a recording, wait for the result, and return the screen as
    /// text. Everything shown is recorded, so never type a password or
    /// token. Call it with only wait_for to wait without typing.
    #[tool(annotations(title = "Type into the recording"))]
    async fn record_input(&self, Parameters(p): Parameters<RecordInputParams>) -> CallToolResult {
        let recorder = Arc::clone(&self.recorder);
        blocking(move || recorder.input(p)).await
    }

    /// Finish a recording and save it. Then call render to make the image.
    #[tool(annotations(title = "Stop recording"))]
    async fn record_stop(&self, Parameters(p): Parameters<RecordStopParams>) -> CallToolResult {
        let recorder = Arc::clone(&self.recorder);
        blocking(move || recorder.stop(p)).await
    }

    /// Clean up a recording without recording it again: mask secrets, cut
    /// stretches of time, shorten pauses. Writes a copy; the original stays.
    #[tool(annotations(title = "Edit a recording", destructive_hint = false))]
    async fn edit(&self, Parameters(p): Parameters<EditParams>) -> CallToolResult {
        let studio = Arc::clone(&self.studio);
        blocking(move || studio.edit(p)).await
    }

    /// Turn a recording into an animated SVG, a still SVG or a PNG, and
    /// return a preview to check. Call it again with other style options
    /// until it looks right.
    #[tool(annotations(title = "Render an image"))]
    async fn render(&self, Parameters(p): Parameters<RenderParams>) -> CallToolResult {
        let studio = Arc::clone(&self.studio);
        blocking(move || studio.render(p)).await
    }

    /// List saved recordings, newest first.
    #[tool(annotations(title = "List recordings", read_only_hint = true))]
    async fn list_recordings(&self, Parameters(p): Parameters<ListParams>) -> CallToolResult {
        let (studio, live) = (Arc::clone(&self.studio), self.recorder.live());
        blocking(move || studio.list(p, &live)).await
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let themes: Vec<_> = theme::builtin::names().collect();
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("terminal-svg", env!("CARGO_PKG_VERSION"))
                    .with_title("terminal-svg"),
            )
            .with_instructions(format!(
                "Records terminal sessions and turns them into SVG or PNG images for READMEs, \
                 docs and slides.\n\n\
                 For a still image of one command, call capture. For a demo: record_start, then \
                 record_input for each step (give wait_for whenever a step takes time), then \
                 record_stop, then render. Look at the preview render returns (preview_at shows \
                 an earlier moment) and adjust the style if needed.\n\n\
                 Commands run for real, as the user, on their machine. The finished SVG contains \
                 the whole recording, so act on any warning about secrets before sharing one.\n\n\
                 Themes: {}, or a path to a theme .toml.",
                themes.join(", ")
            ))
    }
}

/// Tools wait on programs and draw pictures, so they run off the thread
/// that talks to the client. Failures go back as tool errors the model can
/// read and act on.
async fn blocking<R, F>(work: F) -> CallToolResult
where
    R: Into<Reply>,
    F: FnOnce() -> Result<R> + Send + 'static,
{
    let done = tokio::task::spawn_blocking(move || work().map(Into::into)).await;
    match done.unwrap_or_else(|e| Err(anyhow::anyhow!("the tool stopped unexpectedly: {e}"))) {
        Ok(Reply { text, png }) => {
            let mut content = vec![ContentBlock::text(text)];
            if let Some(png) = png {
                use base64::Engine;
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                content.push(ContentBlock::image(data, "image/png"));
            }
            CallToolResult::success(content)
        }
        Err(e) => CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]),
    }
}

/// Serve until the client hangs up or asks us to stop. `defaults` are the
/// user's own from the config file; each call's style goes on top.
pub fn serve(library: PathBuf, defaults: RenderOptions) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let recorder = Arc::new(Recorder::new(Library::new(library.clone()), &defaults)?);
    let server = Server {
        recorder: Arc::clone(&recorder),
        studio: Arc::new(Studio::new(Library::new(library), defaults)),
    };
    let served = runtime.block_on(async {
        let stopped = stop_signal();
        let service = async {
            server
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
            anyhow::Ok(())
        };
        tokio::select! {
            done = service => done,
            _ = stopped => Ok(()),
        }
    });
    // Clients allow about half a second here, so close every session at
    // once and don't wait for tool calls still in progress.
    recorder.stop_all();
    runtime.shutdown_background();
    served
}

#[cfg(unix)]
async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut int), Ok(mut term)) = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
    ) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = int.recv() => {}
        _ = term.recv() => {}
    }
}

#[cfg(not(unix))]
async fn stop_signal() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
