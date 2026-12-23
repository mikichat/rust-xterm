//! The main window: menu, toolbar, sidebar (address book and files),
//! tabs with terminals and SFTP browsers, and the session editor.

use std::collections::VecDeque;
use std::path::PathBuf;

use egui::{pos2, vec2, Color32, FontId, Rect, RichText, Sense, Stroke};

use crate::details;
use crate::split;
use crate::files::{FilePanel, PanelContext};
use crate::sessions::{self, LocalShell, Session, SessionKind, DEFAULT_SSH_PORT, SSH_PORT_MAX, SSH_PORT_MIN};
use crate::sftp::Target;
use crate::vault;
use crate::term::{self, LaunchSpec, Terminal, ViewOptions, ViewState};
use crate::theme::{self, Icon};

mod editor;
mod home;
mod login;
mod reconnect;
mod session_tree;
mod settings_window;
mod tab_bar;
mod toolbar;

use self::editor::{EditKind, Editor};
use self::home::{push_recent, recent_key, RECENT_MAX};
use self::login::{auto_login, auto_logins, AutoLogin, LoginPrompt};
use self::reconnect::Link;
use self::session_tree::{folder_dialog_target, folder_display, FolderDialog, FolderDialogMode};

/// The terminal font the rebuild draws with. D2Coding is a true monospace
/// font: Latin letters, box drawing and symbols are one cell wide, and every
/// Hangul syllable is exactly two cells wide, so the terminal grid stays
/// aligned. The file ships with the program (SIL Open Font License 1.1).
pub const FONT_NAME_DEFAULT: &str = "D2Coding";
/// The name of the original's own font. The original keeps the font name
/// under the INI key "Font2" and ships that font file itself; the rebuild
/// cannot copy it, so it names it in the settings and draws with D2Coding.
pub const FONT_NAME_ORIGINAL: &str = "MobaFont";
/// The INI key the original keeps the font name under.
pub const FONT_NAME_KEY: &str = "Font2";
/// The INI key the original keeps the font size under.
pub const FONT_HEIGHT_KEY: &str = "FontHeight2";
/// The name of the font family that holds D2Coding.
pub const FONT_FAMILY: &str = "terminal";
/// The key the split mode is kept under in the settings file. The loader and
/// the writer both use it, so the name can never drift apart.
pub const SETTINGS_KEY_SPLIT_MODE: &str = "split_mode";
/// The settings key of the main theme ("dark" or "light").
pub const SETTINGS_KEY_THEME: &str = "theme";
/// The smallest a pane of a split may become when a divider is dragged. A
/// pane that is smaller than this could not show a usable terminal.
const MIN_SPLIT_PANE_PX: f32 = 40.0;
/// The fonts the person can choose for the terminal, each with the name of
/// the font file that goes with it. The first one is the default.
pub const FONT_CHOICES: [(&str, &str); 3] = [
    ("D2Coding", "d2coding"),
    ("Consolas", "consolas"),
    ("Courier New", "courier"),
];
pub const FONT_PT_DEFAULT: f32 = 10.0;
pub const FONT_PT_MIN: f32 = 6.0;
pub const FONT_PT_MAX: f32 = 120.0;
pub const SCROLLBACK_DEFAULT: usize = 360_000;
pub const SCROLLBACK_MIN: usize = 60;
/// The "Paste delay" drop-down of the original. Its items are Auto, no delay,
/// 10 ms to 100 ms in steps of 10, 200 ms and 360 ms. Auto is the first item
/// and the one the program starts on; it means the program decides, and for
/// this rebuild that is the same as no pause.
pub const PASTE_DELAY_CHOICES: [u64; 13] = [
    0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 200, 360,
];

/// The number that stands for "Auto" in the drop-down. The original keeps the
/// chosen item by its place in the list, and Auto is the first one, so the
/// rebuild numbers the items the same way: 0 is Auto, 1 is no delay and 2 is
/// 10 ms. The delay in milliseconds is therefore the item's number minus one,
/// except for Auto and no delay, which both mean no pause.
pub const PASTE_DELAY_AUTO_ITEM: u64 = 0;
pub const PASTE_DELAY_ITEM_OFFSET: u64 = 1;
pub const PASTE_DELAY_DEFAULT: u64 = PASTE_DELAY_AUTO_ITEM;
pub const SIDEBAR_WIDTH: f32 = 290.0;
pub const FONT_PX_PER_PT: f32 = 1.5;

#[derive(Clone)]
pub struct Settings {
    /// The name of the terminal font. The original stores it under "Font2".
    /// Only a font the program knows is accepted, so the terminal never falls
    /// back to an unknown name.
    pub font_name: String,
    pub font_pt: f32,
    pub scrollback: usize,
    pub paste_right_click: bool,
    pub copy_on_select: bool,
    /// "Backspace sends ^H": Backspace sends 0x08 instead of 0x7F.
    pub backspace_ctrl_h: bool,
    pub local_shell: LocalShell,
    pub show_sidebar: bool,
    pub follow_folder: bool,
    pub terminal_on_start: bool,
    /// "Paste delay": the place of the chosen item in the drop-down. The
    /// original keeps the item by its place, and Auto is the first one. The
    /// pause in milliseconds is worked out from the place.
    pub paste_delay_ms: u64,
    /// Multi-execution mode: what is typed goes to every open terminal.
    pub multi_execution: bool,
    /// How the terminals are arranged on the screen. The original keeps the
    /// number of terminals in split mode in one field and offers four
    /// choices: one terminal, two side by side, two one above the other and
    /// four in a grid.
    pub split_mode: split::SplitMode,
    /// Terminal logging: every terminal's activity is copied into a text file.
    pub logging: bool,
    /// The main theme: false = dark (the default), true = light. Saved under
    /// `theme` as "dark" or "light".
    pub light_theme: bool,
    /// An SSH tab whose connection dropped connects again by itself (a few
    /// tries, and only when OpenSSH reports a lost connection).
    pub auto_reconnect: bool,
    /// The colour palette of the terminals, by its key (`theme::Palette`).
    pub palette: String,
    /// Look for a newer release on GitHub when the program starts.
    pub check_updates: bool,
    /// The saved sessions opened last, newest first (`recent_key`), at most
    /// `RECENT_MAX`. The start screen lists them.
    pub recent: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            font_name: FONT_NAME_DEFAULT.to_string(),
            font_pt: FONT_PT_DEFAULT,
            scrollback: SCROLLBACK_DEFAULT,
            paste_right_click: true,
            copy_on_select: true,
            backspace_ctrl_h: false,
            local_shell: LocalShell::PowerShell,
            show_sidebar: true,
            follow_folder: true,
            terminal_on_start: false,
            paste_delay_ms: PASTE_DELAY_DEFAULT,
            multi_execution: false,
            split_mode: split::SplitMode::Single,
            logging: false,
            light_theme: false,
            auto_reconnect: true,
            palette: "putty".to_string(),
            check_updates: true,
            recent: Vec::new(),
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        sessions::config_dir().join("settings.json")
    }

    fn load() -> Settings {
        let Ok(t) = std::fs::read_to_string(Self::path()) else { return Settings::default() };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else { return Settings::default() };
        Settings::from_value(&v)
    }

    /// Reads the settings out of a parsed settings file.
    ///
    /// A value that is missing or of the wrong kind keeps the default, so a
    /// file written by another version cannot put the program in a state it
    /// cannot draw.
    pub(crate) fn from_value(v: &serde_json::Value) -> Settings {
        let mut s = Settings::default();
        if let Some(x) = v["font_name"].as_str() {
            // Only a font the program knows is kept. A name that is not on the
            // list falls back to the default, so the terminal always has a
            // font to draw with.
            if font_name_is_known(x.trim()) {
                s.font_name = x.trim().to_string();
            }
        }
        if let Some(x) = v["font_pt"].as_f64() {
            s.font_pt = (x as f32).clamp(FONT_PT_MIN, FONT_PT_MAX);
        }
        if let Some(x) = v["scrollback"].as_u64() {
            s.scrollback = (x as usize).max(SCROLLBACK_MIN);
        }
        if let Some(x) = v["paste_right_click"].as_bool() {
            s.paste_right_click = x;
        }
        if let Some(x) = v["copy_on_select"].as_bool() {
            s.copy_on_select = x;
        }
        if let Some(x) = v["backspace_ctrl_h"].as_bool() {
            s.backspace_ctrl_h = x;
        }
        if let Some(x) = v["local_shell"].as_str() {
            s.local_shell = LocalShell::from_key(x);
        }
        if let Some(x) = v["show_sidebar"].as_bool() {
            s.show_sidebar = x;
        }
        if let Some(x) = v["follow_folder"].as_bool() {
            s.follow_folder = x;
        }
        // The start screen is the Home tab with the session list; this key replaced
        // "terminal_on_start", whose saved value was the old default (open a terminal).
        if let Some(x) = v["open_terminal_on_start"].as_bool() {
            s.terminal_on_start = x;
        }
        if let Some(x) = v["paste_delay_ms"].as_u64() {
            // Only a real item of the drop-down is kept, so a file written by
            // an older version cannot pick a wrong one.
            if paste_delay_item_is_known(x) {
                s.paste_delay_ms = x;
            }
        }
        if let Some(x) = v["multi_execution"].as_bool() {
            s.multi_execution = x;
        }
        if let Some(x) = v[SETTINGS_KEY_SPLIT_MODE].as_u64() {
            // Only one of the four known numbers is kept, so a file written by
            // an older version cannot put the program in a state it cannot draw.
            s.split_mode = split::SplitMode::from_number(x as u32);
        }
        if let Some(x) = v["logging"].as_bool() {
            s.logging = x;
        }
        // Anything but "light" keeps the dark theme.
        s.light_theme = v[SETTINGS_KEY_THEME].as_str() == Some("light");
        if let Some(x) = v["auto_reconnect"].as_bool() {
            s.auto_reconnect = x;
        }
        if let Some(x) = v["palette"].as_str() {
            // An unknown name falls back to the default palette.
            s.palette = theme::Palette::from_key(x).key().to_string();
        }
        if let Some(x) = v["check_updates"].as_bool() {
            s.check_updates = x;
        }
        if let Some(list) = v["recent"].as_array() {
            s.recent = list.iter().filter_map(|x| x.as_str().map(str::to_string)).take(RECENT_MAX).collect();
        }
        s
    }

    fn save(&self) {
        let _ = std::fs::write(
            Self::path(),
            serde_json::to_string_pretty(&self.to_value()).unwrap_or_default(),
        );
    }

    /// The settings as the file they are saved in.
    pub(crate) fn to_value(&self) -> serde_json::Value {
        let mut v = serde_json::json!({
            "font_name": self.font_name,
            "font_pt": self.font_pt,
            "scrollback": self.scrollback,
            "paste_right_click": self.paste_right_click,
            "copy_on_select": self.copy_on_select,
            "backspace_ctrl_h": self.backspace_ctrl_h,
            "local_shell": self.local_shell.key(),
            "show_sidebar": self.show_sidebar,
            "follow_folder": self.follow_folder,
            "open_terminal_on_start": self.terminal_on_start,
            "paste_delay_ms": self.paste_delay_ms,
            "multi_execution": self.multi_execution,
            "logging": self.logging,
            "auto_reconnect": self.auto_reconnect,
            "palette": self.palette,
            "check_updates": self.check_updates,
            "recent": self.recent,
        });
        v[SETTINGS_KEY_THEME] = serde_json::json!(if self.light_theme { "light" } else { "dark" });
        // The key of the split mode is written with the same name the loader
        // reads it under, so the two can never drift apart.
        v[SETTINGS_KEY_SPLIT_MODE] = serde_json::json!(self.split_mode.to_number());
        v
    }

    /// The settings the program starts with: the ones from the file, except
    /// that the screen is never split at start. A split is chosen for one
    /// piece of work; the next launch opens one terminal again. The file still
    /// records the last mode under `split_mode`.
    pub(crate) fn at_start(mut self) -> Settings {
        self.split_mode = split::SplitMode::Single;
        self
    }
}

enum Body {
    Term {
        term: Option<Terminal>,
        view: ViewState,
        spec: LaunchSpec,
        remote: Option<FilePanel>,
        error: Option<String>,
        /// Typed characters after a password prompt, kept only in memory.
        pw_capture: Option<String>,
        /// The file this terminal's activity is written to, when logging is on.
        /// A restart writes to the same file, so the session stays in one place.
        log_path: Option<PathBuf>,
        /// Logins of this terminal whose password is saved (encrypted); each
        /// is typed once at its login prompt (`auto_login`), never at a prompt
        /// that asks for a new password.
        auto_pw: Vec<AutoLogin>,
    },
    Sftp {
        panel: FilePanel,
    },
}

struct Tab {
    number: usize,
    title: String,
    /// True once the user picked "Rename tab"; the remote's title is then ignored.
    renamed: bool,
    session: Session,
    body: Body,
    want_focus: bool,
    /// The state of the SSH connection: when it started, and the automatic
    /// reconnect after it dropped.
    link: Link,
}

/// Label of a tab. A renamed tab always shows the user's name; otherwise a
/// non-empty remote title (OSC 0/2) is shown cut to 32 chars with "…".
/// The console host titles a tab with the local program's path (e.g.
/// "C:\Windows\System32\OpenSSH\ssh.exe") until the server sets its own title;
/// that is not a remote title, so it is dropped and the session name shows.
/// The file a terminal's activity is written to when logging is on.
/// The name holds the program and the time, so each terminal gets its own file.
fn log_file_path(spec: &LaunchSpec) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = spec
        .program
        .rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or("terminal");
    let name: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    sessions::config_dir().join("logs").join(format!("{name}-{stamp}.log"))
}

