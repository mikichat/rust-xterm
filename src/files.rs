//! File list used in the sidebar and in SFTP tabs: either this computer's
//! folders or a server's folders over SFTP.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant, SystemTime};

use egui::{vec2, RichText, Sense};

use crate::names;
use crate::sftp::{self, Cmd, Conn, Entry, Reply, Target};
use crate::theme::{self, Icon};

pub enum Source {
    Local,
    Remote(Remote),
}

pub struct Remote {
    pub target: Target,
    conn: Option<Conn>,
    pub connected: bool,
    pub home: String,
    need_password: Option<String>,
    failed: Option<String>,
    password: String,
    /// Password typed in the terminal's own login prompt (memory only).
    offered: Option<String>,
    ctx: Option<egui::Context>,
    /// Remote files open in a local editor; their saves are uploaded back.
    watches: Vec<Watch>,
}

/// How often the local copies of the files being edited are checked.
const WATCH_INTERVAL: Duration = Duration::from_secs(1);

/// Folder under the temp folder that holds the local copies of edited files.
const EDIT_DIR: &str = "ShellStation-edit";

/// Process creation flag: start a console program without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Extensions that Windows runs or follows instead of showing (programs, scripts,
/// shortcuts, registry files). Such a file is opened in notepad, so double-clicking
/// a remote file never starts code.
const RUNNABLE_EXTS: &[&str] = &[
    "exe", "com", "scr", "pif", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msp",
    "msc", "lnk", "url", "application", "appref-ms", "chm", "reg", "cpl", "dll", "ocx", "sys", "scf",
];

/// Characters cmd reads as syntax, or that can change how `start` splits its
/// arguments. A path with one of them goes to notepad, which gets the path without a shell.
const CMD_SPECIAL: &str = "&|<>^%!,;=\"";

/// A remote file opened in a local editor. The local copy is compared with
/// `seen` (what the server holds) once a second.
struct Watch {
    remote: String,
    local: PathBuf,
    /// Metadata the server copy matches (after a download or an upload).
    seen: FileStamp,
    /// Metadata seen by the previous check, while a change waits to settle.
    pending: Option<FileStamp>,
    last_check: Instant,
}

impl Watch {
    fn new(remote: String, local: PathBuf, seen: FileStamp) -> Watch {
        Watch { remote, local, seen, pending: None, last_check: Instant::now() }
    }
}

/// Length and modification time of a local file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    mtime: Option<SystemTime>,
}

/// Stamp of a local file; None when it is missing or not a file.
fn stamp_of(path: &Path) -> Option<FileStamp> {
    let md = std::fs::metadata(path).ok()?;
    if !md.is_file() {
        return None;
    }
    Some(FileStamp { len: md.len(), mtime: md.modified().ok() })
}

/// What one check of a watched file means.
#[derive(Debug, PartialEq, Eq)]
enum Settle {
    /// Same as the server copy.
    Unchanged,
    /// Changed for the first time: check again later.
    Waiting,
    /// Changed, and the same stamp was seen on two checks: upload now.
    Ready,
}

/// `seen` is what the server holds, `pending` the stamp of the previous check
/// when it differed, `now` the stamp of this check. A change is uploaded only
/// when two checks (at least a second apart) read the same stamp, so a file
/// caught halfway through a save is left alone.
fn settle(seen: FileStamp, pending: Option<FileStamp>, now: FileStamp) -> Settle {
    if now == seen {
        Settle::Unchanged
    } else if pending == Some(now) {
        Settle::Ready
    } else {
        Settle::Waiting
    }
}

/// True when a check is due: `WATCH_INTERVAL` or more after the last one.
fn is_due(last: Instant, now: Instant) -> bool {
    now.duration_since(last) >= WATCH_INTERVAL
}

enum Dialog {
    NewFolder(String),
    Rename { old: String, new: String },
    Delete { name: String, is_dir: bool },
}

pub struct FilePanel {
    pub source: Source,
    pub cwd: String,
    path_edit: String,
    entries: Vec<Entry>,
    selected: Option<String>,
    pub status: String,
    dialog: Option<Dialog>,
    last_followed: String,
}

/// What the panel needs from the app this frame.
pub struct PanelContext<'a> {
    /// Where downloads go (the folder shown in the local panel).
    pub download_dir: &'a Path,
    pub ctx: &'a egui::Context,
}

impl FilePanel {
    pub fn local() -> FilePanel {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"));
        let mut p = FilePanel {
            source: Source::Local,
            cwd: String::new(),
            path_edit: String::new(),
            entries: Vec::new(),
            selected: None,
            status: String::new(),
            dialog: None,
            last_followed: String::new(),
        };
        p.navigate(&home.to_string_lossy(), None);
        p
    }

