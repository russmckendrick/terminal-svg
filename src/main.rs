use anyhow::{Context, Result, bail};
use clap::{CommandFactory, FromArgMatches};

use terminal_svg::cli::{Cli, Sub};
use terminal_svg::embed::{EmbeddedSource, SourceKind};
use terminal_svg::options::RenderOptions;
use terminal_svg::pipeline::{SourceInput, render_svg};
use terminal_svg::{capture, cast, config, embed, png, theme};

fn main() -> Result<()> {
    #[cfg(all(feature = "app", target_os = "macos"))]
    if opened_from_finder() {
        // A broken config file must not stop the app from opening.
        let config = config::load(None).unwrap_or_else(|e| {
            eprintln!("terminal-svg: ignoring the config file: {e:#}");
            Default::default()
        });
        let args = terminal_svg::cli::AppArgs {
            input: None,
            library: None,
            data: None,
        };
        return start_app(args, &config, None);
    }

    let matches = Cli::command().get_matches();
    let mut cli = Cli::from_arg_matches(&matches)?;

    if let Some(shell) = cli.completions {
        clap_complete::generate(
            shell,
            &mut Cli::command(),
            "terminal-svg",
            &mut std::io::stdout(),
        );
        return Ok(());
    }
    if cli.man {
        clap_mangen::Man::new(Cli::command()).render(&mut std::io::stdout())?;
        return Ok(());
    }

    let file_config = config::load(cli.config.as_deref())?;
    config::apply(&mut cli, &matches, &file_config)?;

    if let Some(sub) = cli.sub.take() {
        return match sub {
            Sub::Rec(rec) => run_rec(&rec),
            Sub::Extract(args) => run_extract(&args),
            Sub::Edit(args) => run_edit(&args),
            #[cfg(all(feature = "app", target_os = "macos"))]
            Sub::App(args) => run_app(args, &file_config, cli.config),
            #[cfg(feature = "editor")]
            Sub::Editor(mut args) => run_editor(&mut args, &matches),
            #[cfg(feature = "mcp")]
            Sub::Mcp(args) => run_mcp(args, &file_config),
        };
    }

    if cli.list_themes {
        for name in theme::builtin::names() {
            println!("{name}");
        }
        return Ok(());
    }

    // A terminal-svg SVG is its own source: recover the embedded
    // recording and re-render it, letting flags override the options it
    // was rendered with.
    if let Some(path) = cli
        .input
        .clone()
        .filter(|p| embed::looks_like_terminal_svg(p))
    {
        let svg_text = std::fs::read_to_string(&path)?;
        let source = embed::extract(&svg_text)?
            .with_context(|| format!("{} has no embedded terminal-svg source", path.display()))?;
        config::apply_embedded(&mut cli, &matches, &source.options)?;
        return match source.kind {
            SourceKind::Cast => {
                let (header, events) = cast::parse(&source.data[..])?;
                // apply_embedded merged any embedded grid override into
                // cli.cols/rows (CLI flags winning), so a re-render keeps
                // the original document's size unless flags say otherwise.
                let cols = (explicit_flag(&matches, "cols") || source.options.cols.is_some())
                    .then_some(cli.cols);
                let rows = (explicit_flag(&matches, "rows") || source.options.rows.is_some())
                    .then_some(cli.rows);
                render_cast_input(&cli, header, events, source.data, cols, rows)
            }
            SourceKind::Ansi => {
                let title_fallback = source.options.title_fallback.clone();
                render_ansi_input(&cli, source.data, title_fallback)
            }
        };
    }

    if let Some(path) = cli.input.as_deref().filter(|p| cast::looks_like_cast(p)) {
        let bytes = std::fs::read(path)?;
        let (header, events) = cast::parse(&bytes[..])?;
        // --cols/--rows default to 80x24 for captures; for a cast they
        // only override the recording's grid when passed explicitly.
        let cols = explicit_flag(&matches, "cols").then_some(cli.cols);
        let rows = explicit_flag(&matches, "rows").then_some(cli.rows);
        return render_cast_input(&cli, header, events, bytes, cols, rows);
    }

    let source = if !cli.command.is_empty() {
        capture::Source::Command(cli.command.clone())
    } else if let Some(path) = &cli.input {
        capture::Source::File(path.clone())
    } else {
        capture::Source::Stdin
    };
    let captured = capture::capture(source, cli.cols as u16, cli.rows as u16, cli.timeout)?;
    render_ansi_input(&cli, captured.bytes, captured.title)
}

