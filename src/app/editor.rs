//! The session editor: the form for an SSH or local-shell bookmark, its password
//! handling and its window.

use super::*;
use super::session_tree::{folder_display, folder_label};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum EditKind {
    Ssh,
    Shell,
    Serial,
}

pub(super) struct Editor {
    index: Option<usize>,
    kind: EditKind,
    name: String,
    pub(super) folder: String,
    host: String,
    specify_user: bool,
    user: String,
    port: u16,
    key_file: String,
    command: String,
    /// SSH jump host ("user@host:port"), empty for a direct connection.
    jump: String,
    /// The jump host's SSH port, shown in its own field beside the host.
    jump_port: u16,
    /// Login password typed in the editor; only kept to be encrypted.
    password: String,
    save_password: bool,
    /// The vault key the session's saved password had when the editor opened.
    saved_key: Option<String>,
    jump_password: String,
    save_jump_password: bool,
    saved_jump_key: Option<String>,
    shell: LocalShell,
    /// The settings of a serial port bookmark.
    serial: crate::serial::SerialConfig,
    /// The ports this PC had when the serial page was last shown.
    ports: Vec<crate::serial::PortInfo>,
    error: String,
    /// Opened from a local-shell bookmark named like a server, shown as SSH.
    from_shell: bool,
}

impl Editor {
    pub(super) fn new(kind: EditKind) -> Editor {
        Editor {
            index: None,
            kind,
            name: String::new(),
            folder: String::new(),
            host: String::new(),
            specify_user: false,
            user: String::new(),
            port: DEFAULT_SSH_PORT,
            key_file: String::new(),
            command: String::new(),
            jump: String::new(),
            jump_port: DEFAULT_SSH_PORT,
            password: String::new(),
            save_password: false,
            saved_key: None,
            jump_password: String::new(),
            save_jump_password: false,
            saved_jump_key: None,
            shell: LocalShell::PowerShell,
            serial: crate::serial::SerialConfig::new(""),
            ports: Vec::new(),
            error: String::new(),
            from_shell: false,
        }
    }

    pub(super) fn from_session(i: usize, s: &Session) -> Editor {
        let mut e = Editor::new(EditKind::Ssh);
        e.index = Some(i);
        e.name = s.name.clone();
        e.folder = s.folder.clone();
        match &s.kind {
            SessionKind::Ssh { host, port, user, key_file, command, jump } => {
                e.host = host.clone();
                e.port = *port;
                e.specify_user = !user.is_empty();
                e.user = user.clone();
                e.key_file = key_file.clone();
                e.command = command.clone();
                (e.jump, e.jump_port) = split_jump(jump);
                // Only whether a password is saved is read here; it is
                // decrypted when the session connects.
                if !user.is_empty() {
                    let k = vault::key(user, host, *port);
                    if vault::has(&k) {
                        e.save_password = true;
                        e.saved_key = Some(k);
                    }
                }
                if let Some(k) = jump_vault_key(jump, user).filter(|k| vault::has(k)) {
                    e.save_jump_password = true;
                    e.saved_jump_key = Some(k);
                }
            }
            SessionKind::Serial(c) => {
                e.kind = EditKind::Serial;
                e.serial = c.clone();
                e.ports = crate::serial::available_ports();
            }
            SessionKind::Shell(sh) => {
                e.kind = EditKind::Shell;
                e.shell = *sh;
                // A local shell named like a server ("203.0.113.10") was meant to be an
                // SSH bookmark: open it as SSH so host, port and username can be entered.
                if sessions::host_from_text(&s.name).is_some() {
                    e.switch_kind(EditKind::Ssh);
                    e.specify_user = true;
                    e.from_shell = true;
                }
            }
        }
        e
    }

    pub(super) fn switch_kind(&mut self, kind: EditKind) {
        if kind == EditKind::Ssh && self.host.trim().is_empty() {
            if let Some((host, port, user)) = sessions::host_from_text(&self.name) {
                self.host = host;
                self.port = port;
                if !user.is_empty() {
                    self.specify_user = true;
                    self.user = user;
                }
            }
        }
        if kind == EditKind::Serial {
            self.ports = crate::serial::available_ports();
            // A new serial bookmark starts on the first port this PC has.
            if self.serial.port.trim().is_empty() {
                if let Some(p) = self.ports.first() {
                    self.serial.port = p.name.clone();
                }
            }
        }
        self.kind = kind;
    }