    pub fn remote(target: Target) -> FilePanel {
        FilePanel {
            source: Source::Remote(Remote {
                target,
                conn: None,
                connected: false,
                home: String::new(),
                need_password: None,
                failed: None,
                password: String::new(),
                offered: None,
                ctx: None,
                watches: Vec::new(),
            }),
            cwd: String::new(),
            path_edit: String::new(),
            entries: Vec::new(),
            selected: None,
            status: String::new(),
            dialog: None,
            last_followed: String::new(),
        }
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.source, Source::Remote(_))
    }

    /// Starts the connection the first time the panel is shown.
    pub fn ensure_connected(&mut self, ctx: &egui::Context) {
        if let Source::Remote(r) = &mut self.source {
            r.ctx = Some(ctx.clone());
            if r.conn.is_none() && r.need_password.is_none() && r.failed.is_none() && !r.connected {
                r.conn = Some(sftp::connect(r.target.clone(), ctx.clone()));
                self.status = format!("{}에 연결 중…", r.target.host);
            }
        }
    }

    /// Forgets a failed connection attempt so the panel connects again.
    pub fn retry(&mut self, ctx: &egui::Context) {
        if let Source::Remote(r) = &mut self.source {
            r.failed = None;
            r.need_password = None;
        }
        self.ensure_connected(ctx);
    }

    pub fn navigate(&mut self, path: &str, ctx: Option<&egui::Context>) {
        match &mut self.source {
            Source::Local => {
                if path.is_empty() {
                    self.cwd.clear();
                    self.path_edit.clear();
                    self.entries = drives();
                    self.selected = None;
                    return;
                }
                match std::fs::read_dir(path) {
                    Ok(rd) => {
                        let mut v: Vec<Entry> = rd
                            .flatten()
                            .filter_map(|e| {
                                let md = e.metadata().ok()?;
                                Some(Entry {
                                    name: e.file_name().to_string_lossy().to_string(),
                                    is_dir: md.is_dir(),
                                    size: md.len(),
                                    mtime: 0,
                                })
                            })
                            .collect();
                        sftp::sort_entries(&mut v);
                        self.entries = v;
                        self.cwd = path.to_string();
                        self.path_edit = path.to_string();
                        self.selected = None;
                        self.status.clear();
                    }
                    Err(e) => self.status = format!("열 수 없습니다: {path} - {e}"),
                }
            }
            Source::Remote(r) => {
                if let Some(c) = &r.conn {
                    c.send(Cmd::List(path.to_string()));
                    self.status = "불러오는 중…".into();
                } else if let Some(ctx) = ctx {
                    let _ = ctx;
                }
            }
        }
    }

    fn refresh(&mut self) {
        let cwd = self.cwd.clone();
        self.navigate(&cwd, None);
    }

    /// Opens a path the user typed or the shell printed. On a server, a folder
    /// that does not read as UTF-8 is also tried with CP949 names (`sftp::open_listing`).
    fn open_typed(&mut self, path: &str) {
        if !self.is_remote() {
            self.navigate(path, None);
            return;
        }
        if let Source::Remote(r) = &self.source {
            if let Some(c) = &r.conn {
                c.send(Cmd::Open(path.to_string()));
                self.status = "불러오는 중…".into();
            }
        }
    }

    /// True when a server folder holds CP949 names, or the item being changed is one.
    /// New names are then written in CP949 where they can be (`names::send_name`).
    /// Always false for the local panel.
    fn in_legacy_folder(&self, item: Option<&str>) -> bool {
        matches!(self.source, Source::Remote(_))
            && (names::is_legacy(&self.cwd) || self.entries.iter().any(|e| names::is_legacy(&e.name)) || item.is_some_and(names::is_legacy))
    }

    /// The name to write for a name typed in a dialog (see `in_legacy_folder`).
    fn wire_name(&self, typed: &str, item: Option<&str>) -> String {
        names::send_name(typed, self.in_legacy_folder(item))
    }

    fn up(&mut self) {
        match self.source {
            Source::Local => {
                if self.cwd.is_empty() {
                    return;
                }
                let parent = Path::new(&self.cwd).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                self.navigate(&parent, None);
            }
            Source::Remote(_) => {
                let p = sftp::parent_of(&self.cwd);
                self.navigate(&p, None);
            }
        }
    }

    fn child_path(&self, name: &str) -> String {
        match self.source {
            Source::Local => {
                if self.cwd.is_empty() {
                    name.to_string()
                } else {
                    Path::new(&self.cwd).join(name).to_string_lossy().to_string()
                }
            }
            Source::Remote(_) => sftp::join(&self.cwd, name),
        }
    }

    /// Follows a folder printed by the shell prompt ("~" = the server's home).
    pub fn follow(&mut self, path: &str) {
        if path == self.last_followed {
            return;
        }
        self.last_followed = path.to_string();
        let full = if let Source::Remote(r) = &self.source {
            if !r.connected {
                return;
            }
            if let Some(rest) = path.strip_prefix('~') {
                format!("{}{}", r.home, rest)
            } else {
                path.to_string()
            }
        } else {
            path.to_string()
        };
        if full != self.cwd && full != names::display(&self.cwd) {
            self.open_typed(&full);
        }
    }

    /// Reads replies from the connection thread and checks the files being edited.
    /// Called every frame, also for the panels of background tabs.
    pub fn poll(&mut self) {
        self.read_replies();
        self.check_watches();
    }

    fn read_replies(&mut self) {
        let Source::Remote(r) = &mut self.source else { return };
        let Some(conn) = &r.conn else { return };
        let mut relist: Option<String> = None;
        // Set when a reply explains the end of the connection (a password prompt or a failure).
        let mut ended = false;
        let mut disconnected = false;
        loop {
            let reply = match conn.rx.try_recv() {
                Ok(reply) => reply,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            };
            match reply {
                Reply::Connected { home, fingerprint } => {
                    r.connected = true;
                    r.home = home;
                    r.password.clear();
                    self.status = format!("연결됨. 서버 키 SHA256 {}…", &fingerprint.get(..16).unwrap_or(""));
                }
                Reply::NeedPassword(m) => {
                    r.conn = None;
                    self.status.clear();
                    match (r.offered.take(), r.ctx.clone()) {
                        (Some(pw), Some(ctx)) => {
                            let mut t = r.target.clone();
                            t.password = Some(pw);
                            r.conn = Some(sftp::connect(t, ctx));
                            self.status = format!("{}에 연결 중…", r.target.host);
                        }
                        _ => r.need_password = Some(m),
                    }
                    ended = true;
                    break;
                }
                Reply::Failed(m) => {
                    r.failed = Some(m);
                    r.conn = None;
                    self.status.clear();
                    ended = true;
                    break;
                }
                Reply::Listing { path, entries } => {
                    self.cwd = path.clone();
                    self.path_edit = names::display(&path);
                    self.entries = entries;
                    self.selected = None;
                    if self.status == "불러오는 중…" {
                        self.status.clear();
                    }
                }
                Reply::Info(m) => self.status = m,
                Reply::Error(m) => self.status = m,
                Reply::Changed(dir) => {
                    if dir == self.cwd {
                        relist = Some(dir);
                    }
                }
                Reply::Downloaded { remote, local } => {
                    let name = names::display(&sftp::base_name(&remote));
                    match stamp_of(&local) {
                        Some(stamp) => {
                            match r.watches.iter_mut().find(|w| w.remote == remote) {
                                Some(w) => {
                                    w.local = local.clone();
                                    w.seen = stamp;
                                    w.pending = None;
                                    w.last_check = Instant::now();
                                }
                                None => r.watches.push(Watch::new(remote.clone(), local.clone(), stamp)),
                            }
                            self.status = match open_local(&local) {
                                Ok(()) => format!("{name} 편집기로 열었습니다 (저장하면 서버에 자동 업로드)"),
                                Err(m) => m,
                            };
                        }
                        None => self.status = format!("{name}: 내려받은 파일을 찾을 수 없습니다."),
                    }
                }
            }
        }
        // The thread ended without a reply that says why (it panicked, say): show the
        // retry screen. The files being edited stay watched.
        if disconnected && !ended {
            r.conn = None;
            r.connected = false;
            r.failed = Some("서버와의 연결이 예기치 않게 끊겼습니다. 다시 시도하세요.".into());
            self.status.clear();
        }
        if let Some(d) = relist {
            self.navigate(&d, None);
        }
    }

    /// Once a second per watched file: uploads a saved change that has settled
    /// (see `settle`) to the same remote path.
    fn check_watches(&mut self) {
        let Source::Remote(r) = &mut self.source else { return };
        if r.watches.is_empty() {
            return;
        }
        // Saves happen in another program, so the window may stay idle: ask for a
        // frame at the next check.
        if let Some(ctx) = &r.ctx {
            ctx.request_repaint_after(WATCH_INTERVAL);
        }
        let Some(conn) = &r.conn else { return };
        let now = Instant::now();
        for w in r.watches.iter_mut() {
            if !is_due(w.last_check, now) {
                continue;
            }
            w.last_check = now;
            let Some(stamp) = stamp_of(&w.local) else {
                // Missing, e.g. an editor is replacing it: look again next time.
                w.pending = None;
                continue;
            };
            match settle(w.seen, w.pending, stamp) {
                Settle::Unchanged => w.pending = None,
                Settle::Waiting => w.pending = Some(stamp),
                Settle::Ready => {
                    // Remember the stamp now, so the same change is not sent twice.
                    w.seen = stamp;
                    w.pending = None;
                    conn.send(Cmd::UploadTo { local: w.local.clone(), remote: w.remote.clone() });
                    if sftp::parent_of(&w.remote) == self.cwd {
                        let name = sftp::base_name(&w.remote);
                        if let Some(e) = self.entries.iter_mut().find(|e| e.name == name) {
                            e.size = stamp.len;
                        }
                    }
                }
            }
        }
    }

    /// "편집 종료": stops watching the files. A saved change that is not on the
    /// server yet is sent first; while disconnected, such a file stays watched so
    /// the change is not lost. The local copies stay where they are.
    fn stop_watching(&mut self) {
        let Source::Remote(r) = &mut self.source else { return };
        let conn = r.conn.as_ref();
        let mut kept = false;
        r.watches.retain(|w| {
            let unsent = stamp_of(&w.local).is_some_and(|s| s != w.seen);
            match (unsent, conn) {
                (false, _) => false,
                (true, Some(c)) => {
                    c.send(Cmd::UploadTo { local: w.local.clone(), remote: w.remote.clone() });
                    false
                }
                (true, None) => {
                    kept = true;
                    true
                }
            }
        });
        self.status = if kept {
            "올리지 못한 변경이 있어 편집을 유지합니다. 다시 연결되면 자동으로 올립니다.".into()
        } else {
            "편집을 마쳤습니다. 로컬 복사본은 임시 폴더에 남아 있습니다.".into()
        };
    }

    /// Edits a remote file: downloads a copy to the temp folder, opens it, and
    /// uploads it again on every save (see `check_watches`).
    fn edit_entry(&mut self, e: &Entry, pc: &PanelContext) {
        let remote_path = self.child_path(&e.name);
        let Source::Remote(r) = &mut self.source else { return };
        r.ctx = Some(pc.ctx.clone());
        // Already being edited: open the local copy again instead of downloading
        // over it, which would drop saved changes not yet uploaded.
        if let Some(w) = r.watches.iter().find(|w| w.remote == remote_path && w.local.exists()) {
            let local = w.local.clone();
            self.status = match open_local(&local) {
                Ok(()) => format!("{} 편집기로 다시 열었습니다", names::display(&e.name)),
                Err(m) => m,
            };
            return;
        }
        let local_file = edit_local_path(&std::env::temp_dir(), &r.target.host, r.target.port, &remote_path);
        match &r.conn {
            Some(c) => c.send(Cmd::DownloadTo { remote: remote_path, local_file }),
            None => self.status = "서버에 연결되어 있지 않습니다.".into(),
        }
    }

    /// The terminal saw a password typed at a login prompt: use it here too.
    pub fn offer_password(&mut self, pw: String) {
        let Source::Remote(r) = &mut self.source else { return };
        if r.connected {
            return;
        }
        if r.need_password.is_some() {
            if let Some(ctx) = r.ctx.clone() {
                let mut t = r.target.clone();
                t.password = Some(pw);
                r.need_password = None;
                r.conn = Some(sftp::connect(t, ctx));
                self.status = format!("{}에 연결 중…", r.target.host);
            }
        } else {
            r.offered = Some(pw);
        }
    }

    pub fn upload_paths(&mut self, paths: Vec<PathBuf>) {
        if let Source::Remote(r) = &self.source {
            if let Some(c) = &r.conn {
                let legacy = self.in_legacy_folder(None);
                for p in paths {
                    c.send(Cmd::Upload { local: p, remote_dir: self.cwd.clone(), legacy });
                }
            }
        }
    }

    pub fn can_upload(&self) -> bool {
        matches!(&self.source, Source::Remote(r) if r.connected)
    }

    /// Double-click (and the "열기" / "편집" menu items): folders open, local files
    /// open in Explorer, remote files are edited.
    fn open_entry(&mut self, e: &Entry, pc: &PanelContext) {
        let path = self.child_path(&e.name);
        if e.is_dir {
            self.navigate(&path, Some(pc.ctx));
        } else if self.is_remote() {
            self.edit_entry(e, pc);
        } else {
            let _ = std::process::Command::new("explorer.exe").arg(&path).spawn();
        }
    }

    fn download_selected(&mut self, pc: &PanelContext) {
        let Some(name) = self.selected.clone() else {
            self.status = "먼저 파일 또는 폴더를 선택하세요.".into();
            return;
        };
        if let Source::Remote(r) = &self.source {
            if let Some(c) = &r.conn {
                c.send(Cmd::Download { remote: sftp::join(&self.cwd, &name), local_dir: pc.download_dir.to_path_buf() });
            }
        }
    }

    fn pick_upload(&mut self) {
        if let Some(files) = rfd::FileDialog::new().set_title("서버에 업로드").pick_files() {
            self.upload_paths(files);
        }
    }

    fn apply_dialog(&mut self, d: Dialog) {
        match d {
            Dialog::NewFolder(name) if !name.trim().is_empty() => {
                let p = self.child_path(&self.wire_name(name.trim(), None));
                match &self.source {
                    Source::Local => {
                        if let Err(e) = std::fs::create_dir(&p) {
                            self.status = format!("폴더를 만들 수 없습니다: {e}");
                        }
                        self.refresh();
                    }
                    Source::Remote(r) => {
                        if let Some(c) = &r.conn {
                            c.send(Cmd::Mkdir(p));
                        }
                    }
                }
            }
            // Nothing changed in the dialog: nothing to do.
            Dialog::Rename { old, new } if !new.trim().is_empty() && new != names::display(&old) => {
                let from = self.child_path(&old);
                let to = self.child_path(&self.wire_name(new.trim(), Some(&old)));
                match &self.source {
                    Source::Local => {
                        if let Err(e) = std::fs::rename(&from, &to) {
                            self.status = format!("이름을 바꿀 수 없습니다: {e}");
                        }
                        self.refresh();
                    }
                    Source::Remote(r) => {
                        if let Some(c) = &r.conn {
                            c.send(Cmd::Rename { from, to });
                        }
                    }
                }
            }
            Dialog::Delete { name, is_dir } => {
                let p = self.child_path(&name);
                match &self.source {
                    Source::Local => {
                        let r = if is_dir { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                        if let Err(e) = r {
                            self.status = format!("삭제할 수 없습니다: {e}");
                        }
                        self.refresh();
                    }
                    Source::Remote(r) => {
                        if let Some(c) = &r.conn {
                            c.send(Cmd::Delete { path: p, is_dir });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Draws the panel. `big` is the SFTP tab layout (wider columns).
    pub fn ui(&mut self, ui: &mut egui::Ui, pc: &PanelContext, big: bool) {
        self.poll();

        // Login form for a server that needs a password.
        if let Source::Remote(r) = &mut self.source {
            if let Some(msg) = r.need_password.clone() {
                ui.add_space(12.0);
                ui.label(RichText::new(msg).color(theme::TEXT()));
                ui.add_space(4.0);
                let resp = ui.add(egui::TextEdit::singleline(&mut r.password).password(true).desired_width(f32::INFINITY).hint_text(crate::app::hint("비밀번호")));
                let go = ui.button("연결").clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if go {
                    let mut t = r.target.clone();
                    t.password = Some(r.password.clone());
                    r.need_password = None;
                    r.conn = Some(sftp::connect(t, pc.ctx.clone()));
                    self.status = format!("{}에 연결 중…", r.target.host);
                }
                return;
            }
            if let Some(msg) = r.failed.clone() {
                ui.add_space(12.0);
                let shown = msg.strip_prefix("[HOST-KEY-CHANGED] ").unwrap_or(&msg);
                ui.label(RichText::new(shown).color(theme::ERROR()));
                // A changed server key is the one failure the user can clear
                // here: forget the remembered fingerprint and connect again.
                let key_changed = msg.starts_with("[HOST-KEY-CHANGED]");
                let mut try_again = false;
                let mut trust_key = false;
                ui.horizontal(|ui| {
                    try_again = ui.button("다시 시도").clicked();
                    if key_changed {
                        trust_key = ui.button("새 키 신뢰").clicked();
                    }
                });
                if try_again {
                    r.failed = None;
                }
                if trust_key {
                    sftp::forget_host(&r.target.host, r.target.port);
                    r.failed = None;
                }
                return;
            }
            if !r.connected {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(self.status.clone()).color(theme::DIM()));
                });
                return;
            }
        }

        // Toolbar
        let remote = self.is_remote();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_button(ui, Icon::Up, "상위 폴더") {
                self.up();
            }
            if remote {
                if icon_button(ui, Icon::Download, "선택 항목 다운로드(로컬 파일 목록에 열려 있는 폴더로)") {
                    self.download_selected(pc);
                }
                if icon_button(ui, Icon::Upload, "이 폴더에 파일 업로드(여기에 파일을 끌어다 놓을 수도 있습니다)") {
                    self.pick_upload();
                }
            }
            if icon_button(ui, Icon::Refresh, "새로 고침") {
                self.refresh();
            }
            if icon_button(ui, Icon::HomeFolder, "홈 폴더") {
                let home = match &self.source {
                    Source::Local => dirs::home_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
                    Source::Remote(r) => r.home.clone(),
                };
                self.navigate(&home, Some(pc.ctx));
            }
            if icon_button(ui, Icon::NewFolder, "새 폴더") {
                self.dialog = Some(Dialog::NewFolder(String::new()));
            }
            if icon_button(ui, Icon::Rename, "선택 항목 이름 바꾸기") {
                if let Some(s) = self.selected.clone() {
                    self.dialog = Some(Dialog::Rename { new: names::display(&s), old: s });
                }
            }
            if icon_button(ui, Icon::Delete, "선택 항목 삭제") {
                if let Some(s) = self.selected.clone() {
                    let is_dir = self.entries.iter().any(|e| e.name == s && e.is_dir);
                    self.dialog = Some(Dialog::Delete { name: s, is_dir });
                }
            }
            if !remote && icon_button(ui, Icon::Explorer, "이 폴더를 탐색기로 열기") && !self.cwd.is_empty() {
                let _ = std::process::Command::new("explorer.exe").arg(&self.cwd).spawn();
            }
        });

        // Path box
        let path_resp = ui.add(
            egui::TextEdit::singleline(&mut self.path_edit)
                .desired_width(f32::INFINITY)
                .text_color(theme::TEXT())
                .font(egui::TextStyle::Body),
        );
        if path_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let typed = self.path_edit.clone();
            if typed == names::display(&self.cwd) {
                // Not edited: go to the real folder, whose stored name may differ from the text shown.
                let cwd = self.cwd.clone();
                self.navigate(&cwd, Some(pc.ctx));
            } else {
                self.open_typed(&typed);
            }
        }

        // Dialogs (inline)
        if let Some(d) = &mut self.dialog {
            let mut done: Option<bool> = None;
            egui::Frame::new().fill(theme::HEADER()).inner_margin(6).show(ui, |ui| match d {
                Dialog::NewFolder(name) => {
                    ui.label("새 폴더 이름:");
                    let r = ui.text_edit_singleline(name);
                    r.request_focus();
                    ui.horizontal(|ui| {
                        if ui.button("만들기").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            done = Some(true);
                        }
                        if ui.button("취소").clicked() {
                            done = Some(false);
                        }
                    });
                }
                Dialog::Rename { new, .. } => {
                    ui.label("새 이름:");
                    let r = ui.text_edit_singleline(new);
                    r.request_focus();
                    ui.horizontal(|ui| {
                        if ui.button("이름 바꾸기").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            done = Some(true);
                        }
                        if ui.button("취소").clicked() {
                            done = Some(false);
                        }
                    });
                }
                Dialog::Delete { name, is_dir } => {
                    ui.label(format!("{} \"{}\" 삭제?", if *is_dir { "폴더" } else { "파일" }, names::display(name.as_str())));
                    ui.horizontal(|ui| {
                        if ui.button("삭제").clicked() {
                            done = Some(true);
                        }
                        if ui.button("취소").clicked() {
                            done = Some(false);
                        }
                    });
                }
            });
            if let Some(ok) = done {
                let d = self.dialog.take().unwrap();
                if ok {
                    self.apply_dialog(d);
                }
            }
        }

        // Header
        let size_w = if big { 110.0 } else { 62.0 };
        let (hdr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        ui.painter().rect_filled(hdr, 0.0, theme::HEADER());
        let small = egui::FontId::proportional(12.0);
        ui.painter().text(hdr.left_center() + vec2(20.0, 0.0), egui::Align2::LEFT_CENTER, "이름", small.clone(), theme::TEXT());
        ui.painter().text(hdr.right_center() - vec2(size_w - 4.0, 0.0), egui::Align2::LEFT_CENTER, "크기 (KB)", small.clone(), theme::TEXT());
        ui.painter().line_segment(
            [hdr.right_top() - vec2(size_w, 0.0), hdr.right_bottom() - vec2(size_w, 0.0)],
            egui::Stroke::new(1.0f32, theme::BG()),
        );

        // Rows
        let row_h = 17.0;
        let mut open: Option<Entry> = None;
        let mut new_dialog: Option<Dialog> = None;
        let mut want_download = false;
        let watching = match &self.source {
            Source::Remote(r) => r.watches.len(),
            Source::Local => 0,
        };
        let watch_h = if watching > 0 { 22.0 } else { 0.0 };
        let status_h = if self.status.is_empty() { 0.0 } else { 20.0 };
        let list_h = (ui.available_height() - status_h - watch_h).max(40.0);
        let has_parent = match self.source {
            Source::Local => !self.cwd.is_empty(),
            Source::Remote(_) => self.cwd != "/",
        };
        let parent_row = Entry { name: "..".into(), is_dir: true, size: 0, mtime: 0 };
        let rows: Vec<Entry> = if has_parent {
            std::iter::once(parent_row).chain(self.entries.iter().cloned()).collect()
        } else {
            self.entries.clone()
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for i in range {
                let e = &rows[i];
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let selected = self.selected.as_deref() == Some(e.name.as_str());
                if selected {
                    ui.painter().rect_filled(rect, 0.0, theme::ROW_SEL);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 0.0, theme::PANEL());
                }
                let icon_r = egui::Rect::from_min_size(rect.min + vec2(3.0, 1.0), vec2(15.0, 15.0));
                let icon = if e.name == ".." { Icon::Up } else if e.is_dir { Icon::Folder } else { Icon::File };
                theme::draw_icon(ui.painter(), icon, icon_r);
                let name_clip = egui::Rect::from_min_max(rect.min, rect.max - vec2(size_w, 0.0));
                ui.painter().with_clip_rect(name_clip).text(
                    rect.left_center() + vec2(22.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    &names::display(&e.name),
                    small.clone(),
                    theme::TEXT(),
                );
                if !e.is_dir {
                    ui.painter().text(
                        rect.right_center() - vec2(size_w - 6.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        size_kb(e.size).to_string(),
                        small.clone(),
                        theme::TEXT(),
                    );
                }
                if resp.clicked() && e.name != ".." {
                    self.selected = Some(e.name.clone());
                }
                if resp.double_clicked() {
                    open = Some(e.clone());
                }
                if e.name != ".." {
                    resp.context_menu(|ui| {
                        self.selected = Some(e.name.clone());
                        if remote && !e.is_dir {
                            if ui.button("편집 (로컬 편집기)").clicked() {
                                open = Some(e.clone());
                                ui.close_menu();
                            }
                            if ui.button("다운로드").clicked() {
                                want_download = true;
                                ui.close_menu();
                            }
                        } else if ui.button("열기").clicked() {
                            open = Some(e.clone());
                            ui.close_menu();
                        }
                        if remote && e.is_dir && ui.button("폴더 다운로드").clicked() {
                            want_download = true;
                            ui.close_menu();
                        }
                        if ui.button("이름 바꾸기").clicked() {
                            new_dialog = Some(Dialog::Rename { old: e.name.clone(), new: names::display(&e.name) });
                            ui.close_menu();
                        }
                        if ui.button("삭제").clicked() {
                            new_dialog = Some(Dialog::Delete { name: e.name.clone(), is_dir: e.is_dir });
                            ui.close_menu();
                        }
                        if ui.button("새 폴더").clicked() {
                            new_dialog = Some(Dialog::NewFolder(String::new()));
                            ui.close_menu();
                        }
                    });
                }
            }
        });
        if watching > 0 {
            let mut stop = false;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("편집 중: {watching}개 파일 (저장하면 자동 업로드)")).small().color(theme::DIM()),
                );
                stop = ui.small_button("편집 종료").clicked();
            });
            if stop {
                self.stop_watching();
            }
        }
        if !self.status.is_empty() {
            ui.label(RichText::new(self.status.clone()).small().color(theme::DIM()));
        }
        if let Some(d) = new_dialog {
            self.dialog = Some(d);
        }
        if want_download {
            self.download_selected(pc);
        }
        if let Some(e) = open {
            if e.name == ".." {
                self.up();
            } else {
                self.open_entry(&e, pc);
            }
        }
    }
}

