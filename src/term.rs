//! A terminal: a program running in a pseudo console, its screen (vt100),
//! and the egui view that draws it and sends keys to it.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::theme;

pub const TERM_TYPE: &str = "xterm-256color";

pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    /// Set for a serial port session: the terminal opens the port itself and
    /// no program is started (`program` then holds the port's name).
    pub serial: Option<crate::serial::SerialConfig>,
}

impl LaunchSpec {
    /// A program run in a pseudo console.
    pub fn program(program: String, args: Vec<String>) -> LaunchSpec {
        LaunchSpec { program, args, serial: None }
    }

    /// A serial port opened by the terminal.
    pub fn serial(c: crate::serial::SerialConfig) -> LaunchSpec {
        LaunchSpec { program: c.port.clone(), args: Vec::new(), serial: Some(c) }
    }
}

/// What feeds the terminal: a program in a pseudo console, or a serial port.
enum Backend {
    Pty {
        master: Box<dyn MasterPty + Send>,
        child: Box<dyn Child + Send + Sync>,
    },
    Serial {
        /// Asks the reader thread to stop and give the port back.
        stop: Arc<AtomicBool>,
        reader: Option<std::thread::JoinHandle<()>>,
    },
}

pub struct Terminal {
    pub parser: Arc<Mutex<vt100::Parser<TerminalEvents>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    backend: Backend,
    reader_done: Arc<AtomicBool>,
    pub rows: u16,
    pub cols: u16,
    pub stopped: bool,
    /// The program's exit code, once it is known.
    exit: Option<u32>,
    /// The window title the remote program asked for (OSC 0/2), if any.
    title: Arc<Mutex<String>>,
    /// The file the terminal's activity is copied into, when logging is on.
    log_path: Option<PathBuf>,
    /// The handle to that file. It is shared with the reader thread, so the
    /// log can be turned on while the terminal is already running.
    log: Arc<Mutex<Option<LogFile>>>,
}

/// What the remote program asks the terminal to remember.
#[derive(Default)]
pub struct TerminalEvents {
    pub title: String,
}

impl vt100::Callbacks for TerminalEvents {
    fn set_window_title(&mut self, _screen: &mut vt100::Screen, title: &[u8]) {
        self.title = String::from_utf8_lossy(title).to_string();
    }
}

/// A terminal's activity written into a text file, so it can be read later.
pub struct LogFile {
    path: PathBuf,
    file: std::fs::File,
}

impl LogFile {
    /// Opens the log file for writing. The folder is made if it is missing.
    pub fn open(path: PathBuf) -> std::io::Result<LogFile> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(LogFile { path, file })
    }

    /// Adds a piece of text to the log.
    pub fn write(&mut self, text: &str) {
        use std::io::Write;
        let _ = self.file.write_all(text.as_bytes());
        let _ = self.file.flush();
    }
}

impl Terminal {
    /// Starts a program in a new terminal. Without a log file.
    #[allow(dead_code)]
    pub fn spawn(spec: &LaunchSpec, rows: u16, cols: u16, scrollback: usize, ctx: egui::Context) -> Result<Terminal, String> {
        Self::spawn_with_log(spec, rows, cols, scrollback, ctx, None)
    }

    /// Starts a terminal. When `log_path` is given, everything the terminal
    /// shows is also copied into that text file.
    pub fn spawn_with_log(
        spec: &LaunchSpec,
        rows: u16,
        cols: u16,
        scrollback: usize,
        ctx: egui::Context,
        log_path: Option<PathBuf>,
    ) -> Result<Terminal, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (mut reader, writer, mut backend): (Box<dyn Read + Send>, Box<dyn Write + Send>, Backend) = match &spec.serial {
            Some(c) => {
                let port = c.open()?;
                let reader = port.try_clone().map_err(|e| format!("{} 포트를 열 수 없습니다: {e}", c.port))?;
                (Box::new(reader), Box::new(port), Backend::Serial { stop: stop.clone(), reader: None })
            }
            None => {
                let pty = native_pty_system();
                let pair = pty
                    .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
                    .map_err(|e| e.to_string())?;
                let mut cmd = CommandBuilder::new(&spec.program);
                for a in &spec.args {
                    cmd.arg(a);
                }
                cmd.env("TERM", TERM_TYPE);
                if let Some(home) = dirs::home_dir() {
                    cmd.cwd(home);
                }
                let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
                drop(pair.slave);
                let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
                let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
                (reader, writer, Backend::Pty { master: pair.master, child })
            }
        };
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(writer));
        let parser = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            rows,
            cols,
            scrollback,
            TerminalEvents::default(),
        )));
        let reader_done = Arc::new(AtomicBool::new(false));
        let is_serial = spec.serial.is_some();
        let title = Arc::new(Mutex::new(String::new()));
        let log = match log_path {
            Some(p) => LogFile::open(p).ok(),
            None => None,
        };
        // The reader thread writes into the log; the terminal keeps the path only.
        let log_path = log.as_ref().map(|l| l.path.clone());
        let log_for_thread = Arc::new(Mutex::new(log));

        {
            let parser = parser.clone();
            let writer = writer.clone();
            let done = reader_done.clone();
            let title = title.clone();
            let log = log_for_thread.clone();
            let stop = stop.clone();
            let handle = std::thread::spawn(move || {
                let mut buf = [0u8; 16384];
                loop {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    match reader.read(&mut buf) {
                        // A serial port reads with a timeout: no byte yet is
                        // not the end, it only lets the loop look at `stop`.
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => continue,
                        Ok(0) if is_serial => continue,
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let chunk = &buf[..n];
                            let reply = {
                                let mut p = parser.lock().unwrap();
                                p.process(chunk);
                                // The pseudo console asks where the cursor is when it starts.
                                if contains(chunk, b"\x1b[6n") {
                                    let (r, c) = p.screen().cursor_position();
                                    Some(format!("\x1b[{};{}R", r + 1, c + 1))
                                } else {
                                    None
                                }
                            };
                            // The title the remote program asked for is kept aside.
                            let new_title = {
                                let p = parser.lock().unwrap();
                                let t = p.callbacks().title.clone();
                                if t.is_empty() { None } else { Some(t) }
                            };
                            if let Some(t) = new_title {
                                if let Ok(mut slot) = title.lock() {
                                    *slot = t;
                                }
                            }
                            // With logging on, the text goes into the log file too.
                            if let Ok(mut slot) = log.lock() {
                                if let Some(l) = slot.as_mut() {
                                    l.write(&String::from_utf8_lossy(chunk));
                                }
                            }
                            if let Some(reply) = reply {
                                if let Ok(mut w) = writer.lock() {
                                    let _ = w.write_all(reply.as_bytes());
                                    let _ = w.flush();
                                }
                            }
                            ctx.request_repaint();
                        }
                    }
                }
                done.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            });
            if let Backend::Serial { reader, .. } = &mut backend {
                *reader = Some(handle);
            }
        }

        Ok(Terminal {
            parser,
            writer,
            backend,
            reader_done,
            rows,
            cols,
            stopped: false,
            exit: None,
            title,
            log_path,
            log: log_for_thread,
        })
    }

    /// Turns logging on for a terminal that is already running. Everything the
    /// terminal shows from now on is written into the file.
    ///
    /// Returns the path of the file, or None when the file cannot be opened.
    pub fn start_log(&mut self, path: PathBuf) -> Option<PathBuf> {
        let file = LogFile::open(path).ok()?;
        let path = file.path.clone();
        if let Ok(mut slot) = self.log.lock() {
            *slot = Some(file);
        }
        self.log_path = Some(path.clone());
        Some(path)
    }

    /// Turns logging off. The file is closed and the path is forgotten.
    pub fn stop_log(&mut self) {
        if let Ok(mut slot) = self.log.lock() {
            *slot = None;
        }
        self.log_path = None;
    }

    /// The window title the remote program asked for, if it asked for one.
    pub fn title(&self) -> String {
        self.title.lock().map(|t| t.clone()).unwrap_or_default()
    }

    /// The file the terminal's activity is copied into, when logging is on.
    #[allow(dead_code)]
    pub fn log_path(&self) -> Option<PathBuf> {
        self.log_path.clone()
    }

    pub fn write(&self, bytes: &[u8]) {
        if self.stopped {
            return;
        }
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        self.parser.lock().unwrap().screen_mut().set_size(rows, cols);
        if let Backend::Pty { master, .. } = &self.backend {
            let _ = master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        }
    }

    /// The exit code of the program that ended, or None while it runs (or
    /// before the system reports it). OpenSSH uses 255 for a lost connection.
    pub fn exit_code(&mut self) -> Option<u32> {
        if self.exit.is_none() && self.stopped {
            if let Backend::Pty { child, .. } = &mut self.backend {
                if let Ok(Some(st)) = child.try_wait() {
                    self.exit = Some(st.exit_code());
                }
            }
        }
        self.exit
    }

    /// True once, the moment the program has ended. Prints the stop notice.
    pub fn poll_stopped(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        let status = match &mut self.backend {
            Backend::Pty { child, .. } => child.try_wait().ok().flatten(),
            Backend::Serial { .. } => None,
        };
        if let Some(st) = &status {
            self.exit = Some(st.exit_code());
        }
        let exited = status.is_some() || self.reader_done.load(Ordering::SeqCst);
        if exited {
            self.stopped = true;
            let notice = "\r\n\x1b[1;30m\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\x1b[0m\r\n\x1b[31m세션이 종료되었습니다\x1b[0m\r\n    - \x1b[35m<Enter>\x1b[0m 키를 누르면 탭을 닫습니다\r\n    - \x1b[35mr\x1b[0m 키를 누르면 세션을 다시 시작합니다\r\n";
            let mut p = self.parser.lock().unwrap();
            p.screen_mut().set_scrollback(0);
            p.process(notice.as_bytes());
        }
        exited
    }

    pub fn kill(&mut self) {
        match &mut self.backend {
            Backend::Pty { child, .. } => {
                let _ = child.kill();
            }
            Backend::Serial { stop, reader } => {
                // The reader gives the port back within one read timeout;
                // waiting for it lets "r" open the same port again at once.
                stop.store(true, Ordering::SeqCst);
                if let Some(h) = reader.take() {
                    let _ = h.join();
                }
            }
        }
    }


    /// Text of the line the cursor is on (used to follow the shell's folder).
    pub fn cursor_line(&self) -> String {
        let p = self.parser.lock().unwrap();
        let s = p.screen();
        let (row, _) = s.cursor_position();
        let (_, cols) = s.size();
        s.contents_between(row, 0, row, cols)
    }

    /// All text of the terminal (the visible screen) as one string.
    pub fn all_text(&self) -> String {
        self.parser.lock().unwrap().screen().contents()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.kill();
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Finds every line of the terminal's whole history that holds the given text.
///
/// The history is the scrollback plus the visible screen, oldest line first.
/// The search ignores letter case unless `case_sensitive` is set.
///
/// The row of a match counts from the oldest line of the history, so row 0 is
/// the first line that ever scrolled off the screen. `history_rows` says how
/// many lines the history holds in all; it is the number that a scroll to a
/// row is worked out from.
pub fn find_in_history(
    parser: &mut vt100::Parser<TerminalEvents>,
    query: &str,
    case_sensitive: bool,
) -> Vec<Found> {
    if query.is_empty() {
        return Vec::new();
    }
    let (_, cols) = parser.screen().size();
    let rows = parser.screen().size().0 as usize;
    let back = scrollback_len(parser);
    let saved = parser.screen().scrollback();

    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let mut found = Vec::new();
    // The history is read a window at a time, from the oldest line down.
    // A window that sits at scroll offset `off` starts at history row
    // `back - off`, and holds exactly `rows` lines.
    let mut covered = 0usize;
    let mut off = back;
    loop {
        let screen = parser.screen_mut();
        screen.set_scrollback(off);
        let window: Vec<String> = screen.rows(0, cols).collect();
        let start = back - off;
        for (i, line) in window.iter().enumerate() {
            let row = start + i;
            if row < covered {
                // This line was already read by the previous window.
                continue;
            }
            let hay = if case_sensitive {
                line.clone()
            } else {
                line.to_lowercase()
            };
            let mut from = 0usize;
            while let Some(at) = hay[from..].find(&needle) {
                let col = from + at;
                found.push(Found {
                    row,
                    col,
                    line: line.clone(),
                });
                from = col + needle.len().max(1);
                if from >= hay.len() {
                    break;
                }
            }
        }
        covered = start + window.len();
        if off == 0 {
            break;
        }
        off = off.saturating_sub(rows);
    }
    // The screen goes back to where it was.
    parser.screen_mut().set_scrollback(saved);
    found
}

/// How many lines have scrolled off the screen, the size of the scrollback.
pub fn scrollback_len(parser: &mut vt100::Parser<TerminalEvents>) -> usize {
    let screen = parser.screen_mut();
    let saved = screen.scrollback();
    // Scrolling all the way up clamps the offset to the size of the
    // scrollback, so that is how many lines are above the screen.
    screen.set_scrollback(usize::MAX);
    let back = screen.scrollback();
    screen.set_scrollback(saved);
    back
}

/// How many lines the terminal's whole history holds: the lines that scrolled
/// off the screen plus the lines on the screen.
pub fn history_rows(parser: &mut vt100::Parser<TerminalEvents>) -> usize {
    scrollback_len(parser) + parser.screen().size().0 as usize
}

/// Scrolls the screen so that the given row of the history is at the top.
/// The row counts from the oldest line of the history, the same way the
/// rows of the search results count.
pub fn scroll_to_row(parser: &mut vt100::Parser<TerminalEvents>, row: usize) {
    let back = scrollback_len(parser);
    let off = back.saturating_sub(row);
    parser.screen_mut().set_scrollback(off);
}

/// The parts of OpenSSH's "REMOTE HOST IDENTIFICATION HAS CHANGED" warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostKeyChange {
    /// How OpenSSH writes the host, e.g. "[203.0.113.10]:10022" or "example.com".
    pub host_spec: String,
    /// The fingerprint the server sent, e.g. "SHA256:3X9+...".
    pub fingerprint: String,
    /// The key type OpenSSH names, e.g. "RSA", "ED25519", "ECDSA".
    pub key_type: String,
}