    fn build(&self) -> Result<Session, String> {
        let kind = match self.kind {
            EditKind::Ssh => {
                let raw_host = self.host.trim();
                if raw_host.is_empty() {
                    return Err("원격 호스트를 입력하세요.".into());
                }
                let mut host = raw_host.to_string();
                let mut port = self.port;
                let mut split_user = String::new();
                if host.contains('@') || host.contains(':') {
                    let (h, p, u) = sessions::host_from_text(&host).ok_or_else(|| {
                        if host.chars().any(char::is_whitespace) {
                            "호스트에 공백이 들어갈 수 없습니다.".to_string()
                        } else {
                            "원격 호스트 형식이 올바르지 않습니다.".to_string()
                        }
                    })?;
                    host = h;
                    if raw_host.contains(':') {
                        port = p;
                    }
                    split_user = u;
                }
                if host.chars().any(char::is_whitespace) {
                    return Err("호스트에 공백이 들어갈 수 없습니다.".into());
                }
                if !(SSH_PORT_MIN..=SSH_PORT_MAX).contains(&port) || port == 0 {
                    return Err("포트는 1..=65535 범위여야 합니다.".into());
                }
                let user = if !split_user.is_empty() {
                    split_user
                } else if self.specify_user {
                    self.user.trim().to_string()
                } else {
                    String::new()
                };
                let jump = join_jump(&self.jump, self.jump_port)?;
                if self.save_password && user.is_empty() {
                    return Err("비밀번호를 저장하려면 사용자 이름을 입력하세요.".into());
                }
                if self.save_password && self.password.is_empty() && self.saved_key.is_none() {
                    return Err("저장할 비밀번호를 입력하세요.".into());
                }
                if self.save_jump_password && !jump.is_empty() && self.jump_password.is_empty() && self.saved_jump_key.is_none() {
                    return Err("저장할 점프 호스트 비밀번호를 입력하세요.".into());
                }
                SessionKind::Ssh {
                    host,
                    port,
                    user,
                    key_file: self.key_file.trim().into(),
                    command: self.command.trim().into(),
                    jump,
                }
            }
            EditKind::Shell => SessionKind::Shell(self.shell),
            EditKind::Serial => {
                let mut c = self.serial.clone();
                c.port = c.port.trim().to_string();
                c.check()?;
                SessionKind::Serial(c)
            }
        };
        let mut s = Session { name: self.name.trim().to_string(), folder: self.folder.trim().to_string(), kind };
        if s.name.is_empty() {
            s.name = s.display_target();
        }
        Ok(s)
    }

    /// Writes the passwords of the built session `s` to the vault (encrypted)
    /// or removes them when their box was unticked. Plain text never reaches
    /// the disk.
    fn store_passwords(&self, s: &Session) -> Result<(), String> {
        let SessionKind::Ssh { host, port, user, jump, .. } = &s.kind else {
            return Ok(());
        };
        let target = (!user.is_empty()).then(|| vault::key(user, host, *port));
        keep_password(target, self.save_password, &self.password, self.saved_key.as_deref())?;
        keep_password(
            jump_vault_key(jump, user),
            self.save_jump_password,
            &self.jump_password,
            self.saved_jump_key.as_deref(),
        )
    }
}

/// Splits a saved jump host into the editor's two fields:
/// "admin@gw:2222" → ("admin@gw", 2222), "gw" → ("gw", 22). Text that does
/// not parse is shown as it is, so the user can fix it.
fn split_jump(jump: &str) -> (String, u16) {
    match crate::sftp::parse_jump(jump.trim()) {
        Some((user, host, port)) => (user.map_or(host.clone(), |u| format!("{u}@{host}")), port),
        None => (jump.to_string(), DEFAULT_SSH_PORT),
    }
}

/// Joins the jump host field and its port field into the saved form
/// "user@host:port" (":22" is left out). A port typed into the host field
/// itself wins, as it does for the remote host.
fn join_jump(text: &str, port: u16) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let Some((user, host, typed_port)) = crate::sftp::parse_jump(text) else {
        return Err("점프 호스트 형식이 올바르지 않습니다. 예: admin@gateway".into());
    };
    let port_in_text = text.rsplit_once('@').map_or(text, |(_, rest)| rest).contains(':');
    let port = if port_in_text { typed_port } else { port };
    if port == 0 {
        return Err("점프 호스트 포트는 1..=65535 범위여야 합니다.".into());
    }
    let mut out = user.map_or(host.clone(), |u| format!("{u}@{host}"));
    if port != DEFAULT_SSH_PORT {
        out.push_str(&format!(":{port}"));
    }
    Ok(out)
}