/// Sizes in whole kilobytes, rounded up (0 stays 0; estimated from the original's list).
fn size_kb(bytes: u64) -> u64 {
    bytes.div_ceil(1024)
}

/// Local copy of one remote file: `<temp_root>/ShellStation-edit/<hash>/<file name>`.
/// The hash of host, port and remote path keeps same-named files apart.
fn edit_local_path(temp_root: &Path, host: &str, port: u16, remote: &str) -> PathBuf {
    let key = format!("{host}:{port}:{remote}");
    temp_root
        .join(EDIT_DIR)
        .join(format!("{:016x}", fnv1a(&key)))
        .join(names::local_file_name(&sftp::base_name(remote)))
}

/// 64-bit FNV-1a. Unlike the std hasher it gives the same value in every run,
/// so a file always lands in the same folder.
fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// True when the local copy goes to notepad instead of the Windows default program:
/// no extension, a program/script/shortcut extension, or a path cmd would misread.
fn needs_plain_editor(path: &Path) -> bool {
    if path.to_string_lossy().chars().any(|c| CMD_SPECIAL.contains(c)) {
        return true;
    }
    match path.extension() {
        None => true,
        Some(ext) => {
            let ext = ext.to_string_lossy().to_ascii_lowercase();
            RUNNABLE_EXTS.contains(&ext.as_str())
        }
    }
}

