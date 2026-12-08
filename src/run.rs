use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::ExitStatus;
use std::time::{Duration, Instant};

use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEvent};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::layout::Rect;
use ratatui::Terminal;

use crate::ahead::{Typed, TypedAhead};
use crate::app::{App, Location, Options};
use crate::herdr::{self, PaneOpen};
use crate::keys::{self, Action};
use crate::open::{self, Opener};
use crate::settings::Settings;

pub struct Trace {
    pub enabled: bool,
    pub t0: Instant,
}

fn restore() {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        LeaveAlternateScreen,
        cursor::Show
    );
}

fn enter() -> io::Result<()> {
    terminal::enable_raw_mode()?;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        cursor::Hide,
        EnableBracketedPaste
    )?;
    Ok(())
}

pub fn run(opts: Options, settings: Settings, trace: Trace) -> io::Result<i32> {
    let t_setup = trace.t0.elapsed();
    let mut app = App::with_settings(opts, settings);
    app.started = trace.t0;
    app.start();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        default_hook(info);
    }));
    enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|f| crate::ui::render(f, &mut app))?;
    let first_paint = trace.t0.elapsed();
    app.first_paint_ms = Some(first_paint.as_secs_f64() * 1000.0);
    let mut content_ms: Option<f64> = None;

    let follow_rx = if app.pinned { follow_events() } else { None };

    let mut dirty = false;
    let mut ahead = TypedAhead::default();
    loop {
        if app.poll() {
            dirty = true;
        }
        if std::mem::take(&mut app.repaint) {
            paint_everything_next(&mut terminal)?;
            dirty = true;
        }
        if content_ms.is_none() && !app.is_loading() {
            content_ms = Some(trace.t0.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some(rx) = &follow_rx {
            if let Some(ctx) = rx.try_iter().last() {
                retarget(&mut app, ctx);
                dirty = true;
            }
        }
        if ahead.before_the_frame(&mut app, typed_so_far)? {
            dirty = true;
        }
        if dirty {
            terminal.draw(|f| crate::ui::render(f, &mut app))?;
            dirty = false;
        }
        let typed = match ahead.take_next() {
            Some(typed) => typed,
            None if event::poll(Duration::from_millis(30))? => Typed::now(event::read()?),
            None => continue,
        };
        match typed.event {
            Event::Key(k) => match typed_key(&mut app, k, typed.during_a_read, &mut ahead)? {
                Action::None => {}
                Action::Redraw => dirty = true,
                Action::Quit => break,
                Action::Edit(at) => {
                    let path = app.root.join(&at.path);
                    match editor_pane(&app) {
                        Some((client, pane)) => {
                            match open::edit_in_split(
                                &client,
                                &pane,
                                &editor_directory(&app.root, &at),
                                &path,
                                at.line,
                            ) {
                                Ok(()) => break,
                                Err(e) => app.message = Some(e),
                            }
                        }
                        None => {
                            let editor = app.settings.editor.clone();
                            let edited = lend_the_terminal(&mut terminal, || {
                                edit_here(&editor, &path, at.line)
                            })?;
                            app.message = edited.err();
                        }
                    }
                    dirty = true;
                }
                Action::Open(opener, at) => {
                    app.message = Some(match open_outside(&app, opener, &at) {
                        Ok(done) => done,
                        Err(e) => e,
                    });
                    dirty = true;
                }
                Action::OwnApp(path) => {
                    app.message = Some(match open::own_application(&path, &app.settings.opener) {
                        Ok(done) => done,
                        Err(e) => e,
                    });
                    dirty = true;
                }
                Action::Browse(page) => {
                    app.message = Some(
                        match open::web_page(&page, app.settings.platform.opener()) {
                            Ok(done) => done,
                            Err(e) => e,
                        },
                    );
                    dirty = true;
                }
                Action::Copy(text) => {
                    app.message = Some(match copy(&text) {
                        true => format!("copied {text}"),
                        false => format!("could not copy {text}"),
                    });
                    dirty = true;
                }
                Action::Pin(placement) => {
                    match pin(&app, placement) {
                        Ok(()) => break,
                        Err(e) => app.message = Some(e),
                    }
                    dirty = true;
                }
            },
            Event::Paste(_) if typed.during_a_read => {}
            Event::Paste(text) => dirty |= keys::paste(&mut app, &text) == Action::Redraw,
            Event::Resize(_, _) => dirty = true,
            _ => {}
        }
    }
    restore();
    if trace.enabled {
        let line = format!(
            "codemap trace: setup {:.1} ms, first paint {:.1} ms, content {} ms\n",
            t_setup.as_secs_f64() * 1000.0,
            first_paint.as_secs_f64() * 1000.0,
            content_ms
                .map(|m| format!("{m:.1}"))
                .unwrap_or_else(|| "-".into())
        );
        if let Ok(path) = std::env::var("CODEMAP_TRACE_FILE") {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = f.write_all(line.as_bytes());
            }
        } else {
            eprint!("{line}");
        }
    }
    Ok(0)
}