/// Whether a flag was passed on the command line (vs defaulted).
fn explicit_flag(matches: &clap::ArgMatches, id: &str) -> bool {
    matches.value_source(id) == Some(clap::parser::ValueSource::CommandLine)
}

/// Render a parsed cast and write the SVG, embedding the cast file bytes.
/// `cols`/`rows` override the recording's grid when set, and embed in the
/// output metadata so a re-render preserves them.
fn render_cast_input(
    cli: &Cli,
    header: cast::Header,
    events: Vec<cast::Event>,
    cast_bytes: Vec<u8>,
    cols: Option<usize>,
    rows: Option<usize>,
) -> Result<()> {
    let mut opts = cli.style.to_options(&cli.anim);
    opts.cols = cols;
    opts.rows = rows;
    let input = SourceInput::Cast {
        header: &header,
        events: &events,
    };
    write_output(&cli.style, &input, opts, &cast_bytes)
}

/// Render captured/recovered ANSI bytes and write the SVG, embedding them.
fn render_ansi_input(cli: &Cli, bytes: Vec<u8>, title_fallback: Option<String>) -> Result<()> {
    let mut opts = cli.style.to_options(&cli.anim);
    opts.cols = Some(cli.cols);
    opts.rows = Some(cli.rows);
    opts.title_fallback = title_fallback;
    write_output(
        &cli.style,
        &SourceInput::Ansi { bytes: &bytes },
        opts,
        &bytes,
    )
}

/// `terminal-svg rec`: record an interactive session to a .cast, then
/// render it as an animated SVG.
fn run_rec(rec: &terminal_svg::cli::RecArgs) -> Result<()> {
    if rec.style.output == "-" {
        bail!("rec cannot write the SVG to stdout (the session runs there); pass -o <file>");
    }
    let cast_path = rec.cast_path();
    let opts = capture::record::RecordOptions {
        command: rec.command.clone(),
        cols: rec.cols,
        rows: rec.rows,
    };
    capture::record::record(&cast_path, &opts)?;

    // Re-read the cast rather than trusting in-memory state: the file is
    // the recording of record, and this proves it round-trips.
    let cast_bytes = std::fs::read(&cast_path)?;
    let (header, events) = cast::parse(&cast_bytes[..])?;
    let opts = rec.style.to_options(&rec.anim);
    let input = SourceInput::Cast {
        header: &header,
        events: &events,
    };
    write_output(&rec.style, &input, opts, &cast_bytes)
}

/// `terminal-svg mcp`: serve recording and rendering tools to an AI
/// assistant until it hangs up. Stdout belongs to the protocol.
#[cfg(feature = "mcp")]
fn run_mcp(args: terminal_svg::cli::McpArgs, file_config: &config::Config) -> Result<()> {
    let library = args
        .library
        .or_else(|| file_config.library_dir())
        .or_else(terminal_svg::library::default_dir)
        .context("no home folder to keep recordings in; pass --library <PATH>")?;
    // The folder is shown to the assistant, so make it mean the same thing
    // wherever that assistant is.
    terminal_svg::mcp::serve(std::path::absolute(library)?, file_config.render_options()?)
}

/// Set by the app bundle's Info.plist, so only Finder, the Dock and `open`
/// start it this way. Cleared at once: recorded shells must not inherit it.
#[cfg(all(feature = "app", target_os = "macos"))]
fn opened_from_finder() -> bool {
    const LAUNCH: &str = "TERMINAL_SVG_LAUNCH";
    let opened = std::env::var_os(LAUNCH).is_some_and(|v| v == "app");
    // SAFETY: nothing else is running yet to read the environment.
    unsafe { std::env::remove_var(LAUNCH) };
    // Finder starts programs without a language, and then nothing recorded
    // could print an accent. Terminal apps set this for the same reason.
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if opened && !["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(set) {
        // SAFETY: as above.
        unsafe { std::env::set_var("LC_CTYPE", "UTF-8") };
    }
    opened
}