/// Opens a local copy with the Windows default program (`cmd /C start`, no console
/// window). Files that need notepad (see `needs_plain_editor`), and the case where
/// cmd cannot start, go to notepad.
fn open_local(path: &Path) -> Result<(), String> {
    if !needs_plain_editor(path) {
        let started = std::process::Command::new("cmd")
            .arg("/C")
            .arg("start")
            .arg("")
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        if started.is_ok() {
            return Ok(());
        }
    }
    std::process::Command::new("notepad.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("편집기를 열 수 없습니다: {e}"))
}

fn drives() -> Vec<Entry> {
    (b'A'..=b'Z')
        .map(|d| format!("{}:\\", d as char))
        .filter(|p| Path::new(p).exists())
        .map(|p| Entry { name: p, is_dir: true, size: 0, mtime: 0 })
        .collect()
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 2.0, theme::HEADER());
    }
    theme::draw_icon(ui.painter(), icon, rect.shrink(2.0));
    resp.on_hover_text(tip).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(len: u64, secs: u64) -> FileStamp {
        FileStamp { len, mtime: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)) }
    }

    #[test]
    fn settle_is_unchanged_when_the_server_copy_matches() {
        assert_eq!(settle(stamp(10, 1), None, stamp(10, 1)), Settle::Unchanged);
        // A change that is undone again clears the wait.
        assert_eq!(settle(stamp(10, 1), Some(stamp(12, 2)), stamp(10, 1)), Settle::Unchanged);
    }

    #[test]
    fn settle_waits_for_a_second_matching_check() {
        assert_eq!(settle(stamp(10, 1), None, stamp(12, 2)), Settle::Waiting);
    }

    #[test]
    fn settle_uploads_when_two_checks_agree() {
        assert_eq!(settle(stamp(10, 1), Some(stamp(12, 2)), stamp(12, 2)), Settle::Ready);
    }

    #[test]
    fn settle_keeps_waiting_while_the_file_still_changes() {
        // Emptied by a save, then written in full: the full copy is not sent yet.
        assert_eq!(settle(stamp(10, 1), Some(stamp(0, 2)), stamp(12, 3)), Settle::Waiting);
    }

    #[test]
    fn settle_sees_a_new_mtime_with_the_same_length_as_a_change() {
        assert_eq!(settle(stamp(10, 1), None, stamp(10, 5)), Settle::Waiting);
    }

    #[test]
    fn checks_are_at_most_one_per_second() {
        let t = Instant::now();
        assert!(!is_due(t, t + Duration::from_millis(999)));
        assert!(is_due(t, t + WATCH_INTERVAL));
        assert!(is_due(t, t + Duration::from_secs(5)));
    }

    #[test]
    fn fnv1a_matches_the_published_values() {
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn edit_path_keeps_the_file_name_under_the_edit_folder() {
        // Only the path is built here; nothing is created.
        let root = std::env::temp_dir();
        let p = edit_local_path(&root, "10.0.0.1", 22, "/home/a/report.txt");
        assert!(p.starts_with(root.join(EDIT_DIR)));
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("report.txt"));
    }

    #[test]
    fn edit_path_is_stable_and_separates_same_named_files() {
        let root = std::env::temp_dir();
        let a = edit_local_path(&root, "10.0.0.1", 22, "/a/x.txt");
        assert_eq!(a, edit_local_path(&root, "10.0.0.1", 22, "/a/x.txt"));
        assert_ne!(a.parent(), edit_local_path(&root, "10.0.0.1", 22, "/b/x.txt").parent());
        assert_ne!(a.parent(), edit_local_path(&root, "10.0.0.2", 22, "/a/x.txt").parent());
        assert_ne!(a.parent(), edit_local_path(&root, "10.0.0.1", 2222, "/a/x.txt").parent());
    }

    #[test]
    fn file_names_windows_forbids_are_replaced() {
        let root = std::env::temp_dir();
        let name = |remote: &str| edit_local_path(&root, "10.0.0.1", 22, remote).file_name().and_then(|n| n.to_str()).map(str::to_string);
        assert_eq!(name("/a/x:y?.txt.").as_deref(), Some("x_y_.txt"));
        assert_eq!(name("/a/..").as_deref(), Some("_"));
        assert_eq!(name("/a/.bashrc").as_deref(), Some(".bashrc"));
        // A CP949 name is saved under the text the user sees.
        assert_eq!(name(&names::send_name("한글.txt", true)).as_deref(), Some("한글.txt"));
    }

    fn test_target() -> Target {
        Target { host: "127.0.0.1".into(), port: 22, user: "tester".into(), key_file: String::new(), password: None, jump: String::new(), jump_password: None }
    }

    /// A remote panel whose connection is `conn`; returns the panel and the reply sender.
    fn remote_with(conn: Conn) -> FilePanel {
        let mut panel = FilePanel::remote(test_target());
        if let Source::Remote(r) = &mut panel.source {
            r.conn = Some(conn);
        }
        panel
    }

    #[test]
    fn a_dropped_connection_shows_the_retry_screen_and_keeps_the_watches() {
        let (conn, replies) = Conn::for_test();
        let mut panel = remote_with(conn);
        if let Source::Remote(r) = &mut panel.source {
            r.connected = true;
            r.watches.push(Watch::new("/a.txt".into(), PathBuf::from("a.txt"), stamp(1, 1)));
        }
        drop(replies);
        panel.read_replies();
        let Source::Remote(r) = &panel.source else { panic!("remote panel") };
        assert!(r.conn.is_none());
        assert!(!r.connected);
        assert!(r.failed.as_deref().is_some_and(|m| m.contains("예기치 않게 끊겼습니다")));
        assert_eq!(r.watches.len(), 1, "a file being edited stays watched");
    }

    #[test]
    fn a_failure_reply_before_the_drop_is_kept() {
        let (conn, replies) = Conn::for_test();
        let mut panel = remote_with(conn);
        replies.send(Reply::Failed("호스트 키 확인 실패".into())).unwrap();
        drop(replies);
        panel.read_replies();
        let Source::Remote(r) = &panel.source else { panic!("remote panel") };
        assert_eq!(r.failed.as_deref(), Some("호스트 키 확인 실패"));
        assert!(r.conn.is_none());
    }

    #[test]
    fn a_rename_dialog_left_unchanged_renames_nothing() {
        // " a.txt" starts with a space: OK without an edit must not trim it.
        for stored in [" a.txt".to_string(), names::send_name("한글.txt", true)] {
            let (conn, _replies, commands) = Conn::for_test_with_commands();
            let mut panel = remote_with(conn);
            panel.cwd = "/".into();
            panel.apply_dialog(Dialog::Rename { new: names::display(&stored), old: stored.clone() });
            assert!(commands.try_recv().is_err(), "{stored:?} was renamed");
            panel.apply_dialog(Dialog::Rename { new: " b.txt ".into(), old: stored.clone() });
            match commands.try_recv() {
                Ok(Cmd::Rename { from, to }) => assert_eq!((from, to), (format!("/{stored}"), "/b.txt".to_string())),
                _ => panic!("an edited name is sent"),
            }
        }
    }

    #[test]
    fn a_live_connection_is_left_alone() {
        let (conn, replies) = Conn::for_test();
        let mut panel = remote_with(conn);
        replies.send(Reply::Info("확인".into())).unwrap();
        panel.read_replies();
        let Source::Remote(r) = &panel.source else { panic!("remote panel") };
        assert!(r.conn.is_some());
        assert!(r.failed.is_none());
        assert_eq!(panel.status, "확인");
    }

    #[test]
    fn programs_and_nameless_files_go_to_notepad() {
        assert!(needs_plain_editor(Path::new(r"C:\tmp\README")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\.bashrc")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\setup.EXE")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\run.ps1")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\shortcut.url")));
        assert!(!needs_plain_editor(Path::new(r"C:\tmp\notes.txt")));
        assert!(!needs_plain_editor(Path::new(r"C:\tmp\data.json")));
        assert!(!needs_plain_editor(Path::new(r"C:\tmp\notes (1).docx")));
    }

    #[test]
    fn paths_cmd_would_misread_go_to_notepad() {
        // "a&calc.txt" would run "calc.txt" as a second command under cmd /C start.
        assert!(needs_plain_editor(Path::new(r"C:\tmp\a&calc.txt")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\100%.txt")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\x,y.txt")));
        assert!(needs_plain_editor(Path::new(r"C:\tmp\a|b.txt")));
    }
}