/// Parses OpenSSH's host-key-changed warning out of terminal text.
/// Returns None when the text is normal output (no such warning).
pub fn host_key_changed(text: &str) -> Option<HostKeyChange> {
    // The banner of the OpenSSH 8+ wording.
    const NEW_WARNING: &str = "REMOTE HOST IDENTIFICATION HAS CHANGED";
    // "Host key for <host> has changed ..." - it names the host and is the older wording too.
    const HOST_PREFIX: &str = "Host key for ";
    const HOST_SUFFIX: &str = " has changed";
    // "The fingerprint for the <type> key sent by the remote host is"
    const TYPE_PREFIX: &str = "The fingerprint for the ";
    const TYPE_SUFFIX: &str = " key sent by the remote host is";
    const FINGERPRINT: &str = "SHA256:";

    // The host spec, as OpenSSH writes it (ssh-keygen -R needs this form).
    let host = text.find(HOST_PREFIX).and_then(|start| {
        let from = start + HOST_PREFIX.len();
        let end = from + text[from..].find(HOST_SUFFIX)?;
        Some(text[from..end].trim().to_string())
    });
    let host_spec = match host {
        Some(spec) => spec,
        None => {
            // Without the host line only the new wording can still be recognised.
            if !text.contains(NEW_WARNING) {
                return None;
            }
            String::new()
        }
    };

    // The key type, and the position right behind that sentence.
    let kind = text.find(TYPE_PREFIX).and_then(|start| {
        let from = start + TYPE_PREFIX.len();
        let end = from + text[from..].find(TYPE_SUFFIX)?;
        Some((text[from..end].trim().to_string(), end + TYPE_SUFFIX.len()))
    });
    let (key_type, after_type) = match kind {
        Some((kind, after)) => (kind, after),
        None => (String::new(), 0),
    };

    // The fingerprint is the "SHA256:..." token; the one behind the sentence above wins.
    let fp_at = text[after_type..]
        .find(FINGERPRINT)
        .map(|rel| after_type + rel)
        .or_else(|| text.find(FINGERPRINT));
    let fingerprint = fp_at
        .map(|start| {
            let rest = &text[start..];
            let mut end = rest.len();
            for br in ['\n', '\r'] {
                if let Some(i) = rest.find(br) {
                    end = end.min(i);
                }
            }
            // OpenSSH ends the sentence with a period; it is not part of the fingerprint.
            rest[..end].trim().trim_end_matches('.').trim_end().to_string()
        })
        .unwrap_or_default();

    Some(HostKeyChange { host_spec, fingerprint, key_type })
}

/// Per-tab view state: selection, scroll position and mouse-reporting bookkeeping.
#[derive(Default)]
pub struct ViewState {
    sel_anchor: Option<(u16, u16)>,
    sel_end: Option<(u16, u16)>,
    scroll_acc: f32,
    /// Xterm button code of a press reported to the program, until it is released.
    mouse_held: Option<u8>,
    /// Cell of the last mouse report (motion is reported only when the cell changes).
    mouse_cell: Option<(u16, u16)>,
    /// The "Find in terminal" box: what is searched for and the matches found.
    pub find: FindState,
    /// True when this terminal is the one the user is typing in. The app
    /// sets it before it draws the terminal; the view draws a solid cursor
    /// for it and a hollow one for the others.
    pub focused: bool,
    /// The text the input method (e.g. the Hangul IME) is still composing.
    /// It is only drawn at the cursor; it is typed once the IME commits it.
    preedit: String,
}

/// Applies one input-method event: the text being composed is kept in
/// `preedit` (drawn at the cursor), and a committed text is returned to be
/// typed into the terminal.
pub fn ime_event(preedit: &mut String, ev: egui::ImeEvent) -> Option<String> {
    match ev {
        egui::ImeEvent::Preedit(t) => {
            *preedit = t;
            None
        }
        egui::ImeEvent::Commit(t) => {
            preedit.clear();
            (!t.is_empty()).then_some(t)
        }
        egui::ImeEvent::Enabled | egui::ImeEvent::Disabled => {
            preedit.clear();
            None
        }
    }
}

/// True when a key belongs to the input method and must not be sent to the
/// shell: Backspace while a letter is being composed only edits that letter.
pub fn ime_owns_key(key: egui::Key, composing: bool) -> bool {
    composing && key == egui::Key::Backspace
}

/// How many terminal cells a composing character takes: Hangul and other
/// East Asian letters take two.
fn preedit_cells(t: &str) -> usize {
    t.chars().map(|c| if (c as u32) >= 0x1100 { 2 } else { 1 }).sum()
}

/// The search box that looks for text in the terminal's whole history.
#[derive(Default)]
pub struct FindState {
    /// True while the search box is open.
    pub open: bool,
    /// The text that is searched for.
    pub query: String,
    /// "Match case": the search ignores letter case when this is false.
    pub case_sensitive: bool,
    /// The matches: the row in the history and the column where the text starts.
    pub matches: Vec<(usize, usize)>,
    /// Which match is shown (the newest first).
    pub current: usize,
    /// The row of the history the screen is scrolled to.
    pub scrolled_to: Option<usize>,
}

impl FindState {
    /// Puts the search box away.
    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.matches.clear();
        self.current = 0;
        self.scrolled_to = None;
    }
}

/// Where a piece of text was found in the terminal's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The row in the whole history, counting from the oldest line.
    pub row: usize,
    /// The column where the text starts.
    pub col: usize,
    /// The text of the line the match is on.
    pub line: String,
}

pub struct ViewOptions {
    pub font_px: f32,
    pub paste_right_click: bool,
    pub copy_on_select: bool,
    pub request_focus: bool,
    /// Plain Backspace sends BS (0x08) instead of DEL (0x7f); Ctrl+Backspace sends the other one.
    pub backspace_ctrl_h: bool,
    /// The pause between two lines of a pasted text, in milliseconds. 0 means
    /// the whole text is sent at once.
    pub paste_delay_ms: u64,
}