/// The serial page of the editor: port, speed, data bits, parity, stop bits
/// and flow control.
fn serial_fields(ui: &mut egui::Ui, c: &mut crate::serial::SerialConfig, ports: &mut Vec<crate::serial::PortInfo>) {
    use crate::serial::{Flow, Parity};
    egui::Grid::new("serial_settings").num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        ui.label("시리얼 포트 *");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut c.port).desired_width(110.0).hint_text(hint("예: COM3")));
            let shown = ports.iter().find(|p| p.name == c.port).map(crate::serial::port_label).unwrap_or_else(|| "포트 선택".into());
            egui::ComboBox::from_id_salt("serial_port").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                if ports.is_empty() {
                    ui.label("찾은 포트가 없습니다");
                }
                for p in ports.iter() {
                    ui.selectable_value(&mut c.port, p.name.clone(), crate::serial::port_label(p));
                }
            });
            if ui.button("새로 고침").on_hover_text("연결된 포트를 다시 찾습니다").clicked() {
                *ports = crate::serial::available_ports();
            }
        });
        ui.end_row();

        ui.label("속도 (baud)");
        ui.horizontal(|ui| {
            crate::serial::baud_combo(ui, "serial_baud", &mut c.baud);
        });
        ui.end_row();

        ui.label("데이터 비트");
        egui::ComboBox::from_id_salt("serial_data").selected_text(c.data_bits.to_string()).show_ui(ui, |ui| {
            for d in [5u8, 6, 7, 8] {
                ui.selectable_value(&mut c.data_bits, d, d.to_string());
            }
        });
        ui.end_row();

        ui.label("패리티");
        egui::ComboBox::from_id_salt("serial_parity").selected_text(c.parity.label()).show_ui(ui, |ui| {
            for p in Parity::ALL {
                ui.selectable_value(&mut c.parity, p, p.label());
            }
        });
        ui.end_row();

        ui.label("정지 비트");
        egui::ComboBox::from_id_salt("serial_stop").selected_text(c.stop_bits.to_string()).show_ui(ui, |ui| {
            for s in [1u8, 2] {
                ui.selectable_value(&mut c.stop_bits, s, s.to_string());
            }
        });
        ui.end_row();

        ui.label("흐름 제어");
        egui::ComboBox::from_id_salt("serial_flow").selected_text(c.flow.label()).show_ui(ui, |ui| {
            for f in Flow::ALL {
                ui.selectable_value(&mut c.flow, f, f.label());
            }
        });
        ui.end_row();
    });
    ui.add_space(2.0);
    ui.label(
        RichText::new("장비 콘솔은 보통 115200 또는 9600, 8N1, 흐름 제어 없음입니다. 한 포트는 한 탭에서만 열 수 있습니다.")
            .size(11.5)
            .color(theme::DIM()),
    );
}

/// Saves, keeps or removes one password in the vault.
fn keep_password(key: Option<String>, save: bool, typed: &str, saved_key: Option<&str>) -> Result<(), String> {
    match key {
        Some(k) if save => {
            if !typed.is_empty() {
                vault::save(&k, typed)
            } else if saved_key.is_some_and(|old| old != k) {
                // The host or the user changed: the saved password moves along.
                let pw = saved_key.and_then(vault::load).ok_or("저장된 비밀번호를 읽을 수 없습니다. 다시 입력하세요.")?;
                vault::save(&k, &pw)
            } else {
                Ok(())
            }
        }
        _ => {
            if let Some(old) = saved_key {
                vault::remove(old);
            }
            Ok(())
        }
    }
}

/// A password box with the "save encrypted" tick. A saved password is never
/// shown: the box stays empty and says it is saved.
fn password_row(ui: &mut egui::Ui, label: &str, text: &mut String, save: &mut bool, saved: bool) {
    ui.horizontal(|ui| {
        ui.label(label);
        let h = if saved { "저장됨 · 바꾸려면 새로 입력" } else { "선택 사항" };
        ui.add(egui::TextEdit::singleline(text).password(true).desired_width(200.0).hint_text(hint(h)));
        ui.checkbox(save, "암호화하여 저장");
    });
}