fn typed_key(
    app: &mut App,
    key: KeyEvent,
    typed_during_a_read: bool,
    ahead: &mut TypedAhead,
) -> io::Result<Action> {
    if typed_during_a_read {
        return Ok(keys::handle_typed_during_a_read(app, key));
    }
    let done = keys::handle(app, key);
    if app.read_on_the_key_thread() {
        ahead.typed_during_a_read(typed_so_far()?);
    }
    Ok(done)
}

fn typed_so_far() -> io::Result<Vec<Event>> {
    let mut typed = Vec::new();
    while event::poll(Duration::ZERO)? {
        typed.push(event::read()?);
    }
    Ok(typed)
}

fn follow_events() -> Option<std::sync::mpsc::Receiver<herdr::PluginContext>> {
    let client = herdr::Client::from_env()?;
    let own = std::env::var("HERDR_PANE_ID").ok();
    let rx = client
        .subscribe(serde_json::json!([{ "type": "pane.focused" }]))
        .ok()?;
    let (tx, out) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for ev in rx {
            let pane_id = ev
                .pointer("/data/pane_id")
                .or_else(|| ev.pointer("/event/data/pane_id"))
                .or_else(|| ev.get("pane_id"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let Some(pane_id) = pane_id else { continue };
            if own.as_deref() == Some(pane_id.as_str()) {
                continue;
            }
            let Ok(pane) = client.pane_get(&pane_id) else {
                continue;
            };
            let s = |k: &str| pane.get(k).and_then(|v| v.as_str()).map(str::to_string);
            let ctx = herdr::PluginContext {
                focused_pane_id: Some(pane_id),
                focused_pane_cwd: s("foreground_cwd").or_else(|| s("cwd")),
                focused_pane_agent: s("agent"),
                focused_pane_status: s("agent_status"),
                workspace_id: s("workspace_id"),
                tab_id: s("tab_id"),
                ..Default::default()
            };
            if tx.send(ctx).is_err() {
                break;
            }
        }
    });
    Some(out)
}

fn retarget(app: &mut App, ctx: herdr::PluginContext) {
    let Some(cwd) = ctx.focused_pane_cwd.clone() else {
        return;
    };
    let new_root = crate::git::discover(std::path::Path::new(&cwd))
        .map(|r| r.root)
        .unwrap_or_else(|_| std::path::PathBuf::from(&cwd));
    let same_root = new_root == app.root;
    let same_agent = app.agent.as_ref().and_then(|a| a.pane_id.clone()) == ctx.focused_pane_id;
    if same_root && same_agent {
        return;
    }
    app.follow_pane(new_root, ctx);
}

fn pin(app: &App, placement: &'static str) -> Result<(), String> {
    let client = app.client.clone().ok_or("pinning needs herdr")?;
    let mut env = vec![
        ("CODEMAP_VIEW".to_string(), app.view.name().to_string()),
        ("CODEMAP_PINNED".to_string(), "1".to_string()),
    ];
    if let Some(ctx) = &app.context {
        if let Ok(json) = serde_json::to_string(ctx) {
            env.push(("CODEMAP_CONTEXT_JSON".to_string(), json));
        }
    }
    let req = PaneOpen {
        plugin_id: herdr::PLUGIN_ID.to_string(),
        entrypoint: "ui".to_string(),
        placement: placement.to_string(),
        width: None,
        height: None,
        target_pane_id: app.target_pane(),
        cwd: None,
        env,
        focus: placement == "tab",
    };
    client
        .plugin_pane_open(&req)
        .map(|_| ())
        .map_err(|e| format!("could not open a {placement}: {e}"))
}