/// The "Find in terminal" box: a text field, the number of matches and
/// buttons to step through them.
fn find_bar(ui: &mut egui::Ui, t: &mut Terminal, view: &mut ViewState) {
    let mut next = false;
    let mut prev = false;
    let mut close = false;
    let mut jump = false;
    let mut query = view.find.query.clone();
    let mut case_sensitive = view.find.case_sensitive;

    egui::Frame::new()
        .fill(theme::PANEL())
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("찾기").color(theme::TEXT()));
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text(hint("터미널에서 검색"))
                        .desired_width(240.0),
                );
                if resp.changed() {
                    view.find.query = query.clone();
                    jump = true;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    next = true;
                }
                let count = view.find.matches.len();
                let total = {
                    let mut p = t.parser.lock().unwrap();
                    term::history_rows(&mut p)
                };
                let label = if count == 0 {
                    "결과 없음".to_string()
                } else {
                    format!("{}/{}", view.find.current + 1, count)
                };
                ui.label(RichText::new(label).color(theme::DIM()));
                ui.label(
                    RichText::new(format!(" \u{7b80}\u{ae30} {total}\u{c904}")).color(theme::DIM()).small(),
                )
                .on_hover_text("the whole history in lines");
                if ui.button("◀ 이전").on_hover_text("이전 결과").clicked() {
                    prev = true;
                }
                if ui.button("다음 ▶").on_hover_text("다음 결과").clicked() {
                    next = true;
                }
                if ui.checkbox(&mut case_sensitive, "대소문자 구분").changed() {
                    view.find.case_sensitive = case_sensitive;
                    jump = true;
                }
                if ui.button("✕").on_hover_text("닫기").clicked() {
                    close = true;
                }
            });
        });

    if close {
        view.find.close();
        return;
    }
    if jump || next || prev {
        run_find(t, view);
    }
    if next || prev {
        let n = view.find.matches.len();
        if n > 0 {
            if next {
                view.find.current = (view.find.current + 1) % n;
            } else {
                view.find.current = (view.find.current + n - 1) % n;
            }
        }
    }
    // The screen is scrolled to the match that is shown.
    if let Some((row, _col)) = view.find.matches.get(view.find.current).copied() {
        if view.find.scrolled_to != Some(row) {
            view.find.scrolled_to = Some(row);
            scroll_to_history_row(t, row);
        }
    }
}

/// Looks for the search text in the terminal's whole history.
fn run_find(t: &mut Terminal, view: &mut ViewState) {
    let q = view.find.query.clone();
    let found = {
        let mut p = t.parser.lock().unwrap();
        term::find_in_history(&mut p, &q, view.find.case_sensitive)
    };
    view.find.matches = found.into_iter().map(|f| (f.row, f.col)).collect();
    view.find.current = 0;
    view.find.scrolled_to = None;
}

/// Scrolls the terminal so that the given row of the history is on screen.
fn scroll_to_history_row(t: &mut Terminal, row: usize) {
    let mut p = t.parser.lock().unwrap();
    term::scroll_to_row(&mut p, row);
}

fn remote_title(t: String) -> String {
    let lower = t.trim().to_ascii_lowercase();
    if lower.ends_with(".exe") || lower.contains(":\\") {
        String::new()
    } else {
        t
    }
}

fn display_title(saved: &str, term_title: &str, renamed: bool) -> String {
    let full = full_title(saved, term_title, renamed);
    if !renamed && !term_title.trim().is_empty() {
        truncate_chars(&full, 32)
    } else {
        full
    }
}

/// Untruncated tab title: the user's name, or the remote title when there is one.
fn full_title(saved: &str, term_title: &str, renamed: bool) -> String {
    let term = term_title.trim();
    if renamed || term.is_empty() {
        saved.to_string()
    } else {
        term.to_string()
    }
}

/// Keeps at most `max` chars; a cut string ends with "…" and stays within `max`.
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[derive(Clone, Copy, PartialEq)]
enum SideTab {
    Sessions,
    Files,
}

/// The warning OpenSSH printed when the server's host key changed.
struct TrustPrompt {
    /// The tab the warning belongs to.
    tab: usize,
    /// The parsed warning; None when the terminal stopped for another reason.
    change: Option<term::HostKeyChange>,
    /// Error of the last ssh-keygen run, shown in the banner.
    error: String,
    /// How often the terminal's text was scanned for the warning. OpenSSH prints
    /// it just before the session ends, so the text is looked at again for a
    /// moment - but a stopped terminal is not scanned for ever.
    scans: u32,
}

/// The name the program is published under: window title, start screen,
/// About window, installer and file names. The settings folder keeps the
/// old name (`sessions::config_dir`), so saved sessions are not lost.
pub const APP_NAME: &str = "SimpleXterm";

pub struct App {
    settings: Settings,
    sessions: Vec<Session>,
    /// Folders of the session list, empty ones included (paths like "Work\\Prod").
    folders: Vec<String>,
    /// Index of the bookmark selected in the address book.
    selected: Option<usize>,
    /// Edit buffer shown in the sidebar's "Session details" box.
    details: Option<details::Details>,
    tabs: Vec<Tab>,
    active: Option<usize>,
    /// The split-screen layout: which terminals are shown and where.
    split: split::Split,
    /// The tab whose terminal has the keyboard focus. With a split, this is
    /// the pane the user is typing in; it is not always the tab in front.
    focused_tab: Option<usize>,
    next_number: usize,
    side: SideTab,
    quick: String,
    local_panel: FilePanel,
    editor: Option<Editor>,
    login: Option<LoginPrompt>,
    rename: Option<(usize, String)>,
    /// The small dialog that makes a new folder or renames one.
    folder_dialog: Option<FolderDialog>,
    settings_open: bool,
    about_open: bool,
    /// The new release being downloaded, and the file once it is there.
    download_rx: Option<std::sync::mpsc::Receiver<crate::update::DownloadStatus>>,
    downloaded: Option<PathBuf>,
    /// While set, a new SSH tab's file browser connects only when its tab is
    /// first shown ("모두 연결" opens many tabs at once).
    lazy_panels: bool,
    /// "모두 연결" of a large folder waits for the user's yes: (folder, sessions).
    confirm_connect_all: Option<(String, usize)>,
    /// Saved commands ("명령 모음") and their window.
    snippets: Vec<crate::snippets::Snippet>,
    snippets_win: crate::snippets::SnippetsWindow,
    /// The update check that is running, and the answer of the last one.
    update_rx: Option<std::sync::mpsc::Receiver<crate::update::UpdateStatus>>,
    update_status: Option<crate::update::UpdateStatus>,
    /// The last check was asked for from the menu, so its answer is shown
    /// even when there is nothing new.
    update_asked: bool,
    toast: String,
    /// The toast message as it was last drawn, and the time it first
    /// appeared; a new message restarts the clock (`TOAST_SECS`).
    toast_shown: String,
    toast_since: f64,
    /// Set the open state of every folder of the session list on the next
    /// frame: Some(false) closes them all, Some(true) opens them all. The
    /// program starts with Some(false), so the tree starts folded.
    tree_cmd: Option<bool>,
    screenshot: Option<PathBuf>,
    frame: u64,
    shot_sent: bool,
    follow_at: f64,
    started: bool,
    /// The "the server's key changed" prompt of a terminal tab.
    trust: Option<TrustPrompt>,
    /// The lines of a slow paste that still have to go out, and the time
    /// the next one may be sent. The queue is empty when nothing is pending.
    paste_queue: VecDeque<(Vec<usize>, Vec<u8>, f64)>,
    /// True when the terminal font changed and the fonts have to be set up
    /// again.
    font_changed: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> App {
        let settings = Settings::load().at_start();
        setup_fonts(&cc.egui_ctx, &settings.font_name);
        apply_theme(&cc.egui_ctx, settings.light_theme);
        theme::set_palette(theme::Palette::from_key(&settings.palette));
        let book = sessions::load();
        App {
            split: split::Split::new(settings.split_mode),
            settings,
            sessions: book.sessions,
            folders: book.folders,
            selected: None,
            details: None,
            tabs: Vec::new(),
            active: None,
            focused_tab: None,
            next_number: 1,
            side: SideTab::Sessions,
            quick: String::new(),
            local_panel: FilePanel::local(),
            editor: None,
            login: None,
            rename: None,
            folder_dialog: None,
            settings_open: false,
            about_open: false,
            download_rx: None,
            downloaded: None,
            lazy_panels: false,
            confirm_connect_all: None,
            snippets: crate::snippets::load(),
            snippets_win: Default::default(),
            update_rx: None,
            update_status: None,
            update_asked: false,
            toast: String::new(),
            toast_shown: String::new(),
            toast_since: 0.0,
            tree_cmd: Some(false),
            screenshot,
            frame: 0,
            shot_sent: false,
            follow_at: 0.0,
            started: false,
            trust: None,
            paste_queue: VecDeque::new(),
            font_changed: false,
        }
    }

    /// The original draws its 10 pt default at about 15 px (measured on the
    /// capture: 8.3 px per character, 17.7 px per row).
    fn font_px(&self) -> f32 {
        self.settings.font_pt * FONT_PX_PER_PT
    }

    // ---------- opening sessions ----------

    fn open_session(&mut self, s: Session, ctx: &egui::Context) {
        // A saved session goes to the top of the start screen's recent list.
        if self.sessions.contains(&s) && self.screenshot.is_none() {
            push_recent(&mut self.settings.recent, recent_key(&s));
            self.settings.save();
        }
        // The Home tab counts as tab 1, like the original's numbering.
        self.next_number += 1;
        let number = self.next_number;
        let title = s.name.clone();
        let body = match &s.kind {
            SessionKind::Ssh { host, port, user, key_file, command, jump } => {
                if user.trim().is_empty() {
                    self.next_number -= 1;
                    self.login = Some(LoginPrompt { session: s, user: String::new(), remember: true, focus: true });
                    return;
                }
                // ssh would read a host or user that starts with '-' as one of its own options.
                if host.trim().is_empty() || host.starts_with('-') || user.starts_with('-') {
                    self.next_number -= 1;
                    self.toast = format!("올바른 서버 주소가 아닙니다: \"{host}\". 세션을 편집해 호스트를 수정하세요.");
                    return;
                }
                let Some(program) = ssh_program() else {
                    // The tab was never opened, so give its number back.
                    self.next_number -= 1;
                    self.toast = "OpenSSH 클라이언트를 찾을 수 없습니다. Windows의 'OpenSSH 클라이언트' 선택적 기능을 설치하세요.".into();
                    return;
                };
                let args = sessions::ssh_args(host, *port, user, key_file, command, jump, &program);
                let target = remote_target(host, *port, user, key_file, jump);
                let mut panel = FilePanel::remote(target);
                // The sidebar connects a waiting file browser when it shows it.
                if !self.lazy_panels {
                    panel.ensure_connected(ctx);
                    self.side = SideTab::Files;
                }
                let mut body = self.start_term(LaunchSpec::program(program, args), Some(panel), ctx);
                if let Body::Term { auto_pw, .. } = &mut body {
                    *auto_pw = auto_logins(host, *port, user, jump);
                }
                body
            }
            SessionKind::Shell(sh) => {
                let (program, args) = sh.command();
                self.start_term(LaunchSpec::program(program, args), None, ctx)
            }
            SessionKind::Serial(c) => {
                if let Err(e) = c.check() {
                    self.next_number -= 1;
                    self.toast = e;
                    return;
                }
                self.start_term(LaunchSpec::serial(c.clone()), None, ctx)
            }
        };
        self.tabs.push(Tab { number, title, renamed: false, session: s, body, want_focus: true, link: Link::default() });
        self.active = Some(self.tabs.len() - 1);
    }

    /// Opens the file browser of an SSH session in its own tab.
    ///
    /// The address book holds one kind of remote entry, so a file browser is
    /// always tied to an SSH session — the very same one that gives the
    /// terminal. There is no separate file-transfer entry type.
    fn open_file_browser(&mut self, s: Session, ctx: &egui::Context) {
        let SessionKind::Ssh { host, port, user, key_file, jump, .. } = &s.kind else {
            self.toast = "파일 브라우저는 SSH 세션에서만 사용할 수 있습니다.".into();
            return;
        };
        let target = remote_target(host, *port, user, key_file, jump);
        let mut panel = FilePanel::remote(target);
        panel.ensure_connected(ctx);
        self.next_number += 1;
        let number = self.next_number;
        let title = format!("{} (files)", s.name);
        self.tabs.push(Tab { number, title, renamed: false, session: s, body: Body::Sftp { panel }, want_focus: true, link: Link::default() });
        self.active = Some(self.tabs.len() - 1);
        self.side = SideTab::Files;
    }

    fn start_term(&self, spec: LaunchSpec, remote: Option<FilePanel>, ctx: &egui::Context) -> Body {
        let log_path = if self.settings.logging {
            Some(log_file_path(&spec))
        } else {
            None
        };
        let (term, error) = match Terminal::spawn_with_log(&spec, 24, 80, self.settings.scrollback, ctx.clone(), log_path.clone()) {
            Ok(t) => (Some(t), None),
            // A serial port's error already names the port and the reason.
            Err(e) if spec.serial.is_some() => (None, Some(e)),
            Err(e) => (None, Some(format!("{} 실행을 시작할 수 없습니다: {e}", spec.program))),
        };
        Body::Term {
            term,
            view: ViewState::default(),
            spec,
            remote,
            error,
            pw_capture: None,
            log_path,
            auto_pw: Vec::new(),
        }
    }

    fn open_local(&mut self, ctx: &egui::Context) {
        let sh = self.settings.local_shell;
        let s = Session { name: sh.label().to_string(), folder: String::new(), kind: SessionKind::Shell(sh) };
        self.open_session(s, ctx);
    }