/// What the view wants the app to do after drawing.
#[derive(Default)]
pub struct ViewOutput {
    /// Bytes the user typed (the app sends them to one or to every terminal).
    pub typed: Vec<u8>,
    /// Bytes that came from the clipboard. A paste goes to every terminal
    /// only when it was asked for with `Ctrl+Shift+Insert`; the original's
    /// help says so: in multi-execution mode the commands are typed to all
    /// terminals, and the paste needs that key.
    pub pasted: Vec<u8>,
    /// Bytes that report the mouse to the program. They belong to the
    /// terminal under the mouse, so they never go to another one.
    pub mouse: Vec<u8>,
    /// The lines of a pasted text, one per line. The app sends them one by one,
    /// waiting `paste_delay_ms` between them.
    pub pasted_lines: Vec<Vec<u8>>,
    /// True when the paste has to go to every open terminal. The original's
    /// Ctrl+Shift+Insert does this.
    pub paste_to_all: bool,
    pub close_tab: bool,
    pub restart: bool,
    pub focused: bool,
}

/// The size of the terminal grid: how many columns and rows of text a pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// The number of columns.
    pub cols: u16,
    /// The number of rows.
    pub rows: u16,
}

/// The grid that fits into `area` when a cell is `cw` pixels wide and `ch`
/// pixels high.
///
/// The count is never below one: a pane that is too small - or not sized at
/// all, while a window is being resized - still has a grid of one cell, so
/// the terminal is never resized to nothing.
pub fn grid_size(area: Rect, cw: f32, ch: f32) -> Grid {
    // A cell size of zero (or a size that is not a number) would divide by
    // zero, so it is replaced by one pixel.
    let cw = if cw.is_finite() && cw > 0.0 { cw } else { 1.0 };
    let ch = if ch.is_finite() && ch > 0.0 { ch } else { 1.0 };
    // An area with a negative size (a pane that is smaller than its padding)
    // and an area that is not a number at all still give one cell.
    let cols = (area.width() / cw).floor().max(1.0) as u16;
    let rows = (area.height() / ch).floor().max(1.0) as u16;
    Grid { cols, rows }
}

/// True when the cursor of a pane that does not have the focus is drawn as a
/// hollow rectangle instead of a solid block.
///
/// The flag is the one the app sets (`ViewState::focused`): the panes of a
/// split screen are told which one the user is typing in, so that pane is
/// the only one with the solid block cursor. It does not depend on the window
/// having the keyboard focus.
pub fn cursor_is_hollow(focused: bool) -> bool {
    !focused
}

/// The colour of the cursor. The hollow cursor of a pane without the focus is
/// dimmer than the solid one of the pane the user types in.
pub fn cursor_color(focused: bool) -> Color32 {
    if focused {
        theme::CURSOR()
    } else {
        theme::CURSOR().gamma_multiply(0.75)
    }
}

/// The area the text of a pane is drawn in: the pane without its padding and,
/// when the scrollbar is drawn, without the scrollbar on the right.
///
/// The area never has a negative size, so a pane that is too narrow for the
/// scrollbar keeps a text area of its own.
fn text_area(full: Rect, scrollbar: bool, scrollbar_w: f32, pad: f32) -> Rect {
    let min = full.min + Vec2::splat(pad);
    let right = full.max.x - pad - if scrollbar { scrollbar_w } else { 0.0 };
    let max = Pos2::new(right.max(min.x), (full.max.y - pad).max(min.y));
    Rect::from_min_max(min, max)
}

/// The thumb of the scrollbar: the part of the track that shows where the
/// screen sits in the history.
///
/// Returns None when there is nothing to scroll, so that no scrollbar is
/// drawn at all. The thumb always stays inside the track.
fn scrollbar_thumb(track: Rect, offset: usize, total_back: usize, rows: u16) -> Option<Rect> {
    if total_back == 0 || track.height() <= 0.0 {
        return None;
    }
    let rows = rows.max(1) as f32;
    let total = total_back as f32 + rows;
    // The thumb is as long as the screen is of the whole history, but it is
    // never longer than the track and never shorter than a pixel.
    let h = (track.height() * rows / total).clamp(1.0, track.height());
    // How far up the history the screen sits: 0 at the newest lines, 1 at the oldest.
    let frac = (total_back.saturating_sub(offset) as f32 / total_back as f32).clamp(0.0, 1.0);
    let y0 = track.min.y + (track.height() - h) * frac;
    Some(Rect::from_min_size(Pos2::new(track.min.x, y0), Vec2::new(track.width(), h)))
}

/// Keeps a cell inside the grid. A selection made in a wider pane must not
/// point outside the screen after the pane was made narrower.
fn clamp_cell(cell: Option<(u16, u16)>, rows: u16, cols: u16) -> Option<(u16, u16)> {
    cell.map(|(r, c)| (r.min(rows.saturating_sub(1)), c.min(cols.saturating_sub(1))))
}

/// Looks for the search text again after the terminal was resized: the rows of
/// the history and the columns of the matches belong to the old layout.
fn refresh_find(parser: &mut vt100::Parser<TerminalEvents>, st: &mut ViewState) {
    if st.find.query.is_empty() {
        return;
    }
    let found = find_in_history(parser, &st.find.query, st.find.case_sensitive);
    st.find.matches = found.into_iter().map(|f| (f.row, f.col)).collect();
    if st.find.current >= st.find.matches.len() {
        st.find.current = st.find.matches.len().saturating_sub(1);
    }
    // The screen has to be scrolled to the match that is shown again.
    st.find.scrolled_to = None;
}

