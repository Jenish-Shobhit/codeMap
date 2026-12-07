#![allow(dead_code)]

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Screen {
    cols: usize,
    rows: usize,
    cells: Vec<Vec<String>>,
    x: usize,
    y: usize,
    joining: bool,
}

const ZERO_WIDTH_JOINER: char = '\u{200d}';
const SECOND_HALF: &str = "";

fn blank_rows(cols: usize, rows: usize) -> Vec<Vec<String>> {
    vec![vec![" ".to_string(); cols]; rows]
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        Screen {
            cols,
            rows,
            cells: blank_rows(cols, rows),
            x: 0,
            y: 0,
            joining: false,
        }
    }

    fn cell_before_the_cursor(&mut self) -> Option<&mut String> {
        let row = self.cells.get_mut(self.y)?;
        let mut x = self.x.min(row.len()).checked_sub(1)?;
        while row[x] == SECOND_HALF {
            x = x.checked_sub(1)?;
        }
        row.get_mut(x)
    }

    fn put(&mut self, c: char) {
        let width = codemap::util::char_width(c);
        let glued = std::mem::replace(&mut self.joining, c == ZERO_WIDTH_JOINER);
        if width == 0 || glued {
            if let Some(cell) = self.cell_before_the_cursor() {
                cell.push(c);
            }
            return;
        }
        let (x, cols) = (self.x, self.cols);
        self.x += width;
        let Some(row) = self.cells.get_mut(self.y) else {
            return;
        };
        if x + width > cols {
            return;
        }
        if row[x] == SECOND_HALF && x > 0 {
            row[x - 1] = " ".to_string();
        }
        let after = x + width;
        if after < cols && row[after] == SECOND_HALF {
            row[after] = " ".to_string();
        }
        row[x] = c.to_string();
        for half in &mut row[x + 1..after] {
            *half = SECOND_HALF.to_string();
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let s = String::from_utf8_lossy(bytes);
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            if c.is_control() {
                self.joining = false;
            }
            match c {
                '\x1b' => match it.next() {
                    Some('[') => {
                        let mut params = String::new();
                        let mut fin = ' ';
                        for d in it.by_ref() {
                            if ('@'..='~').contains(&d) {
                                fin = d;
                                break;
                            }
                            params.push(d);
                        }
                        let nums: Vec<usize> = params
                            .trim_start_matches('?')
                            .split(';')
                            .map(|p| p.parse().unwrap_or(0))
                            .collect();
                        match fin {
                            'H' | 'f' => {
                                self.y = nums.first().copied().unwrap_or(1).max(1) - 1;
                                self.x = nums.get(1).copied().unwrap_or(1).max(1) - 1;
                            }
                            'J' if nums.first() == Some(&2) => {
                                self.cells = blank_rows(self.cols, self.rows);
                            }
                            _ => {}
                        }
                    }
                    Some(']') => {
                        while let Some(d) = it.next() {
                            if d == '\x07' {
                                break;
                            }
                            if d == '\x1b' {
                                it.next();
                                break;
                            }
                        }
                    }
                    _ => {}
                },
                '\r' => self.x = 0,
                '\n' => self.y = (self.y + 1).min(self.rows - 1),
                c if c.is_control() => {}
                c => self.put(c),
            }
        }
    }

    pub fn text(&self) -> String {
        self.cells
            .iter()
            .map(|r| r.concat().trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub struct Watch {
    screen: Screen,
    fed: usize,
    unfinished: Vec<u8>,
}

fn sequence_finished(sequence: &[u8]) -> bool {
    match sequence.get(1) {
        None => false,
        Some(b'[') => sequence[2..].iter().any(|b| (0x40..=0x7e).contains(b)),
        Some(b']') => sequence[2..].contains(&0x07),
        Some(_) => true,
    }
}

fn finished_part(bytes: &[u8]) -> usize {
    let cut = match bytes.iter().rposition(|b| *b == 0x1b) {
        Some(at) if !sequence_finished(&bytes[at..]) => at,
        _ => bytes.len(),
    };
    match std::str::from_utf8(&bytes[..cut]) {
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        _ => cut,
    }
}

impl Watch {
    pub fn new(cols: u16, rows: u16) -> Self {
        Watch {
            screen: Screen::new(cols as usize, rows as usize),
            fed: 0,
            unfinished: Vec::new(),
        }
    }

    pub fn text(&mut self, pty: &Pty) -> String {
        let mut fresh = std::mem::take(&mut self.unfinished);
        {
            let out = pty.out.lock().unwrap();
            fresh.extend_from_slice(&out[self.fed..]);
            self.fed = out.len();
        }
        let finished = finished_part(&fresh);
        self.screen.feed(&fresh[..finished]);
        self.unfinished = fresh[finished..].to_vec();
        self.screen.text()
    }
}

pub struct Pty {
    pub child: Child,
    pub writer: File,
    pub out: Arc<Mutex<Vec<u8>>>,
    pub first_byte: Arc<Mutex<Option<Instant>>>,
    pub started: Instant,
    pub cols: u16,
    pub rows: u16,
}

pub fn binary() -> String {
    std::env::var("CODEMAP_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_codemap").to_string())
}

pub const NO_OPENER: &str = "/codemap-test/no-such-opener";
pub const NO_EDITOR: &str = "/codemap-test/no-such-editor";
pub const NO_BROWSER: &str = "/codemap-test/no-such-browser";

pub fn popup_environment(envs: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
    let set = |name: &str, value: &str| (name.to_string(), Some(value.to_string()));
    let removed = |name: &str| (name.to_string(), None);
    let gh = super::no_gh().program.display().to_string();
    let mut all = vec![
        set("TERM", "xterm-256color"),
        set(codemap::gh::PROGRAM_ENV, &gh),
        set(codemap::open::OPENER_ENV, NO_OPENER),
        set(codemap::open::BROWSER_ENV, NO_BROWSER),
        removed("VISUAL"),
        set("EDITOR", NO_EDITOR),
        removed("HERDR_ENV"),
        removed("HERDR_SOCKET_PATH"),
        removed("HERDR_PLUGIN_CONTEXT_JSON"),
    ];
    all.extend(envs.iter().map(|(name, value)| set(name, value)));
    all
}

pub fn as_the_popup_reads_it(envs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let environment = popup_environment(envs);
    move |name| match environment.iter().rev().find(|(named, _)| named == name) {
        Some((_, value)) => value.as_ref().map(OsString::from),
        None => std::env::var_os(name),
    }
}

pub fn spawn(args: &[&str], envs: &[(&str, &str)], cols: u16, rows: u16) -> Pty {
    let mut master: libc::c_int = 0;
    let mut slave: libc::c_int = 0;
    let mut ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut ws,
        )
    };
    assert_eq!(rc, 0, "openpty failed");
    kept_from_other_children(master);
    kept_from_other_children(slave);
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };
    let mut cmd = Command::new(binary());
    cmd.args(args)
        .stdin(Stdio::from(slave.try_clone().unwrap()))
        .stdout(Stdio::from(slave.try_clone().unwrap()))
        .stderr(Stdio::from(slave));
    for (name, value) in popup_environment(envs) {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }
    let started = Instant::now();
    let child = cmd.spawn().expect("spawn codemap");
    let master = unsafe { File::from_raw_fd(master) };
    let writer = master.try_clone().unwrap();
    let out = Arc::new(Mutex::new(Vec::new()));
    let first_byte = Arc::new(Mutex::new(None));
    {
        let out = out.clone();
        let first_byte = first_byte.clone();
        let mut reader = master;
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut fb = first_byte.lock().unwrap();
                        if fb.is_none() {
                            *fb = Some(Instant::now());
                        }
                        out.lock().unwrap().extend_from_slice(&buf[..n]);
                    }
                }
            }
        });
    }
    Pty {
        child,
        writer,
        out,
        first_byte,
        started,
        cols,
        rows,
    }
}

fn kept_from_other_children(fd: libc::c_int) {
    let rc = unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    assert_eq!(
        rc, 0,
        "could not keep a pseudo-terminal from other children"
    );
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Pty {
    pub fn text(&self) -> String {
        self.text_since(0)
    }

    pub fn text_since(&self, from: usize) -> String {
        let out = self.out.lock().unwrap();
        String::from_utf8_lossy(&out[from.min(out.len())..]).into_owned()
    }

    pub fn screen(&self) -> String {
        let mut sc = Screen::new(self.cols as usize, self.rows as usize);
        sc.feed(&self.out.lock().unwrap());
        sc.text()
    }

    pub fn wait_for(&self, needle: &str, from: usize, timeout: Duration) -> Option<Duration> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.len() > from && self.screen().contains(needle) {
                return Some(self.started.elapsed());
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    pub fn wait_for_written(&self, bytes: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.text().contains(bytes) {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    pub fn len(&self) -> usize {
        self.out.lock().unwrap().len()
    }

    pub fn send(&mut self, bytes: &[u8]) {
        self.writer.write_all(bytes).unwrap();
        self.writer.flush().unwrap();
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(Some(s)) = self.child.try_wait() {
                return Some(s);
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