    fn quick_connect(&mut self, ctx: &egui::Context) {
        let q = self.quick.trim().to_string();
        if q.is_empty() {
            return;
        }
        // When the text looks like a server address, a local-shell bookmark that merely
        // carries that address as its name must not win over connecting to the server.
        let looks_like_host = sessions::host_from_text(&q).is_some();
        let by_name = self
            .sessions
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(&q) && !(looks_like_host && matches!(s.kind, SessionKind::Shell(_))))
            .cloned();
        if let Some(s) = by_name {
            self.open_session(s, ctx);
        } else if let Some((port, baud)) = crate::serial::parse_quick(&q) {
            // "COM3" or "COM3:9600": a serial port. A saved bookmark of the
            // same port keeps its settings unless another speed was typed.
            let saved = self.sessions.iter().find(|s| matches!(&s.kind, SessionKind::Serial(c) if c.port.eq_ignore_ascii_case(&port)));
            let s = match saved {
                Some(s) if !q.contains(':') => s.clone(),
                _ => {
                    let mut c = crate::serial::SerialConfig::new(&port);
                    c.baud = baud;
                    Session { name: c.display(), folder: String::new(), kind: SessionKind::Serial(c) }
                }
            };
            self.open_session(s, ctx);
        } else if let Some((host, port, user)) = sessions::parse_quick_connect(&q) {
            // A saved bookmark for the same server keeps its key file and command.
            let s = match find_bookmark(&self.sessions, &host, port, &user) {
                Some(i) => self.sessions[i].clone(),
                None => {
                    let mut s = Session::new_ssh(&host, port, &user);
                    s.name = q.clone();
                    s
                }
            };
            self.open_session(s, ctx);
        } else {
            self.toast = format!("형식을 읽을 수 없습니다: \"{q}\" — user@host, user@host:port 또는 COM3:115200 형식으로 입력하세요.");
            return;
        }
        self.quick.clear();
    }

    /// The tab whose terminal shows the solid cursor: the one with the keyboard
    /// focus, or the tab in front when no terminal has the focus yet.
    fn focus_tab(&self) -> Option<usize> {
        self.focused_tab.or(self.active)
    }

    /// Opens the "Find in terminal" box of the terminal the user is typing
    /// in. With a split that is the pane that has the focus, not the tab in
    /// front.
    fn open_find(&mut self) {
        let a = self.focus_tab();
        if let Some(a) = a {
            if let Some(tab) = self.tabs.get_mut(a) {
                if let Body::Term { view, .. } = &mut tab.body {
                    view.find.open = true;
                }
            }
        }
    }

    /// Changes how many terminals are shown at the same time and how they are
    /// arranged, and remembers the choice.
    fn set_split_mode(&mut self, mode: split::SplitMode) {
        self.settings.split_mode = mode;
        self.settings.save();
        self.sync_split();
    }

    /// Puts the open tabs into the panes of the split.
    ///
    /// The tab in front always goes into the first pane, so a split never
    /// hides the terminal the user is working in. The other tabs fill the
    /// remaining panes in the order they were opened. When there are fewer
    /// tabs than panes, the rest of the panes stay empty.
    fn sync_split(&mut self) {
        let mut tabs: Vec<usize> = Vec::new();
        if let Some(a) = self.active {
            if let Some(t) = self.tabs.get(a) {
                tabs.push(t.number);
            }
        }
        for t in &self.tabs {
            if !tabs.contains(&t.number) {
                tabs.push(t.number);
            }
        }
        self.split.set_mode(self.settings.split_mode, &tabs);
    }

    /// The numbers of the tabs that hold a terminal. These are the terminals
    /// a broadcast can reach.
    fn tab_numbers(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for tab in &self.tabs {
            if let Body::Term { term: Some(t), .. } = &tab.body {
                if !t.stopped {
                    out.push(tab.number);
                }
            }
        }
        out
    }

    /// Sends bytes to every open terminal except the one named. This is what
    /// multi-execution mode does: the original types the command to all
    /// terminals. The terminal in front is left out because it already has
    /// the bytes.
    fn broadcast_except(&mut self, bytes: &[u8], except: usize) {
        if bytes.is_empty() {
            return;
        }
        for tab in &mut self.tabs {
            if tab.number == except {
                continue;
            }
            if let Body::Term { term: Some(t), .. } = &mut tab.body {
                if !t.stopped {
                    t.write(bytes);
                }
            }
        }
    }

    /// The "Find in terminal" box: a text field, the number of matches and
    fn restart_tab(&mut self, i: usize, ctx: &egui::Context) {
        let scrollback = self.settings.scrollback;
        // Logging stays on after a restart, and the new run is added to the
        // same log file, so the whole session is in one place.
        let log_path = if self.settings.logging {
            self.tabs.get(i).and_then(|t| match &t.body {
                Body::Term { log_path, .. } => log_path.clone(),
                _ => None,
            })
        } else {
            None
        };
        if let Some(tab) = self.tabs.get_mut(i) {
            if let Body::Term { term, spec, error, view, auto_pw, .. } = &mut tab.body {
                *view = ViewState::default();
                for l in auto_pw.iter_mut() {
                    l.sent = false;
                }
                // The old run goes first: a serial port can be opened by one
                // terminal at a time.
                *term = None;
                let spawned =
                    Terminal::spawn_with_log(spec, 24, 80, scrollback, ctx.clone(), log_path);
                match spawned {
                    Ok(t) => {
                        *term = Some(t);
                        *error = None;
                    }
                    Err(e) => *error = Some(e),
                }
                tab.want_focus = true;
                let attempts = tab.link.attempts;
                tab.link = Link { attempts, ..Link::default() };
            }
        }
    }

    /// Sends a saved command to the terminal in front, or to every running
    /// terminal when `all` is set.
    fn send_to_terminals(&mut self, bytes: &[u8], all: bool) {
        let mut sent = 0;
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if !all && self.active != Some(i) {
                continue;
            }
            if let Body::Term { term: Some(t), .. } = &mut tab.body {
                if !t.stopped {
                    t.write(bytes);
                    sent += 1;
                }
            }
        }
        if sent == 0 {
            self.toast = "명령을 보낼 터미널이 없습니다. 터미널 탭을 먼저 여세요.".into();
        } else if all {
            self.toast = format!("터미널 {sent}개에 명령을 보냈습니다.");
        }
    }

    /// Starts looking for a newer release in the background. `asked` = the
    /// user asked from the menu, so "up to date" and errors are shown too.
    fn start_update_check(&mut self, ctx: &egui::Context, asked: bool) {
        if self.update_rx.is_some() {
            return;
        }
        self.update_asked = asked;
        self.update_rx = Some(crate::update::check_in_background(ctx.clone()));
        if asked {
            self.toast = "업데이트를 확인하는 중…".into();
        }
    }

    /// The update buttons of the about window: download the new release, then
    /// install it (an installed copy closes and its installer restarts it) or
    /// show the downloaded portable file.
    fn update_install_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, r: &crate::update::Release) {
        use crate::update::{self, DownloadStatus};
        if let Some(rx) = &self.download_rx {
            match rx.try_recv() {
                Ok(DownloadStatus::Done(path)) => {
                    self.downloaded = Some(path);
                    self.download_rx = None;
                }
                Ok(DownloadStatus::Failed(e)) => {
                    self.toast = e;
                    self.download_rx = None;
                }
                Err(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("새 버전을 받는 중…");
                    });
                    return;
                }
            }
        }
        let installed = update::is_installed();
        match self.downloaded.clone() {
            Some(file) => {
                let label = if installed { "설치하고 다시 시작" } else { "받은 파일 보기" };
                let tip = if installed {
                    "프로그램이 닫히고 새 버전이 설치된 뒤 다시 열립니다. 열린 터미널은 모두 닫힙니다"
                } else {
                    "받은 실행 파일이 있는 폴더를 엽니다. 지금 쓰는 파일과 바꿔 실행하세요"
                };
                if ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(theme::TAB_BLUE)).on_hover_text(tip).clicked() {
                    match update::install(&file) {
                        Ok(true) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        Ok(false) => self.toast = "받은 새 버전 파일을 탐색기에서 열었습니다.".into(),
                        Err(e) => self.toast = e,
                    }
                }
            }
            None => {
                let label = if installed { "지금 업데이트" } else { "새 버전 받기" };
                if ui.button(label).on_hover_text("GitHub 릴리스에서 새 버전 파일을 받습니다").clicked() {
                    self.download_rx = Some(update::download_in_background(r, ctx.clone()));
                }
            }
        }
    }

    /// Takes the answer of the update check when it arrived.
    fn poll_update_check(&mut self) {
        let Some(rx) = &self.update_rx else { return };
        let Ok(status) = rx.try_recv() else { return };
        self.update_rx = None;
        use crate::update::UpdateStatus;
        match &status {
            UpdateStatus::Newer(r) => {
                self.toast = format!("새 버전 {}이 나왔습니다. 도움말 › 정보에서 릴리스 페이지를 열 수 있습니다.", r.version);
            }
            UpdateStatus::UpToDate if self.update_asked => {
                self.toast = format!("최신 버전({})을 쓰고 있습니다.", crate::update::current_version());
            }
            UpdateStatus::Failed(e) if self.update_asked => self.toast = e.clone(),
            _ => {}
        }
        self.update_status = Some(status);
    }

    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let mut t = self.tabs.remove(i);
        // The tab leaves the split as well; the pane becomes empty.
        self.split.remove_tab(t.number);
        if let Body::Term { term: Some(term), .. } = &mut t.body {
            term.kill();
        }
        self.active = match self.active {
            Some(a) if a == i => {
                if self.tabs.is_empty() {
                    None
                } else {
                    Some(i.min(self.tabs.len() - 1))
                }
            }
            Some(a) if a > i => Some(a - 1),
            other => other,
        };
    }

    fn save_sessions(&self) {
        sessions::save(&self.sessions, &self.folders);
    }

    // ---------- sidebar ----------

    fn sidebar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_sidebar {
            return;
        }
        egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(SIDEBAR_WIDTH)
            .width_range(200.0..=600.0)
            .frame(egui::Frame::new().fill(theme::BG()).inner_margin(egui::Margin { left: 3, right: 3, top: 3, bottom: 4 }))
            .show(ctx, |ui| {
                // Quick connect
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.quick)
                        .hint_text(RichText::new("빠른 연결...").color(theme::HINT()).size(16.0))
                        .font(FontId::proportional(16.0))
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(6, 3)),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.quick_connect(ctx);
                }
                r.on_hover_text("user@host, user@host:port, 시리얼 포트(COM3 또는 COM3:9600) 또는 저장된 세션 이름을 입력한 뒤 Enter 키를 누르세요");
                ui.add_space(4.0);

                let avail = ui.available_rect_before_wrap();
                let strip = Rect::from_min_size(avail.min, vec2(34.0, avail.height()));
                let content = Rect::from_min_max(pos2(strip.max.x + 2.0, avail.min.y), avail.max);
                ui.painter().rect_filled(strip, 0.0, theme::BG());
                ui.painter().line_segment([strip.right_top(), strip.right_bottom()], Stroke::new(1.0f32, theme::HEADER()));
                for (k, (tab, icon, tip)) in [
                    (SideTab::Sessions, Icon::Star, "주소록(저장된 세션)"),
                    (SideTab::Files, Icon::Sftp, "파일(이 컴퓨터 또는 열려 있는 탭의 서버)"),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = Rect::from_min_size(strip.min + vec2(0.0, k as f32 * 46.0), vec2(34.0, 44.0));
                    let resp = ui.interact(r, ui.id().with(("side", k)), Sense::click()).on_hover_text(tip);
                    if self.side == tab {
                        ui.painter().rect_filled(r, 0.0, theme::HEADER());
                        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, theme::ACCENT);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 0.0, theme::PANEL());
                    }
                    theme::draw_icon(ui.painter(), icon, Rect::from_center_size(r.center(), vec2(24.0, 24.0)));
                    if resp.clicked() {
                        self.side = tab;
                    }
                }
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::top_down(egui::Align::Min)));
                match self.side {
                    SideTab::Sessions => self.sessions_list(&mut child, ctx),
                    SideTab::Files => self.files_side(&mut child, ctx),
                }
                ui.allocate_rect(avail, Sense::hover());
            });
    }

    fn files_side(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let download_dir = self.download_dir();
        let pc = PanelContext { download_dir: &download_dir, ctx };
        // An SSH tab shows its server's files; anything else shows this computer.
        let mut follow_ui = false;
        let bottom_h = 30.0;
        let list_rect = {
            let r = ui.available_rect_before_wrap();
            Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - bottom_h))
        };
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let mut shown_remote = false;
        if let Some(a) = self.active {
            match self.tabs.get_mut(a).map(|t| &mut t.body) {
                Some(Body::Term { remote: Some(panel), .. }) => {
                    panel.ensure_connected(ctx);
                    panel.ui(&mut list_ui, &pc, false);
                    shown_remote = true;
                    follow_ui = true;
                }
                Some(Body::Sftp { panel }) => {
                    panel.ensure_connected(ctx);
                    panel.ui(&mut list_ui, &pc, false);
                    shown_remote = true;
                    follow_ui = true;
                }
                _ => {}
            }
        }
        if !shown_remote {
            self.local_panel.ui(&mut list_ui, &pc, false);
            follow_ui = matches!(self.active.and_then(|a| self.tabs.get(a)), Some(Tab { body: Body::Term { .. }, .. }));
        }
        let bottom = Rect::from_min_max(pos2(list_rect.min.x, list_rect.max.y), ui.available_rect_before_wrap().max);
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(bottom).layout(egui::Layout::top_down(egui::Align::Center)));
        b.add_space(6.0);
        if follow_ui {
            if b.checkbox(&mut self.settings.follow_folder, "터미널 폴더 따라가기").changed() {
                self.settings.save();
            }
        } else {
            b.label(RichText::new("다운로드는 이 폴더로 지정된 위치에 저장됩니다").small().color(theme::DIM()));
        }
        ui.allocate_rect(ui.available_rect_before_wrap(), Sense::hover());
    }

    fn download_dir(&self) -> PathBuf {
        if self.local_panel.cwd.is_empty() {
            dirs::download_dir().unwrap_or_else(|| PathBuf::from("."))
        } else {
            PathBuf::from(&self.local_panel.cwd)
        }
    }

    // ---------- tabs and content ----------

    /// Draws the terminal area.
    ///
    /// With one terminal the whole area belongs to it. With a split, every
    /// pane holds one of the open tabs, and the tab in front is in the first
    /// pane so a split never hides the terminal the user is working in.
    fn content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(a) = self.active else {
            self.home(ui, ctx);
            return;
        };
        // The panes hold the open tabs; the tab in front is in the first one.
        self.sync_split();
        // While the multi-execution mode is on, its label takes a strip above
        // the terminal and the terminal starts below it, so the label never
        // covers the first line of the terminal.
        let area = ui.available_rect_before_wrap();
        multiexec_strip(ui, area, self.settings.multi_execution);
        if self.split.mode.is_split() {
            self.content_split(ui, ctx);
        } else {
            self.content_one(ui, ctx, a);
        }
        // The lines of a slow paste go out one by one. The queue is worked
        // through once for the whole area, not once per pane.
        self.pump_paste_queue(ctx);
    }

    /// Draws the split: every pane shows one of the open tabs.
    fn content_split(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let area = ui.available_rect_before_wrap();
        // Nothing to show when no tab is open.
        if self.split.tab_numbers().is_empty() {
            return;
        }
        // The dividers are read first, so the panes are drawn at their new
        // size in the same frame.
        let hot = self.drag_dividers(ui, area);
        let rects = split::pane_rects_at(self.split.mode, area, split::SPLITTER_PX, self.split.pos);
        // The panes that hold a tab, with the number of the pane.
        let filled = self.split.filled();
        let numbers: Vec<usize> = self.tabs.iter().map(|t| t.number).collect();
        // The pane the user is typing in: its terminal shows the solid cursor,
        // the other panes of a split show a hollow one.
        let focus_pane = self
            .focus_tab()
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.number)
            .and_then(|n| self.split.pane_of(n));
        let count = self.tabs.len();
        // Multi-execution mode: the terminals that receive what is typed, and
        // the panes of the split that show one of them.
        let multi_exec = self.settings.multi_execution;
        let open = self.tab_numbers();
        let receivers = crate::multiexec::receiver_count(&open, multi_exec);
        let pane_numbers: Vec<usize> = filled.iter().map(|(_, n)| *n).collect();
        let receiver_panes = crate::multiexec::receiver_panes(&pane_numbers, &open, multi_exec);
        // A pane with no tab in it says how it gets filled, instead of being
        // a black hole that looks like a terminal that died.
        for (pane, rect) in rects.iter().enumerate() {
            if filled.iter().any(|(p, _)| *p == pane) {
                continue;
            }
            ui.painter().rect_filled(*rect, 0.0, theme::CONTENT_BG());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                EMPTY_PANE_HINT,
                FontId::proportional(13.0),
                theme::HINT(),
            );
        }
        for (pane, number) in filled {
            let Some(rect) = rects.get(pane).copied() else { continue; };
            let Some(idx) = numbers.iter().position(|n| *n == number) else { continue; };
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                // Nothing of a pane may reach into the next one: the terminal
                // fills the pane, so what it draws below it has to be cut off.
                ui.set_clip_rect(rect);
                self.content_one(ui, ctx, idx);
            });
            // A pane that receives what is typed says so, and says how many
            // terminals receive it. The user sees the panes of a split take the
            // typing at the same time.
            if receiver_panes.contains(&number) {
                if let Some(sign) = crate::multiexec::badge(true, receivers) {
                    draw_receiver_sign(ui, rect, &sign);
                }
            }
            // A pane that closed its tab changed the list of tabs, so the
            // other panes wait for the next frame.
            if self.tabs.len() != count {
                break;
            }
        }
        // The divider between the panes. One the mouse is on is drawn in a
        // lighter colour, so the user sees that it can be moved.
        let bars = split::divider_rects_at(self.split.mode, area, split::SPLITTER_PX, self.split.pos);
        let axes = split::divider_axes(self.split.mode);
        for (i, d) in bars.iter().enumerate() {
            let lit = axes.get(i).is_some_and(|a| hot.contains(a));
            ui.painter().rect_filled(*d, 0.0, if lit { theme::DIM() } else { theme::FRAME() });
        }
        // The pane with the keyboard focus gets a thin line in the accent
        // colour, the same colour the sidebar uses for the active tab.
        if let Some(pane) = focus_pane {
            if let Some(rect) = rects.get(pane) {
                // Grey, like the tab in front, while another program has the focus.
                let win_focused = ui.ctx().input(|i| i.viewport().focused).unwrap_or(true);
                ui.painter().rect_stroke(*rect, 0.0, Stroke::new(1.0_f32, theme::tab_accent(win_focused)), egui::StrokeKind::Inside);
            }
        }
    }

    /// Moves the dividers when the user drags them.
    ///
    /// The pointer decides where a divider goes, so it cannot run away from
    /// the mouse. The axes of the dividers the mouse is on are given back, so
    /// they can be drawn in a lighter colour.
    fn drag_dividers(&mut self, ui: &mut egui::Ui, area: egui::Rect) -> Vec<split::Axis> {
        drag_split_dividers(&mut self.split, ui, area)
    }

    /// Draws one terminal (or one file panel) in the area it is given.
    fn content_one(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, a: usize) {
        // ---------- helpers of the "the server's key changed" prompt ----------

        /// How often the text of a stopped terminal is looked at for OpenSSH's
        /// warning before the search is given up (about a second at 60 fps).
        const TRUST_SCANS: u32 = 60;

        /// The host and the port of an OpenSSH host spec: "[1.2.3.4]:2222" gives
        /// ("1.2.3.4", 2222), "example.com" gives ("example.com", 22).
        fn split_host_spec(spec: &str) -> (String, u16) {
            let s = spec.trim();
            if let Some(rest) = s.strip_prefix('[') {
                if let Some((host, tail)) = rest.split_once(']') {
                    let port = tail.strip_prefix(':').and_then(|p| p.parse::<u16>().ok()).unwrap_or(22);
                    return (host.to_string(), port);
                }
            }
            if let Some((host, port)) = s.rsplit_once(':') {
                if let Ok(port) = port.parse::<u16>() {
                    return (host.to_string(), port);
                }
            }
            (s.to_string(), 22)
        }

        /// The host spec OpenSSH writes for a session: "[1.2.3.4]:2222" for
        /// another port, "example.com" for the default one.
        fn host_spec(host: &str, port: u16) -> String {
            if port == 22 {
                host.to_string()
            } else {
                format!("[{host}]:{port}")
            }
        }

        /// Drops the old key of `spec` from the user's known_hosts with the
        /// OpenSSH helper. No console window is opened.
        #[cfg(windows)]
        fn forget_known_host(spec: &str) -> Result<(), String> {
            use std::os::windows::process::CommandExt;
            const SSH_KEYGEN: &str = r"C:\Windows\System32\OpenSSH\ssh-keygen.exe";
            let out = std::process::Command::new(SSH_KEYGEN)
                .arg("-R")
                .arg(spec)
                .creation_flags(0x08000000)
                .output()
                .map_err(|e| format!("{SSH_KEYGEN} 실행에 실패했습니다: {e}"))?;
            if !out.status.success() {
                let mut msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if msg.is_empty() {
                    msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
                }
                if msg.is_empty() {
                    msg = format!("종료 코드 {}", out.status);
                }
                return Err(format!("{SSH_KEYGEN}에서 이전 키를 제거할 수 없습니다: {msg}"));
            }
            Ok(())
        }

        /// The OpenSSH helper of Windows is not there.
        #[cfg(not(windows))]
        fn forget_known_host(_spec: &str) -> Result<(), String> {
            Err("이 시스템에서는 OpenSSH 도구를 사용할 수 없습니다.".into())
        }
        let opt = ViewOptions {
            font_px: self.font_px(),
            paste_right_click: self.settings.paste_right_click,
            copy_on_select: self.settings.copy_on_select,
            backspace_ctrl_h: self.settings.backspace_ctrl_h,
            paste_delay_ms: paste_delay_ms(self.settings.paste_delay_ms),
            request_focus: false,
        };
        let download_dir = self.download_dir();
        let follow = self.settings.follow_folder;
        let now = ctx.input(|i| i.time);
        let do_follow = now >= self.follow_at;
        if do_follow {
            self.follow_at = now + 1.0;
        }
        let mut close = false;
        let mut restart = false;
        let mut local_follow: Option<String> = None;
        // The tab whose log file was turned on or off in the drawing above.
        let mut log_toggle: Option<usize> = None;
        // True when this terminal took the keyboard focus.
        let mut got_focus = false;
        // The terminal that shows the solid cursor: the one the user is typing
        // in, or the tab in front when no terminal has the focus yet.
        let focus_tab = self.focus_tab();
        // The terminals a broadcast can reach. This is worked out before a
        // tab is borrowed, so the two borrows never overlap.
        let open_terminals = self.tab_numbers();
        // Bytes that go to every terminal when multi-execution mode is on.
        // They are collected here and sent after the tab is finished with.
        let mut to_broadcast: Vec<u8> = Vec::new();
        // The terminal the broadcast came from. It already has the bytes.
        let mut broadcast_from = 0usize;
        // The settings are read before the tab is borrowed, so the tab borrow
        // and the app borrow never overlap.
        let multi_exec = self.settings.multi_execution;
        let paste_delay = paste_delay_ms(self.settings.paste_delay_ms);
        // The number of the tab, read before the tab is borrowed. A pasted
        // line keeps this number, so it goes to the right terminal later.
        let tab_number = self.tabs[a].number;
        let tab = &mut self.tabs[a];
        let want_focus = std::mem::take(&mut tab.want_focus);
        match &mut tab.body {
            Body::Term { term, view, error, remote, pw_capture, log_path, auto_pw, .. } => {
                if let Some(e) = error {
                    ui.add_space(20.0);
                    ui.label(RichText::new(e.as_str()).color(theme::ERROR()));
                    if ui.button("다시 시도").clicked() {
                        restart = true;
                    }
                } else if let Some(t) = term {
                    t.poll_stopped();
                    // A saved password is typed once at its own login prompt, never
                    // at a prompt that asks for a new password.
                    if !t.stopped && auto_pw.iter().any(|l| !l.sent) {
                        auto_login(t, auto_pw);
                    }
                    // The "Find in terminal" box sits above the terminal.
                    if view.find.open {
                        find_bar(ui, t, view);
                    }
                    // The server of this tab. A prompt about another server is
                    // stale: the tab was closed and another took its place.
                    let server = match &tab.session.kind {
                        SessionKind::Ssh { host, port, .. } => Some((host.clone(), *port)),
                        _ => None,
                    };
                    // OpenSSH prints its "the host key changed" warning a moment
                    // before the session ends, so the text is scanned again while
                    // the terminal is stopped - but only until the warning is found.
                    if t.stopped {
                        // OpenSSH prints its "the host key changed" warning a moment
                        // before the session ends, so the text is scanned again while
                        // the terminal is stopped - but only until the warning is found,
                        // and never for every frame of a long-lived tab.
                        let scanned = self
                            .trust
                            .as_ref()
                            .filter(|p| p.tab == a)
                            .is_some_and(|p| p.change.is_some() || p.scans >= TRUST_SCANS);
                        if !scanned {
                            let change = term::host_key_changed(&t.all_text()).filter(|c| {
                                server.as_ref().is_some_and(|(h, p)| host_spec(h, *p) == c.host_spec)
                            });
                            match self.trust.as_mut().filter(|p| p.tab == a) {
                                Some(p) => {
                                    p.change = change;
                                    p.scans += 1;
                                }
                                None => {
                                    self.trust = Some(TrustPrompt { tab: a, change, error: String::new(), scans: 1 });
                                }
                            }
                        }
                    }
                    // A tab that runs again (the "r" key) has no prompt anymore.
                    if self.trust.as_ref().is_some_and(|p| p.tab == a) && !t.stopped {
                        self.trust = None;
                    }
                    // The banner's words are copied out: the borrow of the prompt
                    // has to end before the buttons may change it.
                    let prompt = self.trust.as_ref().filter(|p| p.tab == a).map(|p| (p.change.clone(), p.error.clone()));
                    let mut trust_click = false;
                    let mut close_click = false;
                    if let Some((Some(change), error)) = prompt.clone() {
                        egui::Frame::new()
                            .stroke(egui::Stroke::new(1.0f32, Color32::from_rgb(0xd4, 0xa0, 0x17)))
                            .fill(theme::WARN_BG())
                            .inner_margin(8.0)
                            .show(ui, |ui| {
                                let msg = if change.key_type.trim().is_empty() {
                                    format!(
                                        "서버의 키({})가 변경되었습니다(지문: {}). 서버를 다시 설치한 경우에만 새 키를 신뢰하세요. 그 외에는 관리자에게 문의하세요.",
                                        change.host_spec, change.fingerprint
                                    )
                                } else {
                                    format!(
                                        "서버의 {} 키({})가 변경되었습니다(지문: {}). 서버를 다시 설치한 경우에만 새 키를 신뢰하세요. 그 외에는 관리자에게 문의하세요.",
                                        change.key_type, change.host_spec, change.fingerprint
                                    )
                                };
                                ui.label(RichText::new(msg).color(theme::TEXT()));
                                if !error.is_empty() {
                                    ui.label(RichText::new(error).color(theme::ERROR()));
                                }
                                ui.horizontal(|ui| {
                                    if ui.button("새 키를 신뢰하고 다시 연결").clicked() {
                                        trust_click = true;
                                    }
                                    if ui.button("탭 닫기").clicked() {
                                        close_click = true;
                                    }
                                });
                            });
                    }
                    // The terminal in the pane the user types in shows a solid
                    // cursor; the other panes of a split show a hollow one.
                    // While another program has the focus, no pane takes the
                    // typing, so every cursor is hollow.
                    view.focused = focus_tab == Some(a) && ui.ctx().input(|i| i.viewport().focused).unwrap_or(true);
                    let out = term::view(ui, t, view, &ViewOptions { request_focus: want_focus, ..opt });
                    // This terminal took the keyboard focus. The flag is kept
                    // until the tab is no longer borrowed.
                    if out.focused {
                        got_focus = true;
                    }
                    // The log file of this terminal. The user sees where the text
                    // is written and can turn the log on or off at any time.
                    {
                        let log_on = log_path.is_some();
                        let path_text = log_path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if log_on { "Log" } else { "No log" })
                                    .color(if log_on {
                                        theme::OK()
                                    } else {
                                        theme::DIM()
                                    })
                                    .small(),
                            );
                            if log_on {
                                ui.label(RichText::new(path_text).color(theme::DIM()).small());
                            }
                            let button_text = if log_on { "Stop log" } else { "Start log" };
                            if ui.small_button(button_text).clicked() {
                                log_toggle = Some(tab_number);
                            }
                        });
                    }
                    if !out.typed.is_empty() {
                        // The bytes are a password when the session is waiting for
                        // one; a password belongs to one terminal only, so it is
                        // never sent to the others.
                        let is_password =
                            capture_password(t, pw_capture, &out.typed, remote.as_mut());
                        // Multi-execution mode: what is typed goes to every
                        // terminal. A password is the exception.
                        let route = crate::routing::input_targets(
                            tab_number,
                            &open_terminals,
                            crate::routing::Input {
                                multi_exec,
                                pasted: false,
                                paste_to_all: false,
                                is_password,
                            },
                        );
                        let d = crate::routing::delivery(tab_number, &route);
                        // The terminal in front gets the bytes right away, so
                        // the user sees what they type.
                        t.write(&out.typed);
                        // The other terminals get them as well. They are not
                        // in the list of the terminal in front, so nobody
                        // receives the bytes twice.
                        if !d.others.is_empty() {
                            broadcast_from = d.here;
                            to_broadcast.extend_from_slice(&out.typed);
                        }
                    }
                    // The bytes that came from the clipboard and went out in one
                    // piece, because no paste delay is set. A paste follows
                    // Ctrl+Shift+Insert and not the multi-execution mode: the
                    // original's own help says the commands are typed to all
                    // terminals and the paste needs that key.
                    if !out.pasted.is_empty() {
                        // A paste at a password prompt is a password too, and a
                        // password never leaves the terminal it was typed in.
                        let is_password =
                            capture_password(t, pw_capture, &out.pasted, remote.as_mut());
                        let route = crate::routing::input_targets(
                            tab_number,
                            &open_terminals,
                            crate::routing::Input {
                                multi_exec,
                                pasted: true,
                                paste_to_all: out.paste_to_all,
                                is_password,
                            },
                        );
                        let d = crate::routing::delivery(tab_number, &route);
                        // The terminal in front gets the bytes right away.
                        t.write(&out.pasted);
                        // The other terminals get them as well.
                        if !d.others.is_empty() {
                            broadcast_from = d.here;
                            to_broadcast.extend_from_slice(&out.pasted);
                        }
                    }
                    // A mouse report belongs to the terminal under the mouse, so
                    // it never goes to another one.
                    if !out.mouse.is_empty() {
                        let route = crate::routing::mouse_targets(tab_number);
                        let d = crate::routing::delivery(tab_number, &route);
                        if d.others.is_empty() {
                            t.write(&out.mouse);
                        }
                    }
                    // A pasted text is sent line by line, with a pause between the
                    // lines when a paste delay is set.
                    // Ctrl+Shift+Insert sends it to every open terminal.
                    let paste_everywhere = out.paste_to_all;
                    if !out.pasted_lines.is_empty() {
                        // The lines wait in a queue; one goes out every time the
                        // delay is over, so the program is never blocked.
                        let delay = paste_delay;
                        let route = crate::routing::paste_targets(
                            tab_number,
                            &open_terminals,
                            paste_everywhere,
                        );
                        let now = ctx.input(|i| i.time);
                        for (n, line) in out.pasted_lines.iter().enumerate() {
                            // Every line goes to every target exactly once.
                            // The terminal in front is in the queue as well,
                            // so it does not get a second copy right here.
                            let when = crate::routing::next_line_time(now, delay, n)
                                .unwrap_or(now);
                            self.paste_queue
                                .push_back((route.targets.clone(), line.clone(), when));
                        }
                    }
                    close = out.close_tab;
                    restart = out.restart;
                    if trust_click {
                        // The user vouches for the new key: the old one is dropped
                        // from the user's known_hosts and from the app's own file.
                        if let Some((Some(change), _)) = prompt {
                            match forget_known_host(&change.host_spec) {
                                Ok(()) => {
                                    let (host, port) = split_host_spec(&change.host_spec);
                                    crate::sftp::forget_host(&host, port);
                                    restart = true;
                                    if let Some(panel) = remote.as_mut() {
                                        panel.retry(ctx);
                                    }
                                    self.trust = None;
                                }
                                Err(e) => {
                                    if let Some(p) = self.trust.as_mut() {
                                        p.error = e;
                                    }
                                }
                            }
                        }
                    }
                    if close_click {
                        close = true;
                        self.trust = None;
                    }
                    if follow && do_follow && !t.stopped {
                        let line = t.cursor_line();
                        match remote {
                            Some(panel) => {
                                if let Some(p) = prompt_remote_dir(&line) {
                                    panel.follow(&p);
                                }
                            }
                            None => local_follow = prompt_local_dir(&line),
                        }
                    }
                }
            }
            Body::Sftp { panel } => {
                let pc = PanelContext { download_dir: &download_dir, ctx };
                egui::Frame::new().fill(theme::CONTENT_BG()).inner_margin(8).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    panel.ui(ui, &pc, true);
                });
            }
        }
        if let Some(p) = local_follow {
            self.local_panel.follow(&p);
        }
        // The terminal that took the keyboard focus. With a split it is the
        // pane the user is typing in.
        if got_focus {
            self.focused_tab = Some(a);
        }
        // Multi-execution mode: the bytes go to every terminal. The terminal
        // in front already has them, so it is left out here.
        if !to_broadcast.is_empty() {
            self.broadcast_except(&to_broadcast, broadcast_from);
        }
        // The log of a terminal can be turned on and off while it runs.
        if let Some(number) = log_toggle {
            self.toggle_log(number);
        }
        if close {
            self.close_tab(a);
        } else if restart {
            self.restart_tab(a, ctx);
            if let Some(t) = self.tabs.get_mut(a) {
                t.link.attempts = 0;
            }
        }
    }

    /// Turns the log of a terminal on or off.
    ///
    /// Turning it on starts a new file, so the text that was shown before is
    /// not in it. Turning it off closes the file.
    fn toggle_log(&mut self, number: usize) {
        // The program that runs in the terminal. It is copied out first, so
        // the tab can be borrowed afterwards.
        let spec = self
            .tabs
            .iter()
            .find(|t| t.number == number)
            .and_then(|t| match &t.body {
                Body::Term { spec, .. } => Some(spec.program.clone()),
                _ => None,
            });
        for tab in &mut self.tabs {
            if tab.number != number {
                continue;
            }
            if let Body::Term { term, log_path, .. } = &mut tab.body {
                let Some(t) = term.as_mut() else { continue };
                if log_path.is_some() {
                    t.stop_log();
                    *log_path = None;
                } else if let Some(program) = spec.as_ref() {
                    // A new file, so the log holds only what comes after.
                    let path = log_file_path(&LaunchSpec::program(program.clone(), Vec::new()));
                    if let Some(p) = t.start_log(path) {
                        *log_path = Some(p);
                    }
                }
            }
        }
    }

    /// Sends the next line of a slow paste when its time has come. One line
    /// goes out per call, so the program stays responsive while pasting.
    fn pump_paste_queue(&mut self, ctx: &egui::Context) {
        if self.paste_queue.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let (targets, line, when) = match self.paste_queue.pop_front() {
            Some(l) => l,
            None => return,
        };
        // The line waits until its own time is up.
        if now < when {
            // Put it back at the front and wait.
            self.paste_queue.push_front((targets, line, when));
            let wait = ((when - now) * 1000.0).ceil().max(1.0) as u64;
            ctx.request_repaint_after(std::time::Duration::from_millis(wait));
            return;
        }
        // The line goes to the terminals it was pasted into, even when the
        // person has changed to another tab in the meantime.
        for number in targets {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.number == number) {
                if let Body::Term { term: Some(t), .. } = &mut tab.body {
                    t.write(&line);
                }
            }
        }
        if !self.paste_queue.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    // ---------- windows ----------

    fn small_windows(&mut self, ctx: &egui::Context) {
        if let Some((i, name)) = &mut self.rename {
            let mut done: Option<bool> = None;
            egui::Window::new("탭 이름 바꾸기").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
                let r = ui.text_edit_singleline(name);
                r.request_focus();
                ui.horizontal(|ui| {
                    if ui.button("확인").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        done = Some(true);
                    }
                    if ui.button("취소").clicked() {
                        done = Some(false);
                    }
                });
            });
            if let Some(ok) = done {
                if ok {
                    if let Some(t) = self.tabs.get_mut(*i) {
                        t.title = name.trim().to_string();
                        t.renamed = true;
                    }
                }
                self.rename = None;
            }
        }
        // The folder dialog is taken out while it is drawn, so its result can
        // change the sessions and the folders without a second borrow.
        if let Some(mut d) = self.folder_dialog.take() {
            let tree = sessions::folder_tree(&self.sessions, &self.folders);
            let title = match d.mode {
                FolderDialogMode::New { .. } => "새 폴더",
                FolderDialogMode::Rename { .. } => "폴더 이름 바꾸기",
            };
            let location = match &d.mode {
                FolderDialogMode::New { parent } if !parent.is_empty() => Some(format!("위치: {}", folder_display(parent))),
                _ => None,
            };
            let mut open = true;
            let mut ok = false;
            let mut cancel = false;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .open(&mut open)
                .show(ctx, |ui| {
                    if let Some(loc) = &location {
                        ui.label(RichText::new(loc).color(theme::DIM()));
                    }
                    let r = ui.text_edit_singleline(&mut d.name);
                    r.request_focus();
                    if !d.error.is_empty() {
                        ui.colored_label(theme::ERROR(), &d.error);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("확인").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            ok = true;
                        }
                        if ui.button("취소").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            cancel = true;
                        }
                    });
                });
            if !open {
                cancel = true;
            }
            if !cancel {
                if ok {
                    match folder_dialog_target(&d.mode, &d.name, &tree) {
                        Ok(target) => {
                            match d.mode {
                                FolderDialogMode::New { .. } => {
                                    if !self.folders.contains(&target) {
                                        self.folders.push(target);
                                    }
                                }
                                FolderDialogMode::Rename { path } => {
                                    sessions::rename_folder(&mut self.sessions, &mut self.folders, &path, &target);
                                    if !self.folders.contains(&target) {
                                        self.folders.push(target);
                                    }
                                }
                            }
                            self.save_sessions();
                        }
                        Err(e) => {
                            d.error = e;
                            self.folder_dialog = Some(d);
                        }
                    }
                } else {
                    // Still open: nothing was pressed to finish it.
                    self.folder_dialog = Some(d);
                }
            }
        }
        self.settings_window(ctx);
        if self.about_open {
            let mut open = true;
            egui::Window::new("정보").collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.label(RichText::new(APP_NAME).size(20.0).strong());
                ui.label("SSH 주소록과 내장 파일 브라우저를 갖춘 탭형 터미널입니다.");
                ui.label(format!("저장 데이터: {}", sessions::config_dir().display()));
                ui.label("SSH 터미널은 이 컴퓨터의 OpenSSH 클라이언트를 사용합니다.");
                ui.label(format!("버전: {}", crate::update::current_version()));
                ui.add_space(4.0);
                match self.update_status.clone() {
                    Some(crate::update::UpdateStatus::Newer(r)) => {
                        ui.colored_label(theme::OK(), format!("새 버전 {}이 나왔습니다.", r.version));
                        self.update_install_ui(ui, ctx, &r);
                        if ui.button("릴리스 페이지 열기").clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(r.url.clone()));
                        }
                    }
                    Some(crate::update::UpdateStatus::UpToDate) => {
                        ui.label(RichText::new("최신 버전을 쓰고 있습니다.").color(theme::DIM()));
                    }
                    Some(crate::update::UpdateStatus::Failed(e)) => {
                        ui.label(RichText::new(e.as_str()).color(theme::DIM()));
                    }
                    None if self.update_rx.is_some() => {
                        ui.label(RichText::new("업데이트를 확인하는 중…").color(theme::DIM()));
                    }
                    None => {}
                }
                if ui.add_enabled(self.update_rx.is_none(), egui::Button::new("업데이트 확인")).clicked() {
                    self.start_update_check(ctx, true);
                }
            });
            self.about_open = open;
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if dropped.is_empty() {
            return;
        }
        let Some(a) = self.active else {
            self.toast = "파일을 업로드하려면 SSH 탭을 먼저 여세요.".into();
            return;
        };
        let panel = match &mut self.tabs[a].body {
            Body::Term { remote: Some(p), .. } => Some(p),
            Body::Sftp { panel } => Some(panel),
            _ => None,
        };
        match panel {
            Some(p) if p.can_upload() => p.upload_paths(dropped),
            _ => self.toast = "파일을 업로드하려면 먼저 서버에 연결하세요.".into(),
        }
    }

    fn screenshot_logic(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint();
        self.frame += 1;
        if self.frame >= 120 && !self.shot_sent {
            self.shot_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_reconnect(ctx);
        self.poll_update_check();
        if !self.started {
            self.started = true;
            // Screenshot checks open a terminal, except SHELLSTATION_DEMO=start, which
            // shows the real start screen (Home tab + session list).
            let demo_start = matches!(std::env::var("SHELLSTATION_DEMO").as_deref(), Ok("start") | Ok("folders") | Ok("folderdlg"));
            if self.settings.terminal_on_start || (self.screenshot.is_some() && !demo_start) {
                self.open_local(ctx);
            }
            if self.settings.check_updates && self.screenshot.is_none() {
                self.start_update_check(ctx, false);
            }
            // SHELLSTATION_THEME=light|dark shows a screenshot in that theme,
            // in memory only: the settings file is not written.
            if self.screenshot.is_some() {
                if let Ok(t) = std::env::var("SHELLSTATION_THEME") {
                    self.settings.light_theme = t == "light";
                    apply_theme(ctx, self.settings.light_theme);
                }
            }
            // For checking other screens in screenshot mode.
            match std::env::var("SHELLSTATION_DEMO").as_deref() {
                Ok("editor") => self.editor = Some(Editor::new(EditKind::Ssh)),
                Ok("serial") => {
                    let mut e = Editor::new(EditKind::Ssh);
                    e.switch_kind(EditKind::Serial);
                    self.editor = Some(e);
                }
                // The first saved session selected in the sidebar, with its details box.
                Ok("details") if !self.sessions.is_empty() => {
                    self.side = SideTab::Sessions;
                    self.active = None;
                    self.selected = Some(0);
                    self.details = Some(details::Details::for_editing(0, &self.sessions[0]));
                }
                // The username prompt shown for an SSH bookmark without a username.
                Ok("login") => {
                    let mut s = Session::new_ssh("203.0.113.10", 10022, "");
                    s.name = "203.0.113.10".into();
                    self.login = Some(LoginPrompt { session: s, user: String::new(), remember: true, focus: true });
                }
                // The session editor opened on the first saved session.
                Ok("edit0") if !self.sessions.is_empty() => {
                    self.editor = Some(Editor::from_session(0, &self.sessions[0]));
                }
                Ok("home") => self.active = None,
                // Session folders, made in memory only (nothing is saved): a
                // folder with a subfolder holding the first session, an empty
                // folder, and with "folderdlg" the new-folder dialog on top.
                Ok("folders") | Ok("folderdlg") if self.screenshot.is_some() => {
                    self.side = SideTab::Sessions;
                    self.active = None;
                    self.folders = vec!["업무".into(), "업무\\운영".into(), "테스트".into()];
                    if let Some(s) = self.sessions.first_mut() {
                        s.folder = "업무\\운영".into();
                    }
                    if std::env::var("SHELLSTATION_DEMO").as_deref() == Ok("folderdlg") {
                        self.folder_dialog = Some(FolderDialog {
                            mode: FolderDialogMode::New { parent: "업무".into() },
                            name: "백업".into(),
                            error: String::new(),
                        });
                    }
                }
                Ok("sessions") => {
                    self.side = SideTab::Sessions;
                    self.active = None;
                }
                // The split screen: four terminals in a 2x2 grid ("split"), or
                // two of them side by side ("split2"), or the same grid with the
                // divider moved ("splitmoved").
                Ok("split") | Ok("split2") | Ok("splitmoved") => {
                    let demo = std::env::var("SHELLSTATION_DEMO").unwrap_or_default();
                    let mode = match demo.as_str() {
                        "split" => split::SplitMode::Four,
                        "split2" => split::SplitMode::VerticalSplit,
                        _ => split::SplitMode::Four,
                    };
                    self.settings.split_mode = mode;
                    for _ in 0..3 {
                        self.open_local(ctx);
                    }
                    if demo == "splitmoved" {
                        // The divider was dragged to the right, as a user would.
                        self.split.pos = split::SplitPos { x: 0.64, y: 0.42 };
                    }
                }
                // One terminal only ("single"), whatever the settings file
                // says: the picture of a single terminal is the one the
                // original's window is compared with.
                Ok("single") => {
                    self.settings.split_mode = split::SplitMode::Single;
                }
                // The multi-execution mode on, in a 2x2 grid ("multiexec"): the
                // banner over the terminal, the sign in every pane and the
                // toolbar button in its "on" colour. "multiexec1" is the same
                // with one terminal only.
                Ok("multiexec") | Ok("multiexec1") => {
                    let demo = std::env::var("SHELLSTATION_DEMO").unwrap_or_default();
                    self.settings.split_mode = if demo == "multiexec" {
                        split::SplitMode::Four
                    } else {
                        split::SplitMode::Single
                    };
                    self.settings.multi_execution = true;
                    for _ in 0..4 {
                        self.open_local(ctx);
                    }
                }
                // The settings and the about window, for checking their labels.
                Ok("settings") => self.settings_open = true,
                Ok("about") => self.about_open = true,
                _ => {}
            }
        }
        // Ctrl + mouse wheel / Ctrl +/- changes the font size, like the original's menu.
        let zoom = ctx.input(|i| {
            let mut d = 0.0;
            if i.modifiers.ctrl && i.raw_scroll_delta.y != 0.0 {
                d += i.raw_scroll_delta.y.signum();
            }
            d
        });
        if zoom != 0.0 {
            self.change_font(zoom);
        }
        // Ctrl+F opens the "Find in terminal" box of the active tab.
        if ctx.input(|i| i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::F)) {
            self.open_find();
        }
        // Ctrl+Shift+M turns multi-execution mode on and off.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::M)) {
            self.settings.multi_execution = !self.settings.multi_execution;
            self.settings.save();
        }
        // Remote panels belonging to background tabs still read their replies.
        for t in &mut self.tabs {
            if let Body::Term { remote: Some(p), .. } = &mut t.body {
                p.poll();
            }
        }

        self.menu_bar(ctx);
        self.toolbar(ctx);
        self.sidebar(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG()).inner_margin(egui::Margin { left: 4, right: 4, top: 3, bottom: 4 }))
            .show(ctx, |ui| {
                self.tab_bar(ui, ctx);
                let r = ui.available_rect_before_wrap();
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
                self.content(&mut c, ctx);
                // The toast goes away by itself after TOAST_SECS (a new
                // message restarts the clock), or at once when clicked.
                let now = ctx.input(|i| i.time);
                if self.toast != self.toast_shown {
                    self.toast_shown = self.toast.clone();
                    self.toast_since = now;
                }
                if !self.toast.is_empty() && toast_expired(self.toast_since, now) {
                    self.toast.clear();
                    self.toast_shown.clear();
                }
                if !self.toast.is_empty() {
                    let tr = Rect::from_min_size(pos2(r.min.x + 10.0, r.max.y - 34.0), vec2(r.width() - 20.0, 26.0));
                    let resp = ui.interact(tr, ui.id().with("toast"), Sense::click());
                    ui.painter().rect_filled(tr, 4.0, theme::TAB_BLUE);
                    ui.painter().text(tr.left_center() + vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, &self.toast, FontId::proportional(13.0), Color32::WHITE);
                    let x = if resp.hovered() { Color32::WHITE } else { Color32::from_white_alpha(170) };
                    let c = tr.right_center() - vec2(16.0, 0.0);
                    let k = 4.0;
                    ui.painter().line_segment([c + vec2(-k, -k), c + vec2(k, k)], Stroke::new(1.5_f32, x));
                    ui.painter().line_segment([c + vec2(-k, k), c + vec2(k, -k)], Stroke::new(1.5_f32, x));
                    if resp.on_hover_text("클릭하면 닫힙니다").clicked() {
                        self.toast.clear();
                        self.toast_shown.clear();
                    } else {
                        // Wake up again when the toast is due to go.
                        let left = (self.toast_since + TOAST_SECS - now).max(0.05);
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
                    }
                }
                ui.allocate_rect(r, Sense::hover());
            });
        self.editor_window(ctx);
        self.connect_all_window(ctx);
        match self.snippets_win.show(ctx, &mut self.snippets) {
            Some(crate::snippets::SnippetAction::Send(b)) => self.send_to_terminals(&b, false),
            Some(crate::snippets::SnippetAction::SendToAll(b)) => self.send_to_terminals(&b, true),
            None => {}
        }
        self.login_window(ctx);
        self.small_windows(ctx);
        self.handle_dropped_files(ctx);
        self.screenshot_logic(ctx);
    }
}