pub fn view(ui: &mut egui::Ui, term: &mut Terminal, st: &mut ViewState, opt: &ViewOptions) -> ViewOutput {
    let mut out = ViewOutput::default();
    // The terminal draws with D2Coding, which is a true monospace font: Latin
    // letters and box drawing are one cell wide and every Hangul syllable is
    // exactly two cells wide, so the grid stays aligned.
    let font = FontId::new(opt.font_px, crate::app::terminal_font_family());
    let (cw, ch) = ui.fonts(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    let cw = cw.max(1.0);
    let ch = ch.max(1.0);
    let scrollbar_w = 14.0;
    let pad = 4.0;

    let full = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(full, Sense::click_and_drag());
    let id = resp.id;

    // How many lines have scrolled off the screen: only then is there
    // something to scroll and a scrollbar to scroll with.
    let total_back = {
        let mut p = term.parser.lock().unwrap();
        scrollback_len(&mut p)
    };
    // The scrollbar gets a place of its own only when the pane is wide
    // enough to keep a column of text next to it.
    let scrollbar = total_back > 0 && full.width() >= scrollbar_w + pad * 2.0 + cw;
    let text_rect = text_area(full, scrollbar, scrollbar_w, pad);

    // The grid of the pane. It is never empty, so the terminal is never
    // resized to nothing, not even while the window is being resized.
    let grid = grid_size(text_rect, cw, ch);
    let cols = grid.cols;
    let rows = grid.rows;
    let resized = term.rows != rows || term.cols != cols;
    term.resize(rows, cols);
    // A selection made in a bigger pane must not point outside the screen.
    st.sel_anchor = clamp_cell(st.sel_anchor, rows, cols);
    st.sel_end = clamp_cell(st.sel_end, rows, cols);

    if resp.clicked() || resp.drag_started() || opt.request_focus {
        resp.request_focus();
    }
    let focused = resp.has_focus();
    out.focused = focused;
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
            )
        });
    }

    let painter = ui.painter_at(full);
    painter.rect_filled(full, 0.0, theme::TERM_BG());

    let cell_at = |pos: Pos2| -> (u16, u16) {
        let c = ((pos.x - text_rect.min.x) / cw).floor().clamp(0.0, (cols - 1) as f32) as u16;
        let r = ((pos.y - text_rect.min.y) / ch).floor().clamp(0.0, (rows - 1) as f32) as u16;
        (r, c)
    };

    // ---- mouse: reporting to the program, selection, paste ----
    let mods = ui.input(|i| i.modifiers);
    let (mouse_mode, mouse_enc) = {
        let p = term.parser.lock().unwrap();
        (p.screen().mouse_protocol_mode(), p.screen().mouse_protocol_encoding())
    };
    // Shift keeps the mouse for the terminal itself (local selection, paste, scrollback).
    let report_mouse = mouse_mode != vt100::MouseProtocolMode::None && !mods.shift && !term.stopped;
    let release_reported = matches!(
        mouse_mode,
        vt100::MouseProtocolMode::PressRelease | vt100::MouseProtocolMode::ButtonMotion | vt100::MouseProtocolMode::AnyMotion
    );
    let drag_reported = matches!(mouse_mode, vt100::MouseProtocolMode::ButtonMotion | vt100::MouseProtocolMode::AnyMotion);
    let any_motion_reported = mouse_mode == vt100::MouseProtocolMode::AnyMotion;
    let mut copy_now = false;

    if mouse_mode != vt100::MouseProtocolMode::None || st.mouse_held.is_some() {
        for ev in ui.input(|i| i.events.clone()) {
            match ev {
                egui::Event::PointerButton { pos, button, pressed, modifiers } => {
                    let Some(code) = button_code(button) else { continue };
                    if pressed {
                        if !report_mouse || !resp.hovered() || !text_rect.contains(pos) {
                            continue;
                        }
                        let (r, c) = cell_at(pos);
                        st.sel_anchor = None;
                        st.sel_end = None;
                        st.mouse_held = Some(code);
                        st.mouse_cell = Some((r, c));
                        if let Some(report) = mouse_report(mouse_mode, mouse_enc, code, r, c, mouse_mods(modifiers), false) {
                            out.mouse.extend(report);
                        }
                    } else if st.mouse_held == Some(code) {
                        // Released even when Shift is now held, so the program never sees a stuck button.
                        st.mouse_held = None;
                        if release_reported {
                            let (r, c) = cell_at(pos);
                            if let Some(report) = mouse_report(mouse_mode, mouse_enc, code, r, c, mouse_mods(modifiers), true) {
                                out.mouse.extend(report);
                            }
                        }
                    }
                }
                egui::Event::PointerMoved(pos) if report_mouse => {
                    let code = match st.mouse_held {
                        Some(b) if drag_reported => Some(b + 32),
                        _ if any_motion_reported && resp.hovered() && text_rect.contains(pos) => Some(3 + 32),
                        _ => None,
                    };
                    if let Some(code) = code {
                        let (r, c) = cell_at(pos);
                        if st.mouse_cell != Some((r, c)) {
                            st.mouse_cell = Some((r, c));
                            if let Some(report) = mouse_report(mouse_mode, mouse_enc, code, r, c, mouse_mods(mods), false) {
                                out.mouse.extend(report);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if resp.clicked() {
        st.sel_anchor = None;
        st.sel_end = None;
    }
    if !report_mouse {
        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                st.sel_anchor = Some(cell_at(p));
                st.sel_end = st.sel_anchor;
            }
        }
        if resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                st.sel_end = Some(cell_at(p));
            }
        }
        if resp.drag_stopped() && opt.copy_on_select {
            copy_now = true;
        }
        // Double-click selects a word, triple-click a line. egui reports the clicks on the same
        // frame as the clear above, so this runs after it and wins.
        if resp.double_clicked() || resp.triple_clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let (r, c) = cell_at(p);
                let (a, b) = if resp.triple_clicked() { (0, cols - 1) } else { word_span(term, r, c, cols) };
                st.sel_anchor = Some((r, a));
                st.sel_end = Some((r, b));
                if opt.copy_on_select {
                    copy_now = true;
                }
            }
        }
    }
    if resp.secondary_clicked() && opt.paste_right_click && !report_mouse && !mods.ctrl && !mods.shift {
        if let Some(text) = read_clipboard() {
            let lines = paste_lines(term.parser.lock().unwrap().screen().bracketed_paste(), &text, opt.paste_delay_ms);
            if lines.is_empty() {
                out.pasted.extend(paste_bytes(term, &text));
            } else {
                out.pasted_lines = lines;
            }
        }
    }

    let mut parser = term.parser.lock().unwrap();
    // The pane was resized: the matches of the search were found in the old
    // layout, so they are looked for again.
    if resized {
        refresh_find(&mut parser, st);
    }
    let alt_screen = parser.screen().alternate_screen();
    if resp.hovered() {
        let dy = ui.input(|i| i.raw_scroll_delta.y);
        if dy != 0.0 {
            st.scroll_acc += dy / ch;
            let lines = st.scroll_acc.trunc() as i32;
            st.scroll_acc -= lines as f32;
            if lines != 0 {
                if report_mouse {
                    // One wheel report per line (xterm buttons 64 up, 65 down), at the pointer's cell.
                    let base: u8 = if lines > 0 { 64 } else { 65 };
                    let pos = resp.hover_pos().unwrap_or(text_rect.min);
                    let (r, c) = cell_at(pos);
                    for _ in 0..lines.unsigned_abs() {
                        if let Some(report) = mouse_report(mouse_mode, mouse_enc, base, r, c, mouse_mods(mods), false) {
                            out.mouse.extend(report);
                        }
                    }
                } else if alt_screen {
                    let key: &[u8] = if lines > 0 { b"\x1b[A" } else { b"\x1b[B" };
                    for _ in 0..(lines.unsigned_abs() * 3).min(30) {
                        out.mouse.extend_from_slice(key);
                    }
                } else {
                    let cur = parser.screen().scrollback() as i64;
                    let next = (cur + lines as i64 * 3).max(0) as usize;
                    parser.screen_mut().set_scrollback(next);
                }
            }
        }
    }

    // ---- keyboard ----
    if focused {
        let events = ui.input(|i| i.events.clone());
        let app_cursor = parser.screen().application_cursor();
        let bracketed = parser.screen().bracketed_paste();
        let kb_mods = ui.input(|i| i.modifiers);
        // Alt+<char> is sent from the Key event; remember the character so that a
        // duplicate Text event (some layouts deliver one as well) is not sent twice.
        let mut alt_sent: Option<char> = None;
        // While a letter is being composed, the IME edits it itself (Backspace
        // turns 력 into 려); the key must not also reach the shell, or it
        // erases the letter typed before.
        let composing = !st.preedit.is_empty()
            || events.iter().any(|e| matches!(e, egui::Event::Ime(egui::ImeEvent::Preedit(t)) if !t.is_empty()));
        for ev in events {
            match ev {
                egui::Event::Text(t) => {
                    let dup = match alt_sent {
                        Some(c) => !t.is_empty() && t.chars().all(|ch| ch == c),
                        None => false,
                    };
                    if dup {
                        alt_sent = None;
                    } else if term.stopped {
                        if t == "r" || t == "R" {
                            out.restart = true;
                        }
                    } else if !(kb_mods.alt && !kb_mods.ctrl) {
                        // Alt+key arrives as a Key event and key_bytes already sends ESC+key; its text
                        // must not be typed again. Ctrl+Alt (AltGr) text is kept.
                        out.typed.extend_from_slice(t.as_bytes());
                    }
                }
                egui::Event::Copy => {
                    if st.sel_anchor.is_some() && st.sel_end.is_some() {
                        copy_now = true;
                    } else if !(kb_mods.ctrl && kb_mods.shift) {
                        // Ctrl+Shift+C is a copy shortcut: it must not send ^C.
                        out.typed.push(0x03);
                    }
                }
                // The Hangul IME (and other input methods) sends the letter
                // being composed as a preedit and the finished letter as a commit.
                egui::Event::Ime(ime) => {
                    if let Some(t) = ime_event(&mut st.preedit, ime) {
                        if !term.stopped {
                            out.typed.extend_from_slice(t.as_bytes());
                        }
                    }
                }
                egui::Event::Cut => out.typed.push(0x18),
                egui::Event::Paste(t) => {
                    // A paste comes from the clipboard, so it is not a
                    // keystroke: it does not follow the multi-execution mode.
                    if bracketed {
                        out.pasted.extend_from_slice(b"\x1b[200~");
                        out.pasted.extend_from_slice(t.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
                        out.pasted.extend_from_slice(b"\x1b[201~");
                    } else {
                        out.pasted.extend_from_slice(t.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
                    }
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    if term.stopped {
                        if key == egui::Key::Enter {
                            out.close_tab = true;
                        }
                        continue;
                    }
                    if ime_owns_key(key, composing) {
                        continue;
                    }
                    if modifiers.shift && key == egui::Key::PageUp {
                        let cur = parser.screen().scrollback();
                        parser.screen_mut().set_scrollback(cur + rows as usize / 2);
                        continue;
                    }
                    if modifiers.shift && key == egui::Key::PageDown {
                        let cur = parser.screen().scrollback();
                        parser.screen_mut().set_scrollback(cur.saturating_sub(rows as usize / 2));
                        continue;
                    }
                    // Ctrl+Shift+C copies the selection, Ctrl+Shift+V pastes the
                    // clipboard. Neither may send ^C / ^V to the shell.
                    if modifiers.ctrl && modifiers.shift {
                        match key {
                            egui::Key::C => {
                                if st.sel_anchor.is_some() && st.sel_end.is_some() {
                                    copy_now = true;
                                }
                                continue;
                            }
                            egui::Key::V => {
                                if let Some(text) = read_clipboard() {
                                    let lines = paste_lines(bracketed, &text, opt.paste_delay_ms);
                                    if lines.is_empty() {
                                        out.pasted.extend(paste_bytes_bracketed(&text, bracketed));
                                    } else {
                                        out.pasted_lines = lines;
                                    }
                                }
                                continue;
                            }
                            // Ctrl+Shift+M turns multi-execution mode on and off.
                            // The program handles it, so it must never reach
                            // the shell as a key.
                            egui::Key::M => {
                                continue;
                            }
                            // Ctrl+Shift+Insert pastes into every open terminal.
                            egui::Key::Insert => {
                                if let Some(text) = read_clipboard() {
                                    out.paste_to_all = true;
                                    let lines = paste_lines(bracketed, &text, opt.paste_delay_ms);
                                    if lines.is_empty() {
                                        out.pasted.extend(paste_bytes_bracketed(&text, bracketed));
                                    } else {
                                        out.pasted_lines = lines;
                                    }
                                }
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Some(bytes) = key_bytes(key, modifiers, app_cursor, opt.backspace_ctrl_h) {
                        if modifiers.alt && !modifiers.ctrl {
                            alt_sent = alt_meta_char(key, modifiers.shift);
                        }
                        out.typed.extend(bytes);
                    }
                }
                _ => {}
            }
        }
    }
    if !out.typed.is_empty() || !out.pasted.is_empty() || !out.mouse.is_empty() {
        parser.screen_mut().set_scrollback(0);
        st.sel_anchor = None;
        st.sel_end = None;
    }

    let screen = parser.screen();
    // A selection is any anchor/end pair, so a one-cell word (double-click) is shown and copied too.
    let (sel_a, sel_b) = match (st.sel_anchor, st.sel_end) {
        (Some(a), Some(b)) => {
            if a <= b {
                (Some(a), Some(b))
            } else {
                (Some(b), Some(a))
            }
        }
        _ => (None, None),
    };
    if copy_now {
        if let (Some(a), Some(b)) = (sel_a, sel_b) {
            let text = screen.contents_between(a.0, a.1, b.0, b.1 + 1);
            ui.ctx().copy_text(text);
        }
    }

    // ---- draw cells ----
    let in_sel = |r: u16, c: u16| -> bool {
        match (sel_a, sel_b) {
            (Some(a), Some(b)) => (r, c) >= a && (r, c) <= b,
            _ => false,
        }
    };
    // The text is drawn inside the text area only, so that it never reaches
    // into the scrollbar on the right.
    let text_painter = painter.with_clip_rect(text_rect);
    for r in 0..rows {
        let y = text_rect.min.y + r as f32 * ch;
        let mut run = String::new();
        let mut run_x = 0.0;
        let mut run_style: Option<(Color32, bool)> = None;
        let flush = |run: &mut String, run_x: f32, style: Option<(Color32, bool)>| {
            if run.trim().is_empty() {
                run.clear();
                return;
            }
            if let Some((color, underline)) = style {
                // Each character is placed on its own cell. egui rounds the
                // position of every glyph in a laid-out string to a whole
                // pixel, so a long run drawn in one piece drifts away from
                // the grid (and the cursor ends up on the last character).
                for (i, chr) in run.chars().enumerate() {
                    if chr != ' ' {
                        let mut buf = [0u8; 4];
                        text_painter.text(
                            Pos2::new(run_x + i as f32 * cw, y),
                            egui::Align2::LEFT_TOP,
                            chr.encode_utf8(&mut buf),
                            font.clone(),
                            color,
                        );
                    }
                }
                if underline {
                    let w = run.chars().count() as f32 * cw;
                    text_painter.line_segment(
                        [Pos2::new(run_x, y + ch - 1.5), Pos2::new(run_x + w, y + ch - 1.5)],
                        Stroke::new(1.0f32, color),
                    );
                }
            }
            run.clear();
        };
        let mut c = 0u16;
        while c < cols {
            let x = text_rect.min.x + c as f32 * cw;
            let Some(cell) = screen.cell(r, c) else {
                c += 1;
                continue;
            };
            if cell.is_wide_continuation() {
                c += 1;
                continue;
            }
            let width = if cell.is_wide() { 2 } else { 1 };
            let (mut fg, mut bg) = (
                theme::term_color(cell.fgcolor(), true, cell.bold()),
                theme::term_color(cell.bgcolor(), false, false),
            );
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
                if bg == Color32::TRANSPARENT {
                    bg = theme::TERM_FG();
                }
                if fg == Color32::TRANSPARENT {
                    fg = theme::TERM_BG();
                }
            }
            if in_sel(r, c) {
                bg = theme::SELECTION();
            }
            if bg != Color32::TRANSPARENT {
                text_painter.rect_filled(
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(cw * width as f32, ch)),
                    0.0,
                    bg,
                );
            }
            let contents = cell.contents();
            let style = Some((fg, cell.underline()));
            let simple = width == 1 && (contents.is_empty() || (contents.len() == 1 && contents.is_ascii()));
            if simple {
                if run_style != style && !run.is_empty() {
                    flush(&mut run, run_x, run_style);
                }
                if run.is_empty() {
                    run_x = x;
                    run_style = style;
                }
                run.push_str(if contents.is_empty() { " " } else { &contents });
            } else {
                flush(&mut run, run_x, run_style);
                run_style = None;
                // Wide or non-ASCII glyphs are placed on their own cell, centred.
                let cell_w = cw * width as f32;
                text_painter.text(
                    Pos2::new(x + cell_w / 2.0, y),
                    egui::Align2::CENTER_TOP,
                    contents,
                    font.clone(),
                    fg,
                );
            }
            c += width;
        }
        flush(&mut run, run_x, run_style);
    }

    // ---- cursor ----
    if screen.scrollback() == 0 && !screen.hide_cursor() && !term.stopped {
        let (cr, cc) = screen.cursor_position();
        if cr < rows && cc < cols {
            let p = Pos2::new(text_rect.min.x + cc as f32 * cw, text_rect.min.y + cr as f32 * ch);
            let r = Rect::from_min_size(p, Vec2::new(cw, ch));
            if cursor_is_hollow(st.focused) {
                // A pane that does not have the focus shows an empty
                // rectangle in a dimmer colour, so the pane the user types in
                // is the one that stands out.
                painter.rect_stroke(
                    r.shrink(0.5),
                    0.0,
                    Stroke::new(1.0f32, cursor_color(st.focused)),
                    egui::StrokeKind::Inside,
                );
            } else {
                painter.rect_filled(r, 0.0, cursor_color(st.focused));
                if let Some(cell) = screen.cell(cr, cc) {
                    let s = cell.contents();
                    if !s.is_empty() {
                        painter.text(p, egui::Align2::LEFT_TOP, s, font.clone(), theme::TERM_BG());
                    }
                }
            }
        }
    }

    // ---- input method ----
    // egui only lets Windows turn the IME on (the Hangul/English key) while a
    // widget asks for it, so the terminal with the focus asks every frame and
    // tells it where the cursor is, for the IME's candidate window.
    if focused && !term.stopped {
        let (cr, cc) = screen.cursor_position();
        let p = Pos2::new(
            text_rect.min.x + cc.min(cols.saturating_sub(1)) as f32 * cw,
            text_rect.min.y + cr.min(rows.saturating_sub(1)) as f32 * ch,
        );
        let cursor_rect = Rect::from_min_size(p, Vec2::new(cw, ch));
        ui.ctx().output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect: text_rect, cursor_rect }));
        // The letter being composed is drawn over the cursor, underlined,
        // until the IME commits it and the shell echoes it back.
        if !st.preedit.is_empty() && screen.scrollback() == 0 {
            let w = cw * preedit_cells(&st.preedit) as f32;
            let r = Rect::from_min_size(p, Vec2::new(w, ch));
            painter.rect_filled(r, 0.0, theme::TERM_BG());
            painter.text(p, egui::Align2::LEFT_TOP, &st.preedit, font.clone(), theme::TERM_FG());
            painter.line_segment(
                [Pos2::new(r.min.x, r.max.y - 1.0), Pos2::new(r.max.x, r.max.y - 1.0)],
                Stroke::new(1.0f32, cursor_color(true)),
            );
        }
    } else {
        st.preedit.clear();
    }

    // ---- scrollbar ----
    // The scrollbar is only drawn when there is something to scroll, and it
    // stays on the right of the pane, next to the text and never over it.
    let offset = screen.scrollback();
    drop(parser);
    if scrollbar {
        let track = Rect::from_min_max(
            Pos2::new(full.max.x - scrollbar_w + 3.0, full.min.y + 2.0),
            Pos2::new(full.max.x - 3.0, full.max.y - 2.0),
        );
        if let Some(thumb) = scrollbar_thumb(track, offset, total_back, rows) {
            painter.rect_filled(thumb, 3.0, theme::SCROLL_THUMB);
        }
    }
    out
}