/// `terminal-svg app`: hand over to the installed app, or be it.
#[cfg(all(feature = "app", target_os = "macos"))]
fn run_app(
    args: terminal_svg::cli::AppArgs,
    file_config: &config::Config,
    config: Option<std::path::PathBuf>,
) -> Result<()> {
    if let Some(input) = args.input.as_ref().filter(|p| !p.exists()) {
        bail!("{} does not exist", input.display());
    }
    // Going through `open` reuses an app that is already running and gives
    // the terminal back. It can't carry options, so those run it here.
    let plain = args.library.is_none() && args.data.is_none() && config.is_none();
    if let Some(bundle) = app_bundle().filter(|_| plain) {
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg("-a").arg(bundle);
        if let Some(input) = &args.input {
            open.arg(std::path::absolute(input)?);
        }
        let status = open.status().context("failed to open the app")?;
        if !status.success() {
            bail!("the app could not be opened");
        }
        return Ok(());
    }
    start_app(args, file_config, config)
}

#[cfg(all(feature = "app", target_os = "macos"))]
fn start_app(
    args: terminal_svg::cli::AppArgs,
    file_config: &config::Config,
    config: Option<std::path::PathBuf>,
) -> Result<()> {
    use terminal_svg::{app, library};

    let library = args
        .library
        .or_else(|| file_config.library_dir())
        .or_else(library::default_dir)
        .context("no home folder to keep recordings in")?;
    let config = config
        .or_else(config::default_path)
        .context("no home folder to keep settings in")?;
    app::run(app::Launch {
        open: args.input,
        library: std::path::absolute(library)?,
        defaults: file_config.render_options()?,
        config,
        data: args.data,
    })
}

/// The `.app` this binary is inside, if it is.
#[cfg(all(feature = "app", target_os = "macos"))]
fn app_bundle() -> Option<std::path::PathBuf> {
    // Homebrew links the command from outside the bundle.
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = program.parent()?.parent()?.parent()?;
    bundle
        .extension()
        .is_some_and(|e| e == "app")
        .then(|| bundle.to_path_buf())
}

/// `terminal-svg editor`: serve the visual editor on localhost and open
/// the browser. Runs until interrupted.
#[cfg(feature = "editor")]
fn run_editor(args: &mut terminal_svg::cli::EditorArgs, matches: &clap::ArgMatches) -> Result<()> {
    use terminal_svg::editor;

    if args.style.wants_png() {
        bail!("the editor saves SVGs; pass -o <file>.svg");
    }

    let (source, name) = match &args.input {
        Some(path) => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let data = std::fs::read(path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            let text = String::from_utf8_lossy(&data);
            let head = text.trim_start();

            let source = if head.starts_with("<?xml") || head.starts_with("<svg") {
                // A terminal-svg SVG seeds the controls with the options
                // it carries; flags on the editor invocation still win.
                let embedded = embed::extract(&text)?.with_context(|| {
                    format!("{} has no embedded terminal-svg source", path.display())
                })?;
                let m = matches
                    .subcommand_matches("editor")
                    .expect("editor subcommand parsed");
                config::apply_embedded_style(
                    &mut args.style,
                    &mut args.anim,
                    m,
                    &embedded.options,
                )?;
                let mut opts = args.style.to_options(&args.anim);
                // The editor has no --cols/--rows; capture context carries over.
                opts.cols = embedded.options.cols;
                opts.rows = embedded.options.rows;
                opts.title_fallback = embedded.options.title_fallback.clone();
                EmbeddedSource {
                    kind: embedded.kind,
                    data: embedded.data,
                    options: opts,
                }
            } else {
                editor::sniff_source(&name, data, args.style.to_options(&args.anim))?
            };
            (Some(source), Some(name))
        }
        None => (None, None),
    };

    let editor = editor::Editor::new(
        source,
        name,
        args.style.output.clone(),
        args.style.to_options(&args.anim),
    );
    editor::serve(&editor, args.port, |url| {
        eprintln!("terminal-svg editor listening on {url} (ctrl-c to stop)");
        if !args.no_open {
            open_browser(url);
        }
    })
}