/// Draws the folders directly under `level` ("" for the top level), each one
/// with its own folders and sessions inside, then the sessions that lie
/// directly under `level`. Clicks and menu choices go into `ev`.
/// How long a toast message at the bottom stays, in seconds (own design).
pub(crate) const TOAST_SECS: f64 = 5.0;

/// True when a toast that appeared at `since` has been shown long enough.
pub(crate) fn toast_expired(since: f64, now: f64) -> bool {
    now - since >= TOAST_SECS
}

/// What a pane of a split with no tab in it says (own design).
pub(crate) const EMPTY_PANE_HINT: &str = "빈 칸 · 탭을 더 열면 이 칸에 표시됩니다";

/// The hint of an empty input box, in `theme::HINT()`. The style's
/// `override_text_color` would otherwise draw it as bright as a typed value.
pub(crate) fn hint(text: &str) -> RichText {
    RichText::new(text).color(theme::HINT())
}

/// Moves the dividers of a split when the user drags them.
///
/// The pointer decides where a divider goes, so it cannot run away from the
/// mouse. The axes of the dividers the mouse is on are given back, so they can
/// be drawn in a lighter colour.
pub(crate) fn drag_split_dividers(
    split: &mut split::Split,
    ui: &mut egui::Ui,
    area: egui::Rect,
) -> Vec<split::Axis> {
    let mut hot: Vec<split::Axis> = Vec::new();
    let handles = split::divider_handles(split.mode, area, split::SPLITTER_PX, split.pos);
    for (i, (axis, handle)) in handles.iter().enumerate() {
        let resp = ui.interact(*handle, ui.id().with(("split_divider", i)), egui::Sense::drag());
        let under_mouse = resp.hovered();
        let dragging = resp.dragged();
        let pointer = resp.interact_pointer_pos();
        resp.on_hover_cursor(match axis {
            split::Axis::Vertical => egui::CursorIcon::ResizeHorizontal,
            split::Axis::Horizontal => egui::CursorIcon::ResizeVertical,
        });
        if under_mouse && !hot.contains(axis) {
            hot.push(*axis);
        }
        if dragging {
            if let Some(p) = pointer {
                split.drag_to(*axis, p, area, MIN_SPLIT_PANE_PX);
            }
        }
    }
    hot
}