fn read_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

fn paste_bytes(term: &Terminal, text: &str) -> Vec<u8> {
    let bracketed = term.parser.lock().unwrap().screen().bracketed_paste();
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    let mut v = Vec::new();
    if bracketed {
        v.extend_from_slice(b"\x1b[200~");
    }
    v.extend_from_slice(body.as_bytes());
    if bracketed {
        v.extend_from_slice(b"\x1b[201~");
    }
    v
}

/// The lines of a pasted text, ready to be sent one by one.
///
/// The original's own help says the paste delay is "a line delay for paste
/// operations": the text is sent line by line with a pause between the lines.
/// When the delay is 0 the whole text goes out at once and this returns
/// nothing, so the caller sends it in one piece.
pub fn paste_lines(bracketed: bool, text: &str, delay_ms: u64) -> Vec<Vec<u8>> {
    if delay_ms == 0 {
        return Vec::new();
    }
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    let mut lines: Vec<Vec<u8>> = Vec::new();
    for line in body.split('\r') {
        let mut v = Vec::new();
        if bracketed {
            v.extend_from_slice(b"\x1b[200~");
        }
        v.extend_from_slice(line.as_bytes());
        v.push(b'\r');
        if bracketed {
            v.extend_from_slice(b"\x1b[201~");
        }
        lines.push(v);
    }
    // A text that ends with a line break leaves an empty last piece; it is dropped.
    if body.ends_with('\r') {
        lines.pop();
    }
    lines
}

/// The character an Alt (Meta) press sends after its ESC prefix.
/// `Alt+b` sends ESC "b", `Alt+Shift+b` sends ESC "B".
fn alt_meta_char(key: egui::Key, shift: bool) -> Option<char> {
    use egui::Key::*;
    let name = key.name();
    if name.len() == 1 {
        let ch = name.chars().next()?;
        if ch.is_ascii_alphabetic() {
            // egui names the letter keys in upper case; unshifted Alt sends the lower case one.
            return Some(if shift { ch.to_ascii_uppercase() } else { ch.to_ascii_lowercase() });
        }
        if ch.is_ascii_digit() {
            return Some(ch);
        }
    }
    // Space and punctuation have longer names, so they are mapped by key (US layout).
    let (plain, shifted) = match key {
        Space => (' ', ' '),
        Backtick => ('`', '~'),
        Minus => ('-', '_'),
        Equals => ('=', '+'),
        OpenBracket => ('[', '{'),
        CloseBracket => (']', '}'),
        Backslash => ('\\', '|'),
        Semicolon => (';', ':'),
        Quote => ('\'', '"'),
        Comma => (',', '<'),
        Period => ('.', '>'),
        Slash => ('/', '?'),
        _ => return None,
    };
    Some(if shift { shifted } else { plain })
}

/// Paste bytes for `text`, wrapped in bracketed-paste markers when the
/// terminal asked for them. `paste_bytes` does the same but locks the parser,
/// which the keyboard path cannot do: it already holds that lock.
fn paste_bytes_bracketed(text: &str, bracketed: bool) -> Vec<u8> {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    let mut v = Vec::new();
    if bracketed {
        v.extend_from_slice(b"\x1b[200~");
    }
    v.extend_from_slice(body.as_bytes());
    if bracketed {
        v.extend_from_slice(b"\x1b[201~");
    }
    v
}

/// Xterm button code for a pointer button, or None for buttons the protocol has no code for.
fn button_code(button: egui::PointerButton) -> Option<u8> {
    match button {
        egui::PointerButton::Primary => Some(0),
        egui::PointerButton::Middle => Some(1),
        egui::PointerButton::Secondary => Some(2),
        _ => None,
    }
}

/// Xterm modifier bits (shift 4, alt 8, ctrl 16) for a mouse report.
fn mouse_mods(m: egui::Modifiers) -> u8 {
    (m.shift as u8) * 4 + (m.alt as u8) * 8 + (m.ctrl as u8) * 16
}