impl App {
    pub(super) fn editor_window(&mut self, ctx: &egui::Context) {
        let Some(ed) = &mut self.editor else { return };
        // The folders the folder choice offers.
        let tree = sessions::folder_tree(&self.sessions, &self.folders);
        let mut open = true;
        #[derive(Clone, Copy, PartialEq)]
        enum EditorAction {
            Ok,
            SaveAndConnect,
            Cancel,
        }
        let mut action: Option<EditorAction> = None;
        egui::Window::new("세션 설정")
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (k, icon, label) in [(EditKind::Ssh, Icon::Ssh, "SSH"), (EditKind::Shell, Icon::Terminal, "셸"), (EditKind::Serial, Icon::Serial, "시리얼")] {
                        let sel = ed.kind == k;
                        let (r, resp) = ui.allocate_exact_size(vec2(72.0, 54.0), Sense::click());
                        ui.painter().rect_filled(r, 4.0, if sel { theme::TAB_BLUE } else { theme::FRAME() });
                        theme::draw_icon(ui.painter(), icon, Rect::from_center_size(r.center() - vec2(0.0, 8.0), vec2(24.0, 24.0)));
                        ui.painter().text(r.center_bottom() - vec2(0.0, 8.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(13.0), theme::TEXT());
                        if resp.clicked() {
                            ed.switch_kind(k);
                        }
                    }
                });
                if ed.from_shell && ed.kind == EditKind::Ssh {
                    ui.add_space(4.0);
                    ui.colored_label(
                        theme::WARN(),
                        "이 북마크는 로컬 셸로 저장되어 있습니다. 포트와 사용자 이름을 입력한 뒤 확인을 누르면 SSH로 저장됩니다.",
                    );
                }
                if ed.kind == EditKind::Shell && ed.index.is_some() {
                    if let Some((host, _, _)) = sessions::host_from_text(&ed.name) {
                        ui.add_space(4.0);
                        ui.colored_label(
                            theme::WARN(),
                            format!("이 북마크는 로컬 셸입니다. 위에서 SSH를 선택해 {host}에 연결하세요."),
                        );
                    }
                }
                ui.add_space(8.0);
                let title = match ed.kind {
                    EditKind::Ssh => "기본 SSH 설정",
                    EditKind::Shell => "로컬 터미널 설정",
                    EditKind::Serial => "시리얼 포트 설정",
                };
                if ed.kind == EditKind::Ssh {
                    ui.label(
                        RichText::new("이 항목 하나로 서버의 터미널과 파일 브라우저를 모두 열 수 있습니다.")
                            .size(12.0)
                            .color(theme::DIM()),
                    );
                    ui.add_space(2.0);
                }
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(title).strong());
                    ui.add_space(4.0);
                    if ed.kind == EditKind::Serial {
                        serial_fields(ui, &mut ed.serial, &mut ed.ports);
                    } else if ed.kind == EditKind::Shell {
                        ui.horizontal(|ui| {
                            ui.label("터미널 셸:");
                            egui::ComboBox::from_id_salt("shell").selected_text(ed.shell.label()).show_ui(ui, |ui| {
                                for sh in LocalShell::ALL {
                                    ui.selectable_value(&mut ed.shell, sh, sh.label());
                                }
                            });
                        });
                    } else {
                        egui::Grid::new("ssh_basic_settings")
                            .num_columns(2)
                            .spacing(vec2(12.0, 6.0))
                            .show(ui, |ui| {
                                ui.label("원격 호스트 *");
                                ui.add(
                                    egui::TextEdit::singleline(&mut ed.host)
                                        .desired_width(210.0)
                                        .hint_text(hint("서버 이름 또는 IP 주소")),
                                );
                                ui.end_row();

                                ui.label("사용자 이름");
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut ed.specify_user, "사용자 이름 지정");
                                    ui.add_enabled(
                                        ed.specify_user,
                                        egui::TextEdit::singleline(&mut ed.user)
                                            .desired_width(250.0)
                                            .hint_text(hint("비워 두면 Windows 사용자 이름 사용")),
                                    );
                                });
                                ui.end_row();

                                ui.label("포트");
                                ui.horizontal(|ui| {
                                    ui.add(egui::DragValue::new(&mut ed.port).range(1..=65535));
                                    // A real button, greyed out while the port is already 22.
                                    let reset = ui
                                        .add_enabled(ed.port != DEFAULT_SSH_PORT, egui::Button::new("기본값으로"))
                                        .on_hover_text("포트를 SSH 기본값 22로 되돌립니다")
                                        .on_disabled_hover_text("SSH 기본 포트 22를 쓰고 있습니다");
                                    if reset.clicked() {
                                        ed.port = DEFAULT_SSH_PORT;
                                    }
                                });
                                ui.end_row();
                            });
                    }
                });
                if ed.kind == EditKind::Ssh {
                    ui.add_space(6.0);
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("고급 설정").strong());
                        ui.horizontal(|ui| {
                            ui.label("개인 키 사용");
                            ui.add(egui::TextEdit::singleline(&mut ed.key_file).desired_width(300.0).hint_text(hint("선택 사항: 개인 키 파일")));
                            if ui.button("찾아보기…").clicked() {
                                if let Some(f) = rfd::FileDialog::new().set_title("개인 키").pick_file() {
                                    ed.key_file = f.to_string_lossy().to_string();
                                }
                            }
                        });
                        if ed.kind == EditKind::Ssh {
                            ui.horizontal(|ui| {
                                ui.label("실행할 명령");
                                ui.add(egui::TextEdit::singleline(&mut ed.command).desired_width(300.0).hint_text(hint("선택 사항: 로그인 후 실행")));
                            });
                        }
                    });
                    ui.add_space(6.0);
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("로그인 비밀번호").strong());
                        ui.add_space(2.0);
                        password_row(ui, "비밀번호", &mut ed.password, &mut ed.save_password, ed.saved_key.is_some());
                        ui.label(
                            RichText::new("저장한 비밀번호는 Windows 계정으로 암호화(DPAPI)되어 이 PC의 지금 사용자만 풀 수 있습니다. 연결할 때 로그인 화면에 자동으로 입력됩니다.")
                                .size(11.5)
                                .color(theme::DIM()),
                        );
                    });
                    ui.add_space(6.0);
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("터널 (점프 호스트)").strong());
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label("점프 호스트");
                            ui.add(
                                egui::TextEdit::singleline(&mut ed.jump)
                                    .desired_width(300.0)
                                    .hint_text(hint("선택 사항: 사용자@게이트웨이")),
                            );
                            ui.label("포트");
                            ui.add_enabled(!ed.jump.trim().is_empty(), egui::DragValue::new(&mut ed.jump_port).range(1..=65535))
                                .on_hover_text("점프 호스트의 SSH 포트 (기본값 22)");
                        });
                        if !ed.jump.trim().is_empty() {
                            password_row(ui, "점프 비밀번호", &mut ed.jump_password, &mut ed.save_jump_password, ed.saved_jump_key.is_some());
                        }
                        ui.label(
                            RichText::new("먼저 점프 호스트에 SSH로 접속한 뒤 그곳을 거쳐 원격 호스트에 연결합니다 (ssh -J). 사용자를 비우면 원격 호스트의 사용자 이름을 씁니다.")
                                .size(11.5)
                                .color(theme::DIM()),
                        );
                    });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("세션 이름");
                    ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(180.0).hint_text(hint("예: 웹 서버")));
                    ui.label("폴더");
                    egui::ComboBox::from_id_salt("editor_folder")
                        .selected_text(folder_label(&ed.folder))
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut ed.folder, String::new(), "(최상위)");
                            for path in &tree {
                                ui.selectable_value(&mut ed.folder, path.clone(), folder_display(path));
                            }
                        });
                });
                if !ed.error.is_empty() {
                    ui.colored_label(theme::ERROR(), &ed.error);
                }
                // The note gets its own line at a readable size, and the
                // buttons get room; "확인" is the filled main button.
                ui.add_space(4.0);
                ui.label(RichText::new("확인을 누르면 세션이 주소록에 저장됩니다.").size(12.0).color(theme::DIM()));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.spacing_mut().button_padding = vec2(12.0, 4.0);
                    if ui.add(egui::Button::new(RichText::new("확인").color(Color32::WHITE)).fill(theme::TAB_BLUE)).clicked() {
                        action = Some(EditorAction::Ok);
                    }
                    if ui.button("저장 후 연결").clicked() {
                        action = Some(EditorAction::SaveAndConnect);
                    }
                    if ui.button("취소").clicked() {
                        action = Some(EditorAction::Cancel);
                    }
                });
            });
        if !open {
            action = Some(EditorAction::Cancel);
        }
        match action {
            Some(EditorAction::Ok) => match ed.build().and_then(|s| ed.store_passwords(&s).map(|_| s)) {
                Ok(s) => {
                    let idx = ed.index;
                    self.editor = None;
                    match idx {
                        Some(i) if i < self.sessions.len() => {
                            self.sessions[i] = s;
                            self.save_sessions();
                        }
                        _ => {
                            self.sessions.push(s.clone());
                            self.save_sessions();
                            self.open_session(s, ctx);
                        }
                    }
                }
                Err(e) => ed.error = e,
            },
            Some(EditorAction::SaveAndConnect) => match ed.build().and_then(|s| ed.store_passwords(&s).map(|_| s)) {
                Ok(s) => {
                    let idx = ed.index;
                    self.editor = None;
                    match idx {
                        Some(i) if i < self.sessions.len() => {
                            self.sessions[i] = s.clone();
                            self.save_sessions();
                            self.open_session(s, ctx);
                        }
                        _ => {
                            self.sessions.push(s.clone());
                            self.save_sessions();
                            self.open_session(s, ctx);
                        }
                    }
                }
                Err(e) => ed.error = e,
            },
            Some(EditorAction::Cancel) => self.editor = None,
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_switch_kind_prefills_from_name() {
        let session = Session {
            name: "203.0.113.10".into(),
            folder: String::new(),
            kind: SessionKind::Shell(LocalShell::PowerShell),
        };
        // A shell bookmark named like a server opens as SSH, host/port prefilled and the
        // username field enabled, so the user only has to type port and account.
        let ed = Editor::from_session(0, &session);
        assert!(ed.kind == EditKind::Ssh);
        assert!(ed.from_shell);
        assert_eq!(ed.host, "203.0.113.10");
        assert_eq!(ed.port, DEFAULT_SSH_PORT);
        assert!(ed.specify_user);
        assert_eq!(ed.user, "");
        match ed.build().expect("builds as SSH").kind {
            SessionKind::Ssh { host, port, .. } => assert_eq!((host.as_str(), port), ("203.0.113.10", 22)),
            other => panic!("expected SSH, got {other:?}"),
        }

        // A plain local shell stays a shell; switching to SSH prefills from its name.
        let mut ed = Editor::from_session(0, &session);
        ed.kind = EditKind::Shell;
        ed.host.clear();
        ed.switch_kind(EditKind::Ssh);
        assert!(ed.kind == EditKind::Ssh);
        assert_eq!(ed.host, "203.0.113.10");

        // Switching back to Shell preserves data
        ed.switch_kind(EditKind::Shell);
        assert!(ed.kind == EditKind::Shell);
        assert_eq!(ed.host, "203.0.113.10");

        // When name has user and port, specify_user is set
        let mut ed2 = Editor::new(EditKind::Shell);
        ed2.name = "root@10.0.0.1:2222".into();
        ed2.switch_kind(EditKind::Ssh);
        assert!(ed2.kind == EditKind::Ssh);
        assert_eq!(ed2.host, "10.0.0.1");
        assert_eq!(ed2.port, 2222);
        assert!(ed2.specify_user);
        assert_eq!(ed2.user, "root");

        // Non-empty host is not overwritten
        let mut ed3 = Editor::new(EditKind::Shell);
        ed3.name = "203.0.113.10".into();
        ed3.host = "already.set.org".into();
        ed3.switch_kind(EditKind::Ssh);
        assert_eq!(ed3.host, "already.set.org");
    }

    #[test]
    fn editor_serial_page_builds_a_serial_session() {
        let mut ed = Editor::new(EditKind::Serial);
        assert!(ed.build().is_err(), "a serial bookmark needs a port");
        ed.serial.port = "  COM7 ".into();
        ed.serial.baud = 9600;
        let s = ed.build().expect("builds");
        assert_eq!(s.name, "COM7 9600 8N1");
        let SessionKind::Serial(c) = &s.kind else { panic!("expected serial") };
        assert_eq!(c.port, "COM7");
        // Opening the saved bookmark again shows the same settings.
        let back = Editor::from_session(0, &s);
        assert!(back.kind == EditKind::Serial);
        assert_eq!(back.serial, *c);
    }

    #[test]
    fn editor_build_splits_host_user_port() {
        let mut ed = Editor::new(EditKind::Ssh);
        ed.host = "root@1.2.3.4:2200".into();
        let session = ed.build().expect("build should split host box successfully");
        match session.kind {
            SessionKind::Ssh { host, port, user, .. } => {
                assert_eq!(host, "1.2.3.4");
                assert_eq!(port, 2200);
                assert_eq!(user, "root");
            }
            _ => panic!("expected SSH session"),
        }
    }

    #[test]
    fn editor_build_rejects_empty_host() {
        let mut ed = Editor::new(EditKind::Ssh);
        ed.host = "".into();
        assert_eq!(ed.build().unwrap_err(), "원격 호스트를 입력하세요.");
        ed.host = "   ".into();
        assert_eq!(ed.build().unwrap_err(), "원격 호스트를 입력하세요.");
    }

    #[test]
    fn editor_build_validates_whitespace_and_port() {
        let mut ed = Editor::new(EditKind::Ssh);
        ed.host = "1.2.3.4 foo".into();
        assert_eq!(ed.build().unwrap_err(), "호스트에 공백이 들어갈 수 없습니다.");

        ed.host = "root@ 1.2.3.4".into();
        assert_eq!(ed.build().unwrap_err(), "호스트에 공백이 들어갈 수 없습니다.");

        ed.host = "1.2.3.4".into();
        ed.port = 0;
        assert_eq!(ed.build().unwrap_err(), "포트는 1..=65535 범위여야 합니다.");
    }

    /// The editor keeps the jump host and refuses a malformed one, and it will
    /// not save a password without a user name.
    #[test]
    fn editor_jump_host_and_password_rules() {
        let mut ed = Editor::new(EditKind::Ssh);
        ed.host = "10.1.0.5".into();
        ed.specify_user = true;
        ed.user = "root".into();
        ed.jump = "admin@gw:2222".into();
        match ed.build().unwrap().kind {
            SessionKind::Ssh { jump, .. } => assert_eq!(jump, "admin@gw:2222"),
            _ => panic!("expected SSH"),
        }
        ed.jump = "gw:x".into();
        assert!(ed.build().unwrap_err().contains("점프 호스트"));
        ed.jump.clear();
        ed.save_password = true;
        assert_eq!(ed.build().unwrap_err(), "저장할 비밀번호를 입력하세요.");
        ed.password = "pw".into();
        ed.specify_user = false;
        assert_eq!(ed.build().unwrap_err(), "비밀번호를 저장하려면 사용자 이름을 입력하세요.");
    }

    /// The jump host's port has its own field: it is saved with the host,
    /// a port typed into the host field wins, and 22 is left out.
    #[test]
    fn editor_jump_port_field() {
        let mut ed = Editor::new(EditKind::Ssh);
        ed.host = "10.1.0.5".into();
        assert_eq!(ed.jump_port, 22);
        ed.jump = "admin@gw".into();
        ed.jump_port = 2222;
        let s = ed.build().unwrap();
        let SessionKind::Ssh { jump, .. } = &s.kind else { panic!("expected SSH") };
        assert_eq!(jump, "admin@gw:2222");
        ed.jump_port = 22;
        let SessionKind::Ssh { jump, .. } = ed.build().unwrap().kind else { panic!() };
        assert_eq!(jump, "admin@gw", "the default port is not written");
        ed.jump = "gw:2200".into();
        ed.jump_port = 2222;
        let SessionKind::Ssh { jump, .. } = ed.build().unwrap().kind else { panic!() };
        assert_eq!(jump, "gw:2200", "a port typed into the host field wins");

        // A saved session opens with the port in its own field.
        let back = Editor::from_session(0, &s);
        assert_eq!((back.jump.as_str(), back.jump_port), ("admin@gw", 2222));
        assert_eq!(split_jump("gw"), ("gw".to_string(), 22));
        assert_eq!(split_jump("bad host"), ("bad host".to_string(), 22), "unreadable text is kept to be fixed");
    }
}