/// Says true when a name is one of the fonts the program can draw with.
pub fn font_name_is_known(name: &str) -> bool {
    FONT_CHOICES.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
}

/// The name of the font file that goes with a font name. A font that is not
/// on the list falls back to D2Coding.
fn terminal_font_key(name: &str) -> &'static str {
    for (n, key) in FONT_CHOICES {
        if n.eq_ignore_ascii_case(name) {
            return key;
        }
    }
    FONT_CHOICES[0].1
}

/// The font family the terminal draws with. D2Coding leads the list, so the
/// terminal uses it, and the other fonts follow as fallbacks.
pub fn terminal_font_family() -> egui::FontFamily {
    egui::FontFamily::Name(FONT_FAMILY.into())
}

/// The text of a paste delay in the drop-down, the way the original shows it.
pub fn paste_delay_label(ms: u64) -> String {
    if ms == PASTE_DELAY_AUTO_ITEM {
        // "Auto" is the first item of the original's drop-down.
        "Auto".to_string()
    } else if ms == PASTE_DELAY_ITEM_OFFSET {
        // "no delay" is the second item.
        "지연 없음".to_string()
    } else {
        format!("{} ms", ms - PASTE_DELAY_ITEM_OFFSET)
    }
}

/// The pause in milliseconds that a drop-down item means. Auto and no delay
/// both mean no pause.
pub fn paste_delay_ms(item: u64) -> u64 {
    if item <= PASTE_DELAY_ITEM_OFFSET {
        0
    } else {
        item - PASTE_DELAY_ITEM_OFFSET
    }
}