/// Encodes one mouse report. `button` is the xterm button code (0 left, 1 middle, 2 right,
/// 64/65 wheel up/down, 32 + n motion) without the modifier bits; `mods` carries them
/// separately (shift 4, alt 8, ctrl 16). `row` and `col` are 0-based cells. `release` reports
/// the button coming up. None when the program did not ask for mouse reports.
fn mouse_report(
    mode: vt100::MouseProtocolMode,
    enc: vt100::MouseProtocolEncoding,
    button: u8,
    row: u16,
    col: u16,
    mods: u8,
    release: bool,
) -> Option<Vec<u8>> {
    if mode == vt100::MouseProtocolMode::None {
        return None;
    }
    // Coordinates are 1-based on the wire.
    let (col, row) = (col as u32 + 1, row as u32 + 1);
    match enc {
        vt100::MouseProtocolEncoding::Sgr => {
            let end = if release { 'm' } else { 'M' };
            let button = button | mods;
            Some(format!("\x1b[<{button};{col};{row}{end}").into_bytes())
        }
        _ => {
            // Default packs each value into one byte after +32, so coordinates stop at 223.
            // Utf8 writes the same +32 values as UTF-8, which allows larger coordinates.
            // A release reports button 3, but keeps the modifier bits.
            let utf8 = matches!(enc, vt100::MouseProtocolEncoding::Utf8);
            let limit = if utf8 { 2015 } else { 223 };
            let b = (if release { 3 } else { button }) | mods;
            let mut v = b"\x1b[M".to_vec();
            for value in [32 + b as u32, 32 + col.min(limit), 32 + row.min(limit)] {
                if utf8 {
                    let mut buf = [0u8; 4];
                    v.extend_from_slice(char::from_u32(value).unwrap_or('?').encode_utf8(&mut buf).as_bytes());
                } else {
                    v.push(value.min(255) as u8);
                }
            }
            Some(v)
        }
    }
}

/// Characters that make up a word for double-click selection: a run of
/// non-space characters, minus the brackets and quotes that end a word.
fn is_word_char(ch: char) -> bool {
    !ch.is_whitespace() && !"()[]{}<>\"'`".contains(ch)
}

/// Column span (inclusive) of the word run that contains `col` on `row`.
fn word_span(term: &Terminal, row: u16, col: u16, cols: u16) -> (u16, u16) {
    let p = term.parser.lock().unwrap();
    let s = p.screen();
    let mut word = vec![false; cols as usize];
    for c in 0..cols as usize {
        let is_word = match s.cell(row, c as u16) {
            // The second half of a wide character belongs to the same word as its first half.
            Some(cell) if cell.is_wide_continuation() => c > 0 && word[c - 1],
            Some(cell) => cell.contents().chars().next().map_or(false, is_word_char),
            None => false,
        };
        word[c] = is_word;
    }
    word_run(&word, col as usize)
}

/// Inclusive column span of the run of `true` cells that contains `col`. A cell that is not a
/// word character selects only itself.
fn word_run(word: &[bool], col: usize) -> (u16, u16) {
    if !word.get(col).copied().unwrap_or(false) {
        return (col as u16, col as u16);
    }
    let (mut a, mut b) = (col, col);
    while a > 0 && word[a - 1] {
        a -= 1;
    }
    while b + 1 < word.len() && word[b + 1] {
        b += 1;
    }
    (a as u16, b as u16)
}