#[cfg(feature = "editor")]
fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let launcher = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let launcher = "xdg-open";
    #[cfg(windows)]
    let launcher = "explorer";
    if let Err(e) = std::process::Command::new(launcher).arg(url).spawn() {
        eprintln!("could not open the browser ({e}); visit {url}");
    }
}

/// `terminal-svg edit`: clean up a recording and write it back out in
/// the same asciicast version.
fn run_edit(args: &terminal_svg::cli::EditArgs) -> Result<()> {
    use terminal_svg::edit;

    if args.redact.is_empty() && args.cut.is_empty() && args.max_pause.is_none() {
        bail!("nothing to do: pass --redact, --cut, and/or --max-pause");
    }
    if args.output != "-" && std::path::Path::new(&args.output) == args.input {
        bail!("refusing to edit in place; write to a new file (or - for stdout)");
    }

    let (mut header, mut events) = cast::read(&args.input)?;
    let stats = edit::apply(
        &mut header,
        &mut events,
        &edit::EditOps {
            redact: args.redact.clone(),
            cuts: args.cut.clone(),
            max_pause: args.max_pause,
        },
    )?;

    if args.output == "-" {
        let stdout = std::io::stdout();
        cast::write(stdout.lock(), &header, &events)?;
    } else {
        let file = std::fs::File::create(&args.output)
            .with_context(|| format!("failed to create {}", args.output))?;
        cast::write(std::io::BufWriter::new(file), &header, &events)?;
        eprintln!(
            "wrote {} ({} masked, {} events cut, {:.1}s removed)",
            args.output, stats.redactions, stats.events_cut, stats.time_removed
        );
    }
    Ok(())
}

/// `terminal-svg extract`: recover the source a terminal-svg SVG carries.
fn run_extract(args: &terminal_svg::cli::ExtractArgs) -> Result<()> {
    let svg_text = std::fs::read_to_string(&args.input)
        .with_context(|| format!("failed to read {}", args.input.display()))?;
    let source = embed::extract(&svg_text)?.with_context(|| {
        format!(
            "{} has no embedded terminal-svg source (rendered with \
             --no-embed-source, or stripped by an SVG optimizer?)",
            args.input.display()
        )
    })?;
    match &args.output {
        Some(path) => {
            std::fs::write(path, &source.data)?;
            eprintln!(
                "wrote {} ({} source)",
                path.display(),
                source.kind.extension()
            );
        }
        None => {
            use std::io::Write;
            std::io::stdout().write_all(&source.data)?;
        }
    }
    Ok(())
}

/// Render and write to `-o`: an SVG carrying its source, or a still PNG
/// when the path ends in .png.
fn write_output(
    style: &terminal_svg::cli::StyleArgs,
    input: &SourceInput<'_>,
    mut opts: RenderOptions,
    data: &[u8],
) -> Result<()> {
    if style.wants_png() {
        opts.static_ = true;
        let svg = render_svg(input, &opts)?;
        std::fs::write(
            &style.output,
            png::from_svg(&svg, png::Size::Scale(style.scale))?,
        )?;
        eprintln!("wrote {}", style.output);
        return Ok(());
    }

    let svg = render_svg(input, &opts)?;
    let document = if style.no_embed_source {
        svg
    } else {
        let kind = match input {
            SourceInput::Cast { .. } => SourceKind::Cast,
            SourceInput::Ansi { .. } => SourceKind::Ansi,
        };
        let source = EmbeddedSource {
            kind,
            data: data.to_vec(),
            options: opts,
        };
        embed::embed(&svg, &source)
    };
    if style.output == "-" {
        print!("{document}");
    } else {
        std::fs::write(&style.output, document)?;
        eprintln!("wrote {}", style.output);
    }
    Ok(())
}