/// Says true when a number is one of the items of the drop-down.
pub fn paste_delay_item_is_known(item: u64) -> bool {
    if item <= PASTE_DELAY_ITEM_OFFSET {
        return true;
    }
    PASTE_DELAY_CHOICES
        .iter()
        .any(|ms| ms + PASTE_DELAY_ITEM_OFFSET == item)
}

/// Vault key of a jump host; its user defaults to the session's user.
fn jump_vault_key(jump: &str, user: &str) -> Option<String> {
    let (ju, host, port) = crate::sftp::parse_jump(jump.trim())?;
    let ju = ju.unwrap_or_else(|| user.to_string());
    (!ju.is_empty()).then(|| vault::key(&ju, &host, port))
}

/// The file browser's connection, with the saved passwords decrypted.
fn remote_target(host: &str, port: u16, user: &str, key_file: &str, jump: &str) -> Target {
    let password = (!user.is_empty()).then(|| vault::load(&vault::key(user, host, port))).flatten();
    let jump_password = jump_vault_key(jump, user).and_then(|k| vault::load(&k));
    Target {
        host: host.to_string(),
        port,
        user: user.to_string(),
        key_file: key_file.to_string(),
        password,
        jump: jump.trim().to_string(),
        jump_password,
    }
}

/// Says true when the last line of the terminal asks for a password, in
/// English or in Korean.
///
/// The English rule is the original one: a line ending with `password:` or
/// naming a login with `'s password:`. The Korean rule is wide: a line that
/// ends with a colon (ASCII or full-width `：`) and names `암호` or `비밀번호`,
/// so `새암호:`, `암호 변경:` and `암호를 입력하십시오:` count too. Which of
/// them gets the saved password is a narrower question (`pick_auto_login`).
///
/// A new-password prompt is still a password prompt here: what is typed is
/// a password and never leaves its terminal. Only the saved password is kept
/// back from it (`is_new_password_prompt`).
///
/// This looks at the prompt only. The file browser is needed to keep the
/// password for later, not to recognise it, so a terminal without a browser
/// still knows its bytes are a password.
pub fn is_password_prompt(line: &str) -> bool {
    let line = line.to_lowercase();
    let line = line.trim_end();
    if line.ends_with("password:") || line.contains("'s password:") {
        return true;
    }
    (line.ends_with(':') || line.ends_with('：')) && (line.contains("암호") || line.contains("비밀번호"))
}

/// The question of a prompt line, without the login in front of it:
/// "(user@host) ...", "user@host's ..." or "user@host ...".
fn prompt_text(line: &str) -> &str {
    let l = line.trim();
    if let Some(r) = l.strip_prefix('(') {
        return match r.find(')') {
            // OpenSSH adds the login itself, so it is there twice when the
            // server's own prompt names it too.
            Some(i) if r[..i].contains('@') => prompt_text(&r[i + 1..]),
            _ => l,
        };
    }
    let first = l.split_whitespace().next().unwrap_or("");
    if first.contains('@') {
        &l[first.len()..]
    } else {
        l
    }
}