/// Bytes an xterm sends for a key press.
fn key_bytes(key: egui::Key, m: egui::Modifiers, app_cursor: bool, backspace_ctrl_h: bool) -> Option<Vec<u8>> {
    use egui::Key::*;
    // xterm modifier parameter: 1 + shift + 2*alt + 4*ctrl.
    let n = 1 + (m.shift as u8) + 2 * (m.alt as u8) + 4 * (m.ctrl as u8);
    let csi_mod = |final_byte: char| -> Vec<u8> {
        if n > 1 {
            format!("\x1b[1;{n}{final_byte}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    };
    // Tilde keys (Insert, Delete, PageUp/Down, F5-F12): "\x1b[<code>~",
    // with a modifier "\x1b[<code>;<n>~".
    let tilde = |code: u8| -> Vec<u8> {
        if n > 1 {
            format!("\x1b[{code};{n}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };
    // F1-F4: "\x1bOP".."\x1bOS", with a modifier "\x1b[1;<n>P".."\x1b[1;<n>S".
    let f1_f4 = |final_byte: char| -> Vec<u8> {
        if n > 1 {
            format!("\x1b[1;{n}{final_byte}").into_bytes()
        } else {
            format!("\x1bO{final_byte}").into_bytes()
        }
    };
    let b: Vec<u8> = match key {
        Enter => b"\r".to_vec(),
        Backspace => {
            // Default: plain is DEL (0x7f), Ctrl is BS (0x08); backspace_ctrl_h swaps them.
            // Alt+Backspace is ESC followed by that byte.
            let byte = if m.ctrl != backspace_ctrl_h { 0x08 } else { 0x7f };
            if m.alt {
                vec![0x1b, byte]
            } else {
                vec![byte]
            }
        }
        Tab => {
            if m.shift {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        Escape => b"\x1b".to_vec(),
        ArrowUp => csi_mod('A'),
        ArrowDown => csi_mod('B'),
        ArrowRight => csi_mod('C'),
        ArrowLeft => csi_mod('D'),
        Home => csi_mod('H'),
        End => csi_mod('F'),
        Insert => tilde(2),
        Delete => tilde(3),
        PageUp => tilde(5),
        PageDown => tilde(6),
        F1 => f1_f4('P'),
        F2 => f1_f4('Q'),
        F3 => f1_f4('R'),
        F4 => f1_f4('S'),
        F5 => tilde(15),
        F6 => tilde(17),
        F7 => tilde(18),
        F8 => tilde(19),
        F9 => tilde(20),
        F10 => tilde(21),
        F11 => tilde(23),
        F12 => tilde(24),
        Space if m.ctrl && !m.alt => vec![0],
        // Alt (Meta) + a printable key sends ESC followed by the character.
        _ if m.alt && !m.ctrl => {
            let c = alt_meta_char(key, m.shift)?;
            let mut v = vec![0x1b];
            v.extend_from_slice(c.to_string().as_bytes());
            v
        }
        _ if m.ctrl && !m.alt => {
            let name = key.name();
            let ch = name.chars().next()?;
            if name.len() == 1 && ch.is_ascii_alphabetic() {
                vec![(ch.to_ascii_uppercase() as u8) - b'A' + 1]
            } else {
                match key {
                    OpenBracket => vec![0x1b],
                    Backslash => vec![0x1c],
                    CloseBracket => vec![0x1d],
                    Num2 => vec![0x00], // Ctrl+2 / Ctrl+@
                    Slash => vec![0x1f], // Ctrl+/ / Ctrl+_
                    Num6 => vec![0x1e], // Ctrl+6 / Ctrl+^
                    _ => return None,
                }
            }
        }
        _ => return None,
    };
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens a real serial port twice in a row: the second open only works when
    /// closing the first terminal gave the port back. Needs a port, so it runs
    /// only with `SHELLSTATION_SERIAL_PROBE=COM1 cargo test serial_port -- --ignored`.
    #[test]
    #[ignore]
    fn serial_port_opens_again_after_the_tab_is_closed() {
        let port = std::env::var("SHELLSTATION_SERIAL_PROBE").expect("set SHELLSTATION_SERIAL_PROBE");
        let spec = LaunchSpec::serial(crate::serial::SerialConfig::new(&port));
        for round in 0..3 {
            let mut t = Terminal::spawn(&spec, 24, 80, 100, egui::Context::default(), )
                .unwrap_or_else(|e| panic!("round {round}: {e}"));
            t.write(b"\r");
            assert!(!t.poll_stopped(), "a quiet port is not the end of the session");
            assert_eq!(t.exit_code(), None);
            drop(t);
        }
        // Two tabs cannot hold one port at the same time.
        let first = Terminal::spawn(&spec, 24, 80, 100, egui::Context::default()).unwrap();
        let second = Terminal::spawn(&spec, 24, 80, 100, egui::Context::default());
        assert!(second.is_err(), "the port is already open");
        let e = second.err().unwrap();
        assert!(e.contains("쓰고 있습니다"), "{e}");
        drop(first);
    }

    #[test]
    fn runs_a_program_and_reads_its_screen() {
        let spec = LaunchSpec::program("cmd.exe".into(), vec!["/c".into(), "echo hello-from-pty".into()]);
        let mut t = Terminal::spawn(&spec, 24, 80, 1000, egui::Context::default()).expect("spawn");
        let mut seen = false;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if t.parser.lock().unwrap().screen().contents().contains("hello-from-pty") {
                seen = true;
                break;
            }
        }
        assert!(seen, "output never reached the screen");
        for _ in 0..100 {
            if t.poll_stopped() || t.stopped {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(t.stopped);
        assert!(t.parser.lock().unwrap().screen().contents().contains("세션이 종료되었습니다"));
    }

    fn mods(alt: bool, ctrl: bool, shift: bool) -> egui::Modifiers {
        egui::Modifiers { alt, ctrl, shift, ..Default::default() }
    }

    #[test]
    fn alt_key_sends_escape_then_the_character() {
        // Alt+<printable> sends ESC followed by the character.
        assert_eq!(key_bytes(egui::Key::B, mods(true, false, false), false, false), Some(b"\x1bb".to_vec()));
        assert_eq!(key_bytes(egui::Key::B, mods(true, false, true), false, false), Some(b"\x1bB".to_vec()));
        assert_eq!(key_bytes(egui::Key::Num1, mods(true, false, false), false, false), Some(b"\x1b1".to_vec()));
        // Without Alt a plain key sends only the character (via the Text event, not here).
        assert_eq!(key_bytes(egui::Key::B, mods(false, false, false), false, false), None);
    }

    #[test]
    fn alt_arrows_keep_the_csi_modifier_form() {
        assert_eq!(key_bytes(egui::Key::ArrowUp, mods(true, false, false), false, false), Some(b"\x1b[1;3A".to_vec()));
        assert_eq!(key_bytes(egui::Key::ArrowLeft, mods(true, false, false), false, false), Some(b"\x1b[1;3D".to_vec()));
        assert_eq!(key_bytes(egui::Key::ArrowUp, mods(false, false, false), false, false), Some(b"\x1b[A".to_vec()));
    }

    #[test]
    fn ctrl_sends_the_missing_control_codes() {
        let ctrl = mods(false, true, false);
        assert_eq!(key_bytes(egui::Key::Num2, ctrl, false, false), Some(vec![0x00])); // Ctrl+2 and Ctrl+@
        assert_eq!(key_bytes(egui::Key::Slash, ctrl, false, false), Some(vec![0x1f])); // Ctrl+/ and Ctrl+_
        assert_eq!(key_bytes(egui::Key::Num6, ctrl, false, false), Some(vec![0x1e])); // Ctrl+6 and Ctrl+^
        // With Shift the same key is still the same control code (Ctrl+@, Ctrl+_, Ctrl+^).
        let ctrl_shift = mods(false, true, true);
        assert_eq!(key_bytes(egui::Key::Num2, ctrl_shift, false, false), Some(vec![0x00]));
        assert_eq!(key_bytes(egui::Key::Slash, ctrl_shift, false, false), Some(vec![0x1f]));
        assert_eq!(key_bytes(egui::Key::Num6, ctrl_shift, false, false), Some(vec![0x1e]));
        // The keys that already worked keep working.
        assert_eq!(key_bytes(egui::Key::A, ctrl, false, false), Some(vec![0x01]));
        assert_eq!(key_bytes(egui::Key::OpenBracket, ctrl, false, false), Some(vec![0x1b]));
        assert_eq!(key_bytes(egui::Key::Backslash, ctrl, false, false), Some(vec![0x1c]));
        assert_eq!(key_bytes(egui::Key::CloseBracket, ctrl, false, false), Some(vec![0x1d]));
    }

    #[test]
    fn function_and_tilde_keys_use_the_xterm_modifier_form() {
        // F1-F4: SS3 without a modifier, CSI with one.
        assert_eq!(key_bytes(egui::Key::F1, mods(false, false, false), false, false), Some(b"\x1bOP".to_vec()));
        assert_eq!(key_bytes(egui::Key::F4, mods(false, false, false), false, false), Some(b"\x1bOS".to_vec()));
        assert_eq!(key_bytes(egui::Key::F1, mods(false, false, true), false, false), Some(b"\x1b[1;2P".to_vec()));
        assert_eq!(key_bytes(egui::Key::F3, mods(true, false, false), false, false), Some(b"\x1b[1;3R".to_vec()));
        assert_eq!(key_bytes(egui::Key::F4, mods(false, true, false), false, false), Some(b"\x1b[1;5S".to_vec()));
        // Tilde keys.
        assert_eq!(key_bytes(egui::Key::F5, mods(false, false, false), false, false), Some(b"\x1b[15~".to_vec()));
        assert_eq!(key_bytes(egui::Key::F5, mods(false, true, false), false, false), Some(b"\x1b[15;5~".to_vec()));
        assert_eq!(key_bytes(egui::Key::F12, mods(false, false, true), false, false), Some(b"\x1b[24;2~".to_vec()));
        assert_eq!(key_bytes(egui::Key::Insert, mods(false, false, true), false, false), Some(b"\x1b[2;2~".to_vec()));
        assert_eq!(key_bytes(egui::Key::Delete, mods(true, false, false), false, false), Some(b"\x1b[3;3~".to_vec()));
        assert_eq!(key_bytes(egui::Key::PageUp, mods(false, false, false), false, false), Some(b"\x1b[5~".to_vec()));
        assert_eq!(key_bytes(egui::Key::PageDown, mods(false, false, true), false, false), Some(b"\x1b[6;2~".to_vec()));
    }

    #[test]
    fn home_and_end_stay_ss3_in_app_cursor_mode() {
        assert_eq!(key_bytes(egui::Key::Home, mods(false, false, false), true, false), Some(b"\x1bOH".to_vec()));
        assert_eq!(key_bytes(egui::Key::End, mods(false, false, false), true, false), Some(b"\x1bOF".to_vec()));
        assert_eq!(key_bytes(egui::Key::Home, mods(false, false, false), false, false), Some(b"\x1b[H".to_vec()));
        assert_eq!(key_bytes(egui::Key::End, mods(false, false, false), false, false), Some(b"\x1b[F".to_vec()));
    }

    #[test]
    fn backspace_setting_swaps_the_two_codes() {
        let plain = mods(false, false, false);
        let ctrl = mods(false, true, false);
        // Off (default): Backspace sends DEL (0x7f), Ctrl+Backspace sends BS (0x08).
        assert_eq!(key_bytes(egui::Key::Backspace, plain, false, false), Some(vec![0x7f]));
        assert_eq!(key_bytes(egui::Key::Backspace, ctrl, false, false), Some(vec![0x08]));
        // On ("Backspace sends ^H"): the two codes are swapped.
        assert_eq!(key_bytes(egui::Key::Backspace, plain, false, true), Some(vec![0x08]));
        assert_eq!(key_bytes(egui::Key::Backspace, ctrl, false, true), Some(vec![0x7f]));
    }

    #[test]
    fn key_cases_from_the_api_contract() {
        let none = mods(false, false, false);
        assert_eq!(key_bytes(egui::Key::X, mods(true, false, false), false, false), Some(b"\x1bx".to_vec()));
        assert_eq!(key_bytes(egui::Key::X, mods(true, false, true), false, false), Some(b"\x1bX".to_vec()));
        assert_eq!(key_bytes(egui::Key::C, mods(false, true, false), false, false), Some(vec![0x03]));
        assert_eq!(key_bytes(egui::Key::ArrowUp, none, true, false), Some(b"\x1bOA".to_vec()));
        // Alt+Backspace is ESC plus the backspace byte, which follows the setting.
        assert_eq!(key_bytes(egui::Key::Backspace, mods(true, false, false), false, false), Some(vec![0x1b, 0x7f]));
        assert_eq!(key_bytes(egui::Key::Backspace, mods(true, false, false), false, true), Some(vec![0x1b, 0x08]));
        // Ctrl+Alt (AltGr) is left to Event::Text.
        assert_eq!(key_bytes(egui::Key::Q, mods(true, true, false), false, false), None);
    }

    #[test]
    fn alt_punctuation_and_space_use_us_symbols() {
        assert_eq!(key_bytes(egui::Key::Period, mods(true, false, false), false, false), Some(b"\x1b.".to_vec()));
        assert_eq!(key_bytes(egui::Key::Comma, mods(true, false, true), false, false), Some(b"\x1b<".to_vec()));
        assert_eq!(key_bytes(egui::Key::Slash, mods(true, false, true), false, false), Some(b"\x1b?".to_vec()));
        assert_eq!(key_bytes(egui::Key::Space, mods(true, false, false), false, false), Some(b"\x1b ".to_vec()));
    }

    #[test]
    fn sgr_mouse_report_press_and_release() {
        use vt100::MouseProtocolEncoding::Sgr;
        use vt100::MouseProtocolMode::Press;
        // The cell (row 0, column 0) is 1;1 on the wire.
        assert_eq!(mouse_report(Press, Sgr, 0, 0, 0, 0, false), Some(b"\x1b[<0;1;1M".to_vec()));
        assert_eq!(mouse_report(Press, Sgr, 0, 0, 0, 0, true), Some(b"\x1b[<0;1;1m".to_vec()));
        // Right button at row 1, column 9 (0-based) is 2;10;2.
        assert_eq!(mouse_report(Press, Sgr, 2, 1, 9, 0, false), Some(b"\x1b[<2;10;2M".to_vec()));
        // Modifier bits (shift 4, alt 8, ctrl 16) ride along with the button code.
        assert_eq!(mouse_report(Press, Sgr, 64, 0, 0, 16, false), Some(b"\x1b[<80;1;1M".to_vec()));
        assert_eq!(mouse_report(Press, Sgr, 0, 0, 0, 4 + 8 + 16, false), Some(b"\x1b[<28;1;1M".to_vec()));
    }

    #[test]
    fn default_mouse_report_packs_one_byte_per_value() {
        use vt100::MouseProtocolEncoding::Default;
        use vt100::MouseProtocolMode::Press;
        // Row 9, column 4 (0-based) is 5 and 10, each sent as its value + 32.
        assert_eq!(mouse_report(Press, Default, 0, 9, 4, 0, false), Some(vec![0x1b, b'[', b'M', 32, 37, 42]));
        // A release reports button 3 (32 + 3 = 35).
        assert_eq!(mouse_report(Press, Default, 0, 9, 4, 0, true), Some(vec![0x1b, b'[', b'M', 35, 37, 42]));
        // A release keeps the modifier bits: button 3 + ctrl 16 = 19 (32 + 19 = 51).
        assert_eq!(mouse_report(Press, Default, 0, 9, 4, 16, true), Some(vec![0x1b, b'[', b'M', 51, 37, 42]));
        // Coordinates stop at 223 so the byte stays within 255.
        assert_eq!(mouse_report(Press, Default, 0, 0, 500, 0, false).unwrap()[4], 255);
    }

    #[test]
    fn utf8_mouse_report_encodes_large_coordinates() {
        use vt100::MouseProtocolEncoding::Utf8;
        use vt100::MouseProtocolMode::Press;
        // Column 199 is 1-based 200, so the value 232 (U+00E8) is sent as C3 A8.
        assert_eq!(
            mouse_report(Press, Utf8, 0, 0, 199, 0, false),
            Some(vec![0x1b, b'[', b'M', 32, 0xC3, 0xA8, 33])
        );
    }

    #[test]
    fn no_mouse_report_without_a_mouse_protocol() {
        // The program never asked for mouse reports, so nothing is encoded.
        assert_eq!(
            mouse_report(vt100::MouseProtocolMode::None, vt100::MouseProtocolEncoding::Sgr, 0, 0, 0, 0, false),
            None
        );
    }

    #[test]
    fn word_characters_are_non_space_except_brackets_and_quotes() {
        // A word is a run of non-space characters; the brackets and quotes end it.
        assert!(is_word_char('a') && is_word_char('7') && is_word_char('/'));
        assert!(is_word_char(',') && is_word_char('=') && is_word_char('+'));
        assert!(!is_word_char(' ') && !is_word_char('\t'));
        for c in "()[]{}<>\"'`".chars() {
            assert!(!is_word_char(c), "{c:?} must not be part of a word");
        }
        // "a,b" is one word, "a(b" is two.
        let cells: Vec<bool> = "a,b".chars().map(is_word_char).collect();
        assert_eq!(word_run(&cells, 0), (0, 2));
        let cells: Vec<bool> = "a(b".chars().map(is_word_char).collect();
        assert_eq!(word_run(&cells, 0), (0, 0));
        assert_eq!(word_run(&cells, 2), (2, 2));
    }

    #[test]
    fn word_selection_spans_word_characters() {
        let word = [false, true, true, true, false];
        assert_eq!(word_run(&word, 2), (1, 3));
        // A cell that is not a word character selects only itself.
        assert_eq!(word_run(&word, 0), (0, 0));
        assert!(is_word_char('a') && is_word_char('7') && is_word_char('가'));
        assert!(is_word_char('/') && is_word_char('-') && is_word_char('%'));
        assert!(!is_word_char(' ') && !is_word_char('('));
    }

    // OpenSSH 10 output of the real case: the key of a server on port 10022 changed.
    const SSH_HOST_KEY_CHANGED: &str = "\
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
The fingerprint for the ED25519 key sent by the remote host is
SHA256:0FhV8kQ2sT1uY7bE3nR5xW9pL2mC4vB6dF8gH0jK1lM.
Please contact the system administrator to add new host key.
Host key for [203.0.113.10]:10022 has changed and you have requested strict checking.
Host key verification failed.";

    #[test]
    fn parses_the_openssh_host_key_changed_warning() {
        let hkc = host_key_changed(SSH_HOST_KEY_CHANGED).expect("the warning is recognised");
        // The host is written the way OpenSSH writes it, brackets included.
        assert_eq!(hkc.host_spec, "[203.0.113.10]:10022");
        assert_eq!(hkc.key_type, "ED25519");
        // OpenSSH ends the sentence with a period; the fingerprint itself has none.
        assert_eq!(hkc.fingerprint, "SHA256:0FhV8kQ2sT1uY7bE3nR5xW9pL2mC4vB6dF8gH0jK1lM");
    }

    #[test]
    fn parses_the_older_host_key_changed_wording() {
        let text = "\
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @
@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@
The fingerprint for the RSA key sent by the remote host is
SHA256:9pQ2sT1uY7bE3nR5xW9pL2mC4vB6dF8gH0jK1lM0FhV8k.
Please contact the system administrator to add new host key.
Host key for example.com has changed and you have requested strict checking.
Host key verification failed.";
        let hkc = host_key_changed(text).expect("the warning is recognised");
        assert_eq!(hkc.host_spec, "example.com");
        assert_eq!(hkc.key_type, "RSA");
        assert!(hkc.fingerprint.starts_with("SHA256:"), "got {:?}", hkc.fingerprint);
    }

    #[test]
    fn normal_output_has_no_host_key_warning() {
        assert_eq!(host_key_changed("user@host:~$ ls\nfile.txt\n"), None);
    }

    #[test]
    fn host_key_verification_failed_alone_is_not_a_warning() {
        assert_eq!(host_key_changed("Host key verification failed.\n"), None);
    }

    #[test]
    fn host_key_change_parses_with_crlf_line_endings() {
        let crlf = SSH_HOST_KEY_CHANGED.replace('\n', "\r\n");
        let hkc = host_key_changed(&crlf).expect("the warning is recognised");
        assert_eq!(hkc.host_spec, "[203.0.113.10]:10022");
        assert_eq!(hkc.key_type, "ED25519");
        assert_eq!(hkc.fingerprint, "SHA256:0FhV8kQ2sT1uY7bE3nR5xW9pL2mC4vB6dF8gH0jK1lM");
    }

    #[test]
    fn all_text_returns_the_visible_screen() {
        let spec = LaunchSpec::program("cmd.exe".into(), vec!["/c".into(), "echo all-text-marker".into()]);
        let t = Terminal::spawn(&spec, 24, 80, 1000, egui::Context::default()).expect("spawn");
        let mut text = String::new();
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            text = t.all_text();
            if text.contains("all-text-marker") {
                break;
            }
        }
        assert!(text.contains("all-text-marker"), "all_text did not show the program output");
    }

    #[test]
    fn the_grid_of_an_area_is_its_size_in_cells() {
        // A cell of 8 by 16 pixels: an area of 80 by 64 pixels holds ten
        // columns and four rows.
        let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(80.0, 64.0));
        let grid = grid_size(area, 8.0, 16.0);
        assert_eq!(grid.cols, 10);
        assert_eq!(grid.rows, 4);
    }

    #[test]
    fn a_tiny_pane_still_holds_a_cell() {
        // A pane of a few pixels still has a grid of one cell.
        let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(3.0, 2.0));
        let grid = grid_size(area, 8.0, 16.0);
        assert_eq!(grid.cols, 1);
        assert_eq!(grid.rows, 1);
    }

    #[test]
    fn a_pane_without_a_size_still_holds_a_cell() {
        // A pane that has no size at all, while a window is being resized.
        let area = Rect::from_min_max(Pos2::new(10.0, 10.0), Pos2::new(10.0, 10.0));
        let grid = grid_size(area, 8.0, 16.0);
        assert_eq!(grid.cols, 1);
        assert_eq!(grid.rows, 1);
    }

    #[test]
    fn a_pane_smaller_than_its_padding_still_holds_a_cell() {
        // The area of a pane that is narrower than its padding has a negative
        // width; the grid is one cell all the same.
        let area = Rect::from_min_max(Pos2::new(20.0, 0.0), Pos2::new(10.0, 40.0));
        let grid = grid_size(area, 8.0, 16.0);
        assert_eq!(grid.cols, 1);
        assert_eq!(grid.rows, 2);
    }

    #[test]
    fn a_smaller_pane_has_fewer_columns() {
        let wide = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(800.0, 400.0));
        let narrow = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(400.0, 400.0));
        assert_eq!(grid_size(wide, 8.0, 16.0).cols, 100);
        // The pane was made narrower: the terminal has fewer columns.
        assert_eq!(grid_size(narrow, 8.0, 16.0).cols, 50);
    }

    #[test]
    fn hangul_from_the_ime_is_typed_when_committed() {
        use egui::ImeEvent::*;
        let mut pre = String::new();
        assert_eq!(ime_event(&mut pre, Enabled), None);
        assert_eq!(ime_event(&mut pre, Preedit("ㅎ".into())), None);
        assert_eq!(pre, "ㅎ", "the letter being composed is kept to be drawn");
        assert_eq!(ime_event(&mut pre, Preedit("한".into())), None);
        assert_eq!(ime_event(&mut pre, Commit("한".into())), Some("한".to_string()));
        assert!(pre.is_empty(), "a committed letter is no longer drawn as composing");
        assert_eq!(ime_event(&mut pre, Commit(String::new())), None, "an empty commit types nothing");
        assert_eq!(ime_event(&mut pre, Disabled), None);
        assert_eq!(preedit_cells("한"), 2);
        assert_eq!(preedit_cells("a"), 1);
    }

    #[test]
    fn backspace_while_composing_only_edits_the_letter() {
        // "한글입력": Backspace on 력 makes it 려 inside the IME; the shell
        // must not get a Backspace too, or 입 would be erased.
        assert!(ime_owns_key(egui::Key::Backspace, true));
        assert!(!ime_owns_key(egui::Key::Backspace, false), "with nothing composing, Backspace erases in the shell");
        assert!(!ime_owns_key(egui::Key::Enter, true), "Enter still reaches the shell after the IME commits");
    }

    #[test]
    fn the_cursor_of_a_pane_without_the_focus_is_hollow() {
        // The terminal the user is typing in has the solid block cursor.
        assert!(!cursor_is_hollow(true));
        // A terminal that is not the one being typed in shows an empty rectangle.
        assert!(cursor_is_hollow(false));
    }

    #[test]
    fn the_shape_of_the_cursor_comes_from_the_app() {
        // The app says which terminal the user is typing in; the view draws
        // the cursor after that flag, not after the focus of the window.
        let mut st = ViewState::default();
        assert!(cursor_is_hollow(st.focused), "a terminal that is not the one being typed in has a hollow cursor");
        st.focused = true;
        assert!(!cursor_is_hollow(st.focused), "the terminal the user is typing in has a solid cursor");
    }

    #[test]
    fn the_cursor_of_a_pane_without_the_focus_is_dimmer() {
        let solid = cursor_color(true);
        let hollow = cursor_color(false);
        assert_ne!(solid, hollow, "the two cursors look the same");
        // The hollow cursor is dimmer in every channel.
        assert!(hollow.r() < solid.r() && hollow.g() < solid.g() && hollow.b() < solid.b());
    }

    #[test]
    fn the_text_area_of_a_small_pane_is_never_negative() {
        // A pane that is narrower than the scrollbar and its padding.
        let pane = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(5.0, 5.0));
        let area = text_area(pane, true, 14.0, 4.0);
        assert!(area.width() >= 0.0, "the text area has a negative width");
        assert!(area.height() >= 0.0, "the text area has a negative height");
    }

    #[test]
    fn no_scrollbar_is_drawn_without_scrollback() {
        let track = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(10.0, 100.0));
        // There is nothing to scroll, so the scrollbar is not drawn at all.
        assert!(scrollbar_thumb(track, 0, 0, 24).is_none());
    }

    #[test]
    fn the_thumb_of_the_scrollbar_stays_inside_the_track() {
        let track = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(10.0, 100.0));
        for offset in [0, 5, 100] {
            let thumb = scrollbar_thumb(track, offset, 100, 24).expect("the scrollbar has a thumb");
            assert!(thumb.min.y >= track.min.y - 0.01, "the thumb is above the track: {thumb:?}");
            assert!(thumb.max.y <= track.max.y + 0.01, "the thumb is below the track: {thumb:?}");
        }
    }

    #[test]
    fn a_selection_of_a_wider_pane_stays_inside_the_grid() {
        // A selection made when the pane was wide points outside the screen
        // after the pane was made narrower.
        assert_eq!(clamp_cell(Some((3, 90)), 10, 40), Some((3, 39)));
        assert_eq!(clamp_cell(Some((30, 5)), 10, 40), Some((9, 5)));
        assert_eq!(clamp_cell(None, 10, 40), None);
    }

    #[test]
    fn the_matches_of_the_search_are_found_again_after_a_resize() {
        let mut parser = vt100::Parser::new_with_callbacks(10, 40, 100, TerminalEvents::default());
        parser.process(b"hello world\r\n");
        let mut st = ViewState::default();
        st.find.query = "hello".into();
        refresh_find(&mut parser, &mut st);
        assert_eq!(st.find.matches.len(), 1);
        // The pane was made smaller: the matches belong to the old layout, so
        // they are looked for again.
        parser.screen_mut().set_size(5, 20);
        refresh_find(&mut parser, &mut st);
        assert_eq!(st.find.matches.len(), 1);
        assert_eq!(st.find.scrolled_to, None);
    }
}