fn paint_everything_next<B: Backend>(terminal: &mut Terminal<B>) -> Result<(), B::Error> {
    let size = terminal.size()?;
    terminal.resize(Rect::new(0, 0, size.width, size.height))
}

fn lend_the_terminal<B, T>(terminal: &mut Terminal<B>, program: impl FnOnce() -> T) -> io::Result<T>
where
    B: Backend<Error = io::Error>,
{
    restore();
    let outcome = program();
    enter()?;
    paint_everything_next(terminal)?;
    Ok(outcome)
}

fn edit_here(editor: &str, path: &Path, line: Option<u32>) -> Result<(), String> {
    let Some(editor) = open::editor_command(editor, path, line) else {
        return Err("there is no editor to run".into());
    };
    let program = editor.get_program().to_string_lossy().into_owned();
    editor_outcome(&program, wait_deaf_to_the_keyboard(editor))
}

struct KeyboardSignalsIgnored {
    interrupt: libc::sighandler_t,
    quit: libc::sighandler_t,
}

impl KeyboardSignalsIgnored {
    fn now() -> Self {
        let ignore = libc::SIG_IGN;
        let (interrupt, quit) = unsafe {
            (
                libc::signal(libc::SIGINT, ignore),
                libc::signal(libc::SIGQUIT, ignore),
            )
        };
        KeyboardSignalsIgnored { interrupt, quit }
    }

    fn heard_as_before_by(&self, program: &mut std::process::Command) {
        let as_before = |was| match was == libc::SIG_IGN {
            true => libc::SIG_IGN,
            false => libc::SIG_DFL,
        };
        let (interrupt, quit) = (as_before(self.interrupt), as_before(self.quit));
        unsafe {
            program.pre_exec(move || {
                libc::signal(libc::SIGINT, interrupt);
                libc::signal(libc::SIGQUIT, quit);
                Ok(())
            });
        }
    }
}

impl Drop for KeyboardSignalsIgnored {
    fn drop(&mut self) {
        unsafe {
            libc::signal(libc::SIGINT, self.interrupt);
            libc::signal(libc::SIGQUIT, self.quit);
        }
    }
}

fn wait_deaf_to_the_keyboard(mut program: std::process::Command) -> io::Result<ExitStatus> {
    let while_it_runs = KeyboardSignalsIgnored::now();
    while_it_runs.heard_as_before_by(&mut program);
    program.spawn()?.wait()
}

fn editor_outcome(program: &str, ran: io::Result<ExitStatus>) -> Result<(), String> {
    let program = crate::util::plain_line(program);
    match ran {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("the editor {program} exited with {status}")),
        Err(e) => Err(format!("could not start the editor {program}: {e}")),
    }
}

fn editor_pane(app: &App) -> Option<(herdr::Client, String)> {
    if app.pinned {
        return None;
    }
    Some((app.client.clone()?, app.target_pane()?))
}

fn editor_directory(root: &std::path::Path, at: &Location) -> std::path::PathBuf {
    if at.dir {
        root.join(&at.path)
    } else {
        root.to_path_buf()
    }
}

fn open_outside(app: &App, opener: Opener, at: &Location) -> Result<String, String> {
    let path = app.root.join(&at.path);
    match opener {
        Opener::VsCode => open::vscode(&path, at.line),
        Opener::Browser => open::browser(&path, &app.settings.browser),
        Opener::GitHub => {
            let repo = app.repo.as_ref().ok_or("not a git repository")?;
            let inside = path
                .strip_prefix(&app.root)
                .map_err(|_| "this file is not in the repository")?;
            let opener = app.settings.platform.opener();
            let looking = app.store.looking(repo);
            let file = inside.to_string_lossy();
            open::github(repo, &looking, &file, at.dir, at.line, opener)
        }
    }
}

fn clipboard_text(text: &str) -> String {
    crate::util::plain_line(text)
}

fn osc52(text: &str) -> String {
    format!("\x1b]52;c;{}\x07", base64(clipboard_text(text).as_bytes()))
}