/// Says true when `line` is just the Korean login question: "암호:" or
/// "비밀번호:", maybe with a login in front and a space before the colon.
pub fn is_korean_login_prompt(line: &str) -> bool {
    let text = prompt_text(line).replace('：', ":");
    text.strip_suffix(':').is_some_and(|q| matches!(q.trim(), "암호" | "비밀번호"))
}

/// The words of a prompt that asks for a new password or asks for it again:
/// "New password:", "Retype new password:", "Re-enter password:",
/// "Password again:", "Confirm password:".
const NEW_PASSWORD_WORDS: [&str; 5] = ["new", "retype", "re-enter", "again", "confirm"];

/// The same in Korean. These are looked for anywhere in the question, because
/// Korean prompts are also written without spaces ("새암호:").
const NEW_PASSWORD_WORDS_KO: [&str; 5] = ["새", "다시", "재입력", "확인", "변경"];

/// Says true when the prompt text of `line` asks for a new password or asks
/// for it again, so the saved password must not be typed there. The caller
/// first makes sure the line is a password prompt (`is_password_prompt`).
///
/// The login in front of the prompt is dropped first (`prompt_text`), so a
/// user or host that contains one of the words ("new@h's password:",
/// "(confirm@new-db) 암호:") is not a new-password prompt. English is matched
/// word by word, so "renew" is not "new".
pub fn is_new_password_prompt(line: &str) -> bool {
    let text = prompt_text(line).to_lowercase();
    NEW_PASSWORD_WORDS_KO.iter().any(|w| text.contains(w))
        || text
            .split(|c: char| !c.is_alphanumeric() && c != '-')
            .any(|word| NEW_PASSWORD_WORDS.contains(&word.trim_matches('-')))
}

/// While the terminal shows a password prompt (English or Korean), keep what
/// is typed so the file sidebar can log in to the same server without asking
/// again.
///
/// Says true when the typed bytes were a password, new-password prompts
/// included. A password belongs to one terminal only, so it is never sent to
/// the other terminals.
///
/// The password is recognised from the prompt alone (`is_password_prompt`).
/// The file browser is only needed to keep the password for the next time, so
/// a terminal without a browser still recognises its password and keeps it
/// back.
pub fn capture_password(
    t: &Terminal,
    buf: &mut Option<String>,
    typed: &[u8],
    mut remote: Option<&mut FilePanel>,
) -> bool {
    // The prompt alone says the bytes are a password. The file browser is
    // only needed to keep it for later, so a terminal without one still
    // knows its bytes are a password.
    let prompting = is_password_prompt(&t.cursor_line());
    let mut was_password = false;
    for &b in typed {
        match b {
            b'\r' | b'\n' => {
                if let Some(pw) = buf.take() {
                    if !pw.is_empty() {
                        // Only the file browser needs the password; without
                        // one it is simply dropped again.
                        if let Some(panel) = remote.as_deref_mut() {
                            panel.offer_password(pw);
                        }
                    }
                }
            }
            0x7f | 0x08 => {
                if let Some(s) = buf {
                    s.pop();
                }
            }
            0x03 => *buf = None,
            _ => {
                if prompting {
                    was_password = true;
                    buf.get_or_insert_with(String::new).push(b as char);
                }
            }
        }
    }
    was_password
}

/// "user@host:~/dir$ " or "[user@host dir]$ " → the folder.
fn prompt_remote_dir(line: &str) -> Option<String> {
    let l = line.trim_end();
    let at = l.find('@')?;
    let rest = &l[at..];
    let colon = rest.find(':')?;
    let after = &rest[colon + 1..];
    let end = after.find(['$', '#'])?;
    let mut p = after[..end].trim();
    // A prompt in brackets, "[root@sgm:/home]#", closes the bracket before
    // the '#': the ']' is not part of the folder.
    if l.starts_with('[') {
        p = p.strip_suffix(']').unwrap_or(p).trim_end();
    }
    // A git branch shown after the folder, "~/www (main)$", is not part of it.
    if p.ends_with(')') {
        if let Some(i) = p.rfind(" (") {
            p = p[..i].trim_end();
        }
    }
    if p.starts_with('/') || p.starts_with('~') {
        Some(p.to_string())
    } else {
        None
    }
}

/// "PS C:\Users\me>" or "C:\Users\me>" → the folder.
fn prompt_local_dir(line: &str) -> Option<String> {
    let l = line.trim_end();
    let l = l.strip_prefix("PS ").unwrap_or(l);
    let gt = l.find('>')?;
    let p = &l[..gt];
    let b = p.as_bytes();
    if b.len() >= 3 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') && b[0].is_ascii_alphabetic() {
        Some(p.to_string())
    } else {
        None
    }
}

/// The OpenSSH client: the copy under System32 if it is installed, otherwise
/// `ssh.exe` when a PATH entry has one. None when neither exists.
fn ssh_program() -> Option<String> {
    let sys = r"C:\Windows\System32\OpenSSH\ssh.exe";
    if std::path::Path::new(sys).exists() {
        return Some(sys.to_string());
    }
    let on_path = std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join("ssh.exe").is_file()));
    on_path.then(|| "ssh.exe".to_string())
}

/// Index of the saved SSH bookmark for this server (host compared without case,
/// port and user exactly). Shell entries never match.
fn find_bookmark(sessions: &[Session], host: &str, port: u16, user: &str) -> Option<usize> {
    sessions.iter().position(|s| match &s.kind {
        SessionKind::Ssh { host: h, port: p, user: u, .. } => h.eq_ignore_ascii_case(host) && *p == port && u == user,
        SessionKind::Shell(_) | SessionKind::Serial(_) => false,
    })
}

fn with_user(s: &Session, user: &str) -> Session {
    let mut out = s.clone();
    if let SessionKind::Ssh { user: ref mut u, .. } = out.kind {
        *u = user.trim().to_string();
    }
    out
}

fn bookmark_index(sessions: &[Session], s: &Session) -> Option<usize> {
    let (s_host, s_port) = match &s.kind {
        SessionKind::Ssh { host, port, .. } => (host, *port),
        _ => return None,
    };
    sessions.iter().position(|cand| {
        if cand.name != s.name {
            return false;
        }
        match &cand.kind {
            SessionKind::Ssh { host, port, user, .. } => {
                host == s_host && *port == s_port && user.trim().is_empty()
            }
            SessionKind::Shell(_) | SessionKind::Serial(_) => false,
        }
    })
}

fn is_valid_username(user: &str) -> bool {
    let trimmed = user.trim();
    if trimmed.is_empty() || user.chars().any(char::is_whitespace) || trimmed.starts_with('-') {
        false
    } else {
        true
    }
}

fn tool_button(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str) -> bool {
    tool_button_resp(ui, icon, label, tip).clicked()
}

/// The same button as `tool_button`, but it also gives the response back, so
/// that a popup can be opened under it.
fn tool_button_resp(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(58.0, 48.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, theme::HEADER());
    }
    theme::draw_icon(ui.painter(), icon, Rect::from_center_size(pos2(r.center().x, r.min.y + 16.0), vec2(26.0, 26.0)));
    ui.painter().text(pos2(r.center().x, r.max.y - 8.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(12.0), theme::TEXT());
    resp.on_hover_text(tip)
}

/// The same button as `tool_button_resp`, but the icon keeps the accent
/// colour while the button is switched on.
fn tool_button_resp_on(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(58.0, 48.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, theme::HEADER());
    }
    let icon_rect = Rect::from_center_size(pos2(r.center().x, r.min.y + 16.0), vec2(26.0, 26.0));
    if on {
        theme::draw_icon_on(ui.painter(), icon, icon_rect);
    } else {
        theme::draw_icon(ui.painter(), icon, icon_rect);
    }
    ui.painter().text(pos2(r.center().x, r.max.y - 8.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(12.0), theme::TEXT());
    resp.on_hover_text(tip)
}

/// Draws the label that says the multi-execution mode is on.
///
/// The label lies in the strip above the terminal, so it never covers the
/// first line of the terminal.
pub(crate) fn draw_multiexec_banner(ui: &egui::Ui, strip: egui::Rect) {
    let Some(hint) = crate::multiexec::banner(true) else { return };
    let font = FontId::proportional(13.0);
    // The label is laid out in the width of the strip, so it never reaches
    // past it: in a narrow window it takes two lines.
    let galley = ui.painter().layout(hint.to_string(), font.clone(), theme::ACCENT, (strip.width() - 24.0).max(80.0));
    let size = galley.size();
    let rect = egui::Rect::from_center_size(strip.center(), size + vec2(20.0, 10.0));
    let p = ui.painter().with_clip_rect(strip);
    p.rect_filled(rect, 4.0, theme::WARN_BG());
    p.rect_stroke(rect, 4.0, Stroke::new(1.0f32, theme::ACCENT), egui::StrokeKind::Inside);
    p.galley(rect.min + vec2(10.0, 5.0), galley, theme::ACCENT);
}

/// The height the label of the multi-execution mode takes above the terminal.
///
/// It is 0 while the mode is off, so nothing is taken from the terminal then.
pub(crate) fn multiexec_banner_height(ui: &egui::Ui, width: f32, on: bool) -> f32 {
    if !on {
        return 0.0;
    }
    let Some(hint) = crate::multiexec::banner(true) else { return 0.0 };
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout(hint.to_string(), font.clone(), theme::ACCENT, (width - 24.0).max(80.0));
    galley.size().y + 10.0
}

/// Takes the strip above the terminal that the label of the multi-execution
/// mode needs, and draws the label in it.
///
/// The room is taken out of the area of the terminal, so the terminal starts
/// below the label and its first line stays free.
pub(crate) fn multiexec_strip(ui: &mut egui::Ui, area: egui::Rect, on: bool) -> f32 {
    let h = multiexec_banner_height(ui, area.width(), on);
    if h <= 0.0 {
        return 0.0;
    }
    let strip = egui::Rect::from_min_max(area.min, pos2(area.max.x, area.min.y + h));
    // The room is taken out of the layout, so everything below it starts
    // lower down.
    ui.allocate_space(vec2(area.width(), h));
    // The strip belongs to the terminal panel.
    ui.painter().rect_filled(strip, 0.0, theme::CONTENT_BG());
    draw_multiexec_banner(ui, strip);
    h
}

/// Draws the sign that marks a pane of a split as one of the receivers of the
/// multi-execution mode.
///
/// The sign sits in the bottom right corner of the pane, so the user can see
/// that the panes of a split take the typing at the same time. It is drawn
/// there and not at the top, because the label of the mode lies over the top
/// of the terminal.
pub(crate) fn draw_receiver_sign(ui: &egui::Ui, rect: egui::Rect, sign: &str) {
    let font = FontId::proportional(12.0);
    let p = ui.painter().with_clip_rect(rect);
    let size = p.layout_no_wrap(sign.to_string(), font.clone(), theme::ACCENT).size();
    let at = pos2(rect.max.x - size.x - 8.0, rect.max.y - size.y - 6.0);
    p.rect_filled(
        egui::Rect::from_min_max(at - vec2(4.0, 2.0), at + vec2(size.x + 2.0, size.y)),
        3.0,
        Color32::from_rgba_premultiplied(0x14, 0x14, 0x14, 0xcc),
    );
    p.text(at, egui::Align2::LEFT_CENTER, sign, font, theme::ACCENT);
}

fn big_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(170.0, 88.0), Sense::click());
    ui.painter().rect_filled(r, 6.0, if resp.hovered() { theme::TAB_BLUE } else { theme::FRAME() });
    theme::draw_icon(ui.painter(), icon, Rect::from_center_size(r.center() - vec2(0.0, 12.0), vec2(34.0, 34.0)));
    ui.painter().text(r.center_bottom() - vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(14.0), theme::TEXT());
    resp.clicked()
}

/// Sets up the fonts. The terminal draws with its own family, whose first
/// font is the one the person chose in the settings; D2Coding is the default.
fn setup_fonts(ctx: &egui::Context, terminal_font: &str) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
    let mut add = |name: &str, file: &str, family: egui::FontFamily, front: bool| {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            fonts.font_data.insert(name.to_owned(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            let list = fonts.families.entry(family).or_default();
            if front {
                list.insert(0, name.to_owned());
            } else {
                list.push(name.to_owned());
            }
        }
    };
    add("segoe", "segoeui.ttf", egui::FontFamily::Proportional, true);
    add("consolas", "consola.ttf", egui::FontFamily::Monospace, true);
    add("courier", "cour.ttf", egui::FontFamily::Monospace, false);
    // Korean text: D2Coding ships inside the exe (SIL OFL 1.1, assets/fonts), so
    // Hangul looks the same on every PC; its Hangul is exactly two cells wide,
    // which keeps the terminal grid aligned. Face 0 of the collection is the
    // regular weight. Malgun Gothic stays as a further fallback.
    // (inserted below, after the Windows fonts, ahead of Malgun Gothic)
    add("malgun", "malgun.ttf", egui::FontFamily::Proportional, false);
    add("malgun_mono", "malgun.ttf", egui::FontFamily::Monospace, false);
    add("symbol", "seguisym.ttf", egui::FontFamily::Monospace, false);
    static D2CODING: &[u8] = include_bytes!("../assets/fonts/D2Coding-Ver1.3.2-20180524-all.ttc");
    fonts.font_data.insert("d2coding".to_owned(), std::sync::Arc::new(egui::FontData { index: 0, ..egui::FontData::from_static(D2CODING) }));
    // The menus, lists and dialogs (Proportional) draw Hangul with Malgun
    // Gothic, a proportional face whose size and baseline match Segoe UI, so
    // "1.상하수도" does not jump between two fonts; D2Coding is only its
    // fallback. Monospace text keeps D2Coding ahead of Malgun Gothic, so
    // Hangul stays exactly two cells wide.
    {
        let list = fonts.families.entry(egui::FontFamily::Proportional).or_default();
        let at = list.iter().position(|n| n == "malgun").map(|i| i + 1).unwrap_or(list.len());
        list.insert(at, "d2coding".to_owned());
    }
    {
        let list = fonts.families.entry(egui::FontFamily::Monospace).or_default();
        let at = list.iter().position(|n| n.starts_with("malgun")).unwrap_or(list.len());
        list.insert(at, "d2coding".to_owned());
    }
    // The terminal draws with its own family. The font the person chose comes
    // first; the ones after it are only used for a character it does not have.
    let mut terminal = Vec::new();
    let chosen = terminal_font_key(terminal_font);
    terminal.push(chosen.to_owned());
    for fallback in ["d2coding", "consolas", "courier", "malgun_mono", "symbol"] {
        if fallback != chosen && fonts.font_data.contains_key(fallback) {
            terminal.push(fallback.to_owned());
        }
    }
    fonts.families.insert(egui::FontFamily::Name(FONT_FAMILY.into()), terminal);
    ctx.set_fonts(fonts);
}

/// Switches the main theme: the frame colours of `theme` and egui's own
/// widget style follow at once, the next frame is drawn in the new colours.
pub(crate) fn apply_theme(ctx: &egui::Context, light: bool) {
    theme::set_light(light);
    setup_style(ctx);
}

/// A toggle switch (a pill with a knob) bound to `on`. The knob slides to the
/// right and the pill takes the accent colour while it is on.
pub(crate) fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = vec2(2.0, 1.0) * ui.spacing().interact_size.y;
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let radius = 0.5 * rect.height();
        let fill = if *on { theme::ACCENT } else { theme::WIDGET_STROKE() };
        ui.painter().rect_filled(rect, radius, fill);
        let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        let knob = if resp.hovered() { 0.82 } else { 0.75 } * radius;
        ui.painter().circle_filled(pos2(x, rect.center().y), knob, Color32::WHITE);
    }
    resp
}

fn setup_style(ctx: &egui::Context) {
    let light = theme::is_light();
    ctx.options_mut(|o| {
        o.theme_preference = if light { egui::ThemePreference::Light } else { egui::ThemePreference::Dark }
    });
    ctx.set_visuals(if light { egui::Visuals::light() } else { egui::Visuals::dark() });
    ctx.style_mut(|s| {
        s.visuals.panel_fill = theme::BG();
        s.visuals.window_fill = theme::WINDOW();
        s.visuals.extreme_bg_color = theme::FIELD();
        s.visuals.override_text_color = Some(theme::TEXT());
        s.visuals.selection.bg_fill = theme::TAB_BLUE;
        s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0f32, theme::HEADER());
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0f32, theme::WIDGET_STROKE());
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
        s.spacing.item_spacing = vec2(6.0, 4.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_toast_goes_away_by_itself_after_a_few_seconds() {
        assert!(!toast_expired(10.0, 10.0), "a new toast is shown");
        assert!(!toast_expired(10.0, 10.0 + TOAST_SECS - 0.1), "it stays until its time is up");
        assert!(toast_expired(10.0, 10.0 + TOAST_SECS), "then it goes");
        assert!(TOAST_SECS >= 3.0 && TOAST_SECS <= 10.0, "long enough to read, short enough not to stay");
    }

    #[test]
    fn the_default_terminal_font_is_d2coding() {
        // The person asked for D2Coding as the terminal font.
        assert_eq!(FONT_NAME_DEFAULT, "D2Coding");
        assert_eq!(Settings::default().font_name, "D2Coding");
        // The original's own font is still named, because the original keeps
        // it under "Font2" and ships the font file itself.
        assert_eq!(FONT_NAME_ORIGINAL, "MobaFont");
        assert_eq!(FONT_NAME_KEY, "Font2");
        assert_eq!(FONT_HEIGHT_KEY, "FontHeight2");
    }

    #[test]
    fn the_d2coding_font_file_ships_with_the_program() {
        // The font is embedded, so the program works without the Windows font
        // folder and without the file being installed.
        static FONT: &[u8] = include_bytes!("../assets/fonts/D2Coding-Ver1.3.2-20180524-all.ttc");
        // A TrueType collection starts with the tag "ttcf".
        assert_eq!(&FONT[0..4], b"ttcf");
        // The number of faces in the collection.
        let faces = u32::from_be_bytes([FONT[8], FONT[9], FONT[10], FONT[11]]);
        assert_eq!(faces, 4);
        // The regular face is the one that is used.
        assert_eq!(FONT_CHOICES[0], ("D2Coding", "d2coding"));
    }

    #[test]
    fn only_a_font_the_program_knows_is_kept() {
        assert!(font_name_is_known("D2Coding"));
        assert!(font_name_is_known("d2coding"));
        assert!(font_name_is_known("Consolas"));
        assert!(font_name_is_known("Courier New"));
        assert!(!font_name_is_known("Comic Sans"));
        assert!(!font_name_is_known(""));
        // An unknown name falls back to the default.
        assert_eq!(terminal_font_key("Comic Sans"), "d2coding");
        assert_eq!(terminal_font_key("D2Coding"), "d2coding");
        assert_eq!(terminal_font_key("Consolas"), "consolas");
        assert_eq!(terminal_font_key("Courier New"), "courier");
    }

    #[test]
    fn the_terminal_font_is_loaded_and_keeps_its_shape() {
        // Set the fonts up the way the program does, then ask egui how wide
        // the characters are. This proves the font file really loads and that
        // the grid it draws is the one the font's own metrics describe.
        let ctx = egui::Context::default();
        setup_fonts(&ctx, FONT_NAME_DEFAULT);

        let font = FontId::new(20.0, terminal_font_family());
        // egui only builds the fonts inside a pass, the same way the program
        // draws them.
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|f| {
                let cw = f.glyph_width(&font, 'M');
                let ch = f.row_height(&font);
                assert!(cw > 0.0, "the font has no width");
                assert!(ch > 0.0, "the font has no height");

                // Latin letters, digits and the box-drawing characters all take
                // the same room: one cell.
                for c in ['M', 'i', '0', 'W', ' ', '\u{2500}', '\u{2502}', '\u{256d}', '\u{2591}'] {
                    assert!(
                        (f.glyph_width(&font, c) - cw).abs() < 0.001,
                        "the character {c:?} is not one cell wide",
                    );
                }
                // A Hangul syllable takes exactly two cells.
                for c in ['\u{ac00}', '\u{d55c}', '\u{ac01}'] {
                    assert!(
                        (f.glyph_width(&font, c) - cw * 2.0).abs() < 0.001,
                        "the Hangul character {c:?} is not two cells wide",
                    );
                }
                // The font really is the one that was asked for.
                assert!(f.has_glyph(&font, '\u{ac00}'), "the font has no Hangul");
                assert!(f.has_glyph(&font, '\u{2502}'), "the font has no box drawing");
            });
        });
    }

    #[test]
    fn the_terminal_draws_with_its_own_font_family() {
        // The terminal must not fall back to egui's own monospace font.
        match terminal_font_family() {
            egui::FontFamily::Name(name) => assert_eq!(&*name, FONT_FAMILY),
            other => panic!("the terminal uses {other:?}, not its own family"),
        }
    }

    #[test]
    fn prompts() {
        assert_eq!(prompt_remote_dir("root@box:~/www$ "), Some("~/www".into()));
        assert_eq!(prompt_remote_dir("me@h:/var/log# "), Some("/var/log".into()));
        assert_eq!(prompt_remote_dir("nothing here"), None);
        // A prompt in brackets: the ']' before '#' is not part of the folder.
        assert_eq!(prompt_remote_dir("[root@sgm:/home]# "), Some("/home".into()));
        assert_eq!(prompt_remote_dir("[root@sgm:/tmp]# cd /home/"), Some("/tmp".into()));
        assert_eq!(prompt_remote_dir("[me@h:~/src]$ "), Some("~/src".into()));
        // A folder whose own name ends in ']' keeps it when the prompt has no brackets.
        assert_eq!(prompt_remote_dir("me@h:/data/[old]$ "), Some("/data/[old]".into()));
        // A git branch after the folder is left out.
        assert_eq!(prompt_remote_dir("me@h:~/www (main)$ "), Some("~/www".into()));
        assert_eq!(prompt_local_dir("PS C:\\Users\\me> "), Some("C:\\Users\\me".into()));
        assert_eq!(prompt_local_dir("D:\\work>dir"), Some("D:\\work".into()));
    }
    #[test]
    fn local_program_path_is_not_a_remote_title() {
        assert_eq!(remote_title(r"C:\Windows\System32\OpenSSH\ssh.exe".into()), "");
        assert_eq!(remote_title("ssh.exe".into()), "");
        assert_eq!(remote_title("root@web: ~".into()), "root@web: ~");
    }

    #[test]
    fn tab_title_follows_remote_unless_renamed() {
        // no remote title: the saved name is kept
        assert_eq!(display_title("local", "", false), "local");
        assert_eq!(display_title("local", "   ", false), "local");
        // a remote title is shown
        assert_eq!(display_title("local", "vim notes.txt", false), "vim notes.txt");
        // a renamed tab always shows the user's name
        assert_eq!(display_title("Work", "vim notes.txt", true), "Work");
        // a long remote title is cut to 32 chars, ending with "…"
        let long = "a".repeat(40);
        let shown = display_title("x", &long, false);
        assert_eq!(shown.chars().count(), 32);
        assert!(shown.ends_with('…'));
        assert_eq!(display_title("x", &"b".repeat(32), false), "b".repeat(32));
        // a long user name is not cut
        assert_eq!(display_title(&long, "", true), long);
        // the tooltip uses the untruncated remote title
        assert_eq!(full_title("x", &long, false), long);
    }
    #[test]
    fn find_bookmark_matches_ssh_host_port_user() {
        let ssh = |name: &str, host: &str, port: u16, user: &str| Session {
            name: name.into(),
            folder: String::new(),
            kind: SessionKind::Ssh { host: host.into(), port, user: user.into(), key_file: "k.pem".into(), command: String::new(), jump: String::new() },
        };
        let shell = Session { name: "203.0.113.10".into(), folder: String::new(), kind: SessionKind::Shell(LocalShell::PowerShell) };
        let list = vec![shell, ssh("web", "10.0.0.1", 2222, "root"), ssh("box", "Example.COM", 22, "")];
        assert_eq!(find_bookmark(&list, "10.0.0.1", 2222, "root"), Some(1));
        assert_eq!(find_bookmark(&list, "10.0.0.1", 22, "root"), None);
        assert_eq!(find_bookmark(&list, "10.0.0.1", 2222, "bob"), None);
        assert_eq!(find_bookmark(&list, "example.com", 22, ""), Some(2));
        assert_eq!(find_bookmark(&list, "example.com", 22, "root"), None);
        // a local shell entry is never a server bookmark
        assert_eq!(find_bookmark(&list, "203.0.113.10", 22, ""), None);
    }
    #[test]
    fn jump_key_takes_the_session_user_by_default() {
        assert_eq!(jump_vault_key("gw:2222", "root"), Some("root@gw:2222".into()));
        assert_eq!(jump_vault_key("admin@GW", "root"), Some("admin@gw:22".into()));
        assert_eq!(jump_vault_key("", "root"), None);
        assert_eq!(jump_vault_key("gw", ""), None);
    }

    #[test]
    fn with_user_sets_the_user_and_keeps_host_port_key_command() {
        let original = Session {
            name: "srv".into(),
            folder: "fold".into(),
            kind: SessionKind::Ssh {
                host: "203.0.113.10".into(),
                port: 10022,
                user: "".into(),
                key_file: "key.pem".into(),
                command: "uptime".into(),
                jump: String::new(),
            },
        };
        let updated = with_user(&original, "  alice  ");
        assert_eq!(updated.name, "srv");
        assert_eq!(updated.folder, "fold");
        match updated.kind {
            SessionKind::Ssh { host, port, user, key_file, command, .. } => {
                assert_eq!(host, "203.0.113.10");
                assert_eq!(port, 10022);
                assert_eq!(user, "alice");
                assert_eq!(key_file, "key.pem");
                assert_eq!(command, "uptime");
            }
            _ => panic!("expected SSH session"),
        }
    }

    #[test]
    fn bookmark_index_finds_the_right_entry_and_ignores_shell_entries_and_entries_that_already_have_a_user() {
        let ssh = |name: &str, host: &str, port: u16, user: &str| Session {
            name: name.into(),
            folder: String::new(),
            kind: SessionKind::Ssh {
                host: host.into(),
                port,
                user: user.into(),
                key_file: "k.pem".into(),
                command: String::new(),
                jump: String::new(),
            },
        };
        let shell = |name: &str| Session {
            name: name.into(),
            folder: String::new(),
            kind: SessionKind::Shell(LocalShell::PowerShell),
        };

        let list = vec![
            shell("box"),
            ssh("box", "203.0.113.10", 10022, "existing"),
            ssh("other", "203.0.113.10", 10022, ""),
            ssh("box", "203.0.113.10", 22, ""),
            ssh("box", "10.0.0.1", 10022, ""),
            ssh("box", "203.0.113.10", 10022, "  "),
        ];

        let target = ssh("box", "203.0.113.10", 10022, "");
        assert_eq!(bookmark_index(&list, &target), Some(5));

        // Shell target returns None
        assert_eq!(bookmark_index(&list, &shell("box")), None);

        // When all matching SSH entries already have a user, returns None
        let with_users = vec![ssh("box", "203.0.113.10", 10022, "bob")];
        assert_eq!(bookmark_index(&with_users, &target), None);
    }

    #[test]
    fn is_valid_username_rules() {
        assert!(is_valid_username("alice"));
        assert!(is_valid_username("user-1"));
        assert!(!is_valid_username(""));
        assert!(!is_valid_username("   "));
        assert!(!is_valid_username(" alice"));
        assert!(!is_valid_username("alice "));
        assert!(!is_valid_username("ali ce"));
        assert!(!is_valid_username("-alice"));
        assert!(!is_valid_username(" -alice"));
    }
}