fn copy(text: &str) -> bool {
    use std::process::{Command, Stdio};
    let text = clipboard_text(text);
    for (prog, args) in [
        ("pbcopy", vec![]),
        ("wl-copy", vec![]),
        ("xclip", vec!["-selection", "clipboard"]),
    ] {
        if let Ok(mut child) = Command::new(prog)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return true;
            }
        }
    }
    let mut out = io::stdout();
    let _ = write!(out, "{}", osc52(&text));
    let _ = out.flush();
    true
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::{ClearType, TestBackend, WindowSize};
    use ratatui::buffer::Cell;
    use ratatui::layout::{Position, Size};
    use ratatui::style::Style;

    fn at(path: &str, dir: bool) -> Location {
        Location {
            path: path.into(),
            line: None,
            dir,
        }
    }

    #[test]
    fn the_editor_starts_in_the_root_for_a_file_and_in_the_folder_for_a_folder() {
        let root = Path::new("/code/repo");
        assert_eq!(editor_directory(root, &at("src/app.rs", false)), root);
        assert_eq!(
            editor_directory(root, &at("/code/repo-docs", true)),
            Path::new("/code/repo-docs")
        );
    }

    #[test]
    fn a_copied_name_cannot_type_keys() {
        let name = "notes\x1b[201~\r!touch PWNED\r\t.md";
        let plain = "notes·[201~·!touch PWNED··.md";
        assert_eq!(clipboard_text(name), plain);
        assert_eq!(
            osc52(name),
            format!("\x1b]52;c;{}\x07", base64(plain.as_bytes()))
        );
    }

    #[test]
    fn base64_encodes() {
        assert_eq!(super::base64(b"a.py:42"), "YS5weTo0Mg==");
        assert_eq!(super::base64(b"abc"), "YWJj");
    }

    #[test]
    fn the_message_line_says_when_the_editor_did_not_start_or_failed() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(editor_outcome("vi", Ok(ExitStatus::from_raw(0))), Ok(()));
        assert_eq!(
            editor_outcome("vi", Ok(ExitStatus::from_raw(1 << 8))),
            Err("the editor vi exited with exit status: 1".to_string())
        );
        assert_eq!(
            editor_outcome("no\x1b[2Jvi", Err(io::ErrorKind::NotFound.into())),
            Err("could not start the editor no·[2Jvi: entity not found".to_string())
        );
    }

    struct SilentTerminal {
        screen: TestBackend,
        cells_drawn: usize,
    }

    fn never(impossible: std::convert::Infallible) -> io::Error {
        match impossible {}
    }

    impl Backend for SilentTerminal {
        type Error = io::Error;

        fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
        where
            I: Iterator<Item = (u16, u16, &'a Cell)>,
        {
            let cells: Vec<_> = content.collect();
            self.cells_drawn += cells.len();
            self.screen.draw(cells.into_iter()).map_err(never)
        }

        fn hide_cursor(&mut self) -> io::Result<()> {
            self.screen.hide_cursor().map_err(never)
        }

        fn show_cursor(&mut self) -> io::Result<()> {
            self.screen.show_cursor().map_err(never)
        }

        fn get_cursor_position(&mut self) -> io::Result<Position> {
            Err(io::Error::other(
                "The cursor position could not be read within a normal duration",
            ))
        }

        fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
            self.screen.set_cursor_position(position).map_err(never)
        }

        fn clear(&mut self) -> io::Result<()> {
            self.screen.clear().map_err(never)
        }

        fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
            self.screen.clear_region(clear_type).map_err(never)
        }

        fn size(&self) -> io::Result<Size> {
            self.screen.size().map_err(never)
        }

        fn window_size(&mut self) -> io::Result<WindowSize> {
            self.screen.window_size().map_err(never)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.screen.flush().map_err(never)
        }
    }

    #[test]
    fn coming_back_paints_every_cell_without_asking_where_the_cursor_is() {
        let fill = |frame: &mut ratatui::Frame| {
            for y in 0..2 {
                frame
                    .buffer_mut()
                    .set_string(0, y, "xxxxxx", Style::default());
            }
        };
        let mut terminal = Terminal::new(SilentTerminal {
            screen: TestBackend::new(6, 2),
            cells_drawn: 0,
        })
        .unwrap();
        terminal.draw(fill).unwrap();
        terminal.backend_mut().cells_drawn = 0;
        terminal.draw(fill).unwrap();
        assert_eq!(terminal.backend().cells_drawn, 0, "an unchanged frame");

        paint_everything_next(&mut terminal).unwrap();
        terminal.draw(fill).unwrap();
        assert_eq!(terminal.backend().cells_drawn, 12, "every cell again");
        assert!(
            terminal.clear().is_err(),
            "ratatui's own clear asks where the cursor is"
        );
    }
}
