//! Edit buffer for the sidebar's "Session details" box.
//!
//! The buffer holds the values shown in the panel while a bookmark is
//! selected; the panel writes them back into the stored session when the
//! user applies them.

use crate::serial::SerialConfig;
use crate::sessions::{LocalShell, Session, SessionKind};

/// Which kind of session the details panel edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailsKind {
    #[default]
    Ssh,
    Shell,
    Serial,
}

/// Edit buffer for one bookmark shown in the sidebar's "Session details" box.
#[derive(Clone, Debug)]
pub struct Details {
    pub index: usize,
    pub kind: DetailsKind,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub key_file: String,
    pub shell: LocalShell,
    /// The port settings of a serial bookmark.
    pub serial: SerialConfig,
    /// Set when the buffer differs from the stored session.
    pub dirty: bool,
    /// Message shown by the panel (e.g. "Remote host is required").
    pub error: String,
    /// The stored entry is a local shell whose name is a server address; the
    /// buffer was opened as SSH so the host, port and username can be filled in.
    pub converted: bool,
}

impl Details {
    /// Builds the buffer from a stored session.
    pub fn from_session(index: usize, s: &Session) -> Details {
        let mut serial = SerialConfig::new("");
        let (kind, host, port, user, key_file, shell) = match &s.kind {
            SessionKind::Ssh { host, port, user, key_file, .. } => (
                DetailsKind::Ssh,
                host.clone(),
                *port,
                user.clone(),
                key_file.clone(),
                LocalShell::PowerShell,
            ),
            SessionKind::Shell(sh) => (
                DetailsKind::Shell,
                String::new(),
                crate::sessions::DEFAULT_SSH_PORT,
                String::new(),
                String::new(),
                *sh,
            ),
            SessionKind::Serial(c) => {
                serial = c.clone();
                (
                    DetailsKind::Serial,
                    String::new(),
                    crate::sessions::DEFAULT_SSH_PORT,
                    String::new(),
                    String::new(),
                    LocalShell::PowerShell,
                )
            }
        };
        Details {
            index,
            kind,
            host,
            port,
            user,
            key_file,
            shell,
            serial,
            dirty: false,
            error: String::new(),
            converted: false,
        }
    }

    /// Like `from_session`, but a local-shell bookmark named like a server
    /// (e.g. "203.0.113.10") opens as SSH with the host, port and username
    /// fields filled from its name. Nothing is stored until Save or Connect.
    pub fn for_editing(index: usize, s: &Session) -> Details {
        let mut d = Details::from_session(index, s);
        if d.prefill_shell_to_ssh(&s.name) {
            d.converted = true;
        }
        d
    }

    /// Writes the buffer into `s`. SSH needs a non-empty host: returns
    /// Err("Remote host is required") and leaves `s` untouched in that case.
    pub fn apply_to(&self, s: &mut Session) -> Result<(), String> {
        match self.kind {
            DetailsKind::Ssh => {
                let host = self.host.trim();
                if host.is_empty() {
                    return Err("원격 호스트를 입력하세요".to_string());
                }
                // The command and the jump host belong to the stored session
                // and are not part of this panel, so they are carried over
                // unchanged (the session editor changes them).
                let (command, jump) = match &s.kind {
                    SessionKind::Ssh { command, jump, .. } => (command.clone(), jump.clone()),
                    SessionKind::Shell(_) | SessionKind::Serial(_) => (String::new(), String::new()),
                };
                s.kind = SessionKind::Ssh {
                    host: host.to_string(),
                    port: self.port,
                    user: self.user.trim().to_string(),
                    key_file: self.key_file.trim().to_string(),
                    command,
                    jump,
                };
                Ok(())
            }
            DetailsKind::Shell => {
                s.kind = SessionKind::Shell(self.shell);
                Ok(())
            }
            DetailsKind::Serial => {
                let mut c = self.serial.clone();
                c.port = c.port.trim().to_string();
                c.check()?;
                s.kind = SessionKind::Serial(c);
                Ok(())
            }
        }
    }

    /// Switches a shell bookmark to SSH, prefilled from its name (e.g. the name
    /// "203.0.113.10"). Returns true when the name looked like a server.
    pub fn prefill_shell_to_ssh(&mut self, name: &str) -> bool {
        if self.kind == DetailsKind::Ssh {
            return false;
        }
        let Some((host, port, user)) = crate::sessions::host_from_text(name) else {
            return false;
        };
        self.kind = DetailsKind::Ssh;
        self.host = host;
        self.port = port;
        self.user = user;
        self.dirty = true;
        true
    }

    /// True when the buffer still describes `s` exactly (so the app can rebuild
    /// the buffer when the session was changed somewhere else, e.g. the editor).
    pub fn same_as_session(&self, s: &Session) -> bool {
        match (&self.kind, &s.kind) {
            (DetailsKind::Ssh, SessionKind::Ssh { host, port, user, key_file, .. }) => {
                self.host.trim() == host.trim()
                    && self.port == *port
                    && self.user.trim() == user.trim()
                    && self.key_file.trim() == key_file.trim()
            }
            (DetailsKind::Shell, SessionKind::Shell(sh)) => self.shell == *sh,
            (DetailsKind::Serial, SessionKind::Serial(c)) => self.serial == *c,
            _ => false,
        }
    }
}

/// Builds the edit buffer for the stored session `s`; a free function for the
/// callers that only have the session at hand. The same value is available as
/// `Details::from_session`, so both call styles work.
#[allow(dead_code)]
pub fn from_session(index: usize, s: &Session) -> Details {
    Details::from_session(index, s)
}

/// What the panel asks the app to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailsAction {
    #[default]
    None,
    /// Save the buffer (if it changed) and open the session.
    Connect,
    /// Save the buffer into the stored session.
    Save,
    /// Throw the buffer away and show the stored session again.
    Revert,
}

/// Result of drawing the panel.
#[derive(Clone, Copy, Debug, Default)]
pub struct PanelOutput {
    pub action: DetailsAction,
    /// A text field of the panel has the keyboard focus (the app uses this to
    /// keep the Enter key away from the session list).
    pub text_focused: bool,
}

/// Draws the "Session details" box for the bookmark called `name`.
/// `d` is the edit buffer of the selected bookmark; the panel edits it in place.
pub fn panel(ui: &mut egui::Ui, d: &mut Details, name: &str, ctx: &egui::Context) -> PanelOutput {
    let _ = ctx;
    let mut out = PanelOutput::default();

    // ---- title bar, painted like the "User sessions" header ----
    let (hdr, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), egui::Sense::hover());
    ui.painter().rect_filled(hdr, 0.0, crate::theme::HEADER());
    ui.painter().text(
        hdr.left_center() + egui::vec2(24.0, 0.0),
        egui::Align2::LEFT_CENTER,
        "세션 정보",
        egui::FontId::proportional(13.0),
        crate::theme::TEXT(),
    );
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 5.0;

    // ---- type: SSH or Local shell ----
    // The selected type is highlighted with the app's tab blue.
    let sel_bg = ui.visuals().selection.bg_fill;
    let sel_stroke = ui.visuals().selection.stroke;
    ui.visuals_mut().selection.bg_fill = crate::theme::TAB_BLUE;
    ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0_f32, crate::theme::TEXT());
    ui.horizontal(|ui| {
        field_label(ui, "종류");
        // The chosen type is written in white on the blue, in both themes.
        let caption = |text: &str, on: bool| {
            egui::RichText::new(text).color(if on { egui::Color32::WHITE } else { crate::theme::TEXT() })
        };
        let ssh = d.kind == DetailsKind::Ssh;
        if ui.selectable_label(ssh, caption("SSH", ssh)).clicked() {
            set_type(d, DetailsKind::Ssh, name);
        }
        let shell = d.kind == DetailsKind::Shell;
        if ui.selectable_label(shell, caption("로컬 셸", shell)).clicked() {
            set_type(d, DetailsKind::Shell, name);
        }
        let serial = d.kind == DetailsKind::Serial;
        if ui.selectable_label(serial, caption("시리얼", serial)).clicked() {
            set_type(d, DetailsKind::Serial, name);
        }
    });
    ui.visuals_mut().selection.bg_fill = sel_bg;
    ui.visuals_mut().selection.stroke = sel_stroke;

    // ---- the fields of the selected type ----
    if d.kind == DetailsKind::Ssh {
        if d.converted {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "로컬 셸로 저장되어 있습니다. 포트와 사용자 이름을 확인한 뒤 저장 또는 연결하세요.",
                    )
                    .color(crate::theme::FOLDER),
                )
                .wrap(),
            );
        }
        ui.horizontal(|ui| {
            field_label(ui, "원격 호스트 *");
            let r = ui.add(
                egui::TextEdit::singleline(&mut d.host)
                    .hint_text(crate::app::hint("예: 203.0.113.10"))
                    .desired_width(f32::INFINITY),
            );
            if r.changed() {
                d.dirty = true;
            }
            out.text_focused |= r.has_focus();
        });
        ui.horizontal(|ui| {
            field_label(ui, "포트");
            let h = ui.spacing().interact_size.y;
            let r = ui.add_sized([72.0, h], egui::DragValue::new(&mut d.port).range(1u16..=65535u16));
            if r.changed() {
                d.dirty = true;
            }
        });
        ui.horizontal(|ui| {
            field_label(ui, "사용자 이름");
            let r = ui.add(
                egui::TextEdit::singleline(&mut d.user)
                    .hint_text(crate::app::hint("비우면 Windows 사용자 이름"))
                    .desired_width(f32::INFINITY),
            );
            if r.changed() {
                d.dirty = true;
            }
            out.text_focused |= r.has_focus();
        });
        ui.horizontal(|ui| {
            field_label(ui, "개인 키");
            let r = ui.add(
                egui::TextEdit::singleline(&mut d.key_file)
                    .hint_text(crate::app::hint("선택 사항: 개인 키 파일"))
                    // Leave room for the "…" button so it is not cut off at the sidebar edge.
                    .desired_width((ui.available_width() - 34.0).max(60.0)),
            );
            if r.changed() {
                d.dirty = true;
            }
            out.text_focused |= r.has_focus();
            if ui.button("…").on_hover_text("개인 키 파일 찾아보기").clicked() {
                if let Some(f) = rfd::FileDialog::new().set_title("개인 키").pick_file() {
                    d.key_file = f.to_string_lossy().to_string();
                    d.dirty = true;
                }
            }
        });
    } else if d.kind == DetailsKind::Serial {
        ui.horizontal(|ui| {
            field_label(ui, "포트 *");
            let r = ui.add(
                egui::TextEdit::singleline(&mut d.serial.port)
                    .hint_text(crate::app::hint("예: COM3"))
                    .desired_width((ui.available_width() - 34.0).max(60.0)),
            );
            if r.changed() {
                d.dirty = true;
            }
            out.text_focused |= r.has_focus();
            let picked = egui::ComboBox::from_id_salt("details_serial_port")
                .selected_text("")
                .width(20.0)
                .show_ui(ui, |ui| {
                    let ports = crate::serial::available_ports();
                    if ports.is_empty() {
                        ui.label("찾은 포트가 없습니다");
                    }
                    let mut picked = None;
                    for p in ports {
                        if ui.selectable_label(d.serial.port == p.name, crate::serial::port_label(&p)).clicked() {
                            picked = Some(p.name);
                        }
                    }
                    picked
                })
                .inner
                .flatten();
            if let Some(p) = picked {
                d.serial.port = p;
                d.dirty = true;
            }
        });
        ui.horizontal(|ui| {
            field_label(ui, "속도 (baud)");
            if crate::serial::baud_combo(ui, "details_serial_baud", &mut d.serial.baud) {
                d.dirty = true;
            }
        });
        ui.horizontal(|ui| {
            field_label(ui, "데이터·패리티");
            ui.label(
                egui::RichText::new(d.serial.display().split(' ').skip(2).collect::<Vec<_>>().join(" "))
                    .color(crate::theme::DIM()),
            )
            .on_hover_text("데이터 비트, 패리티, 정지 비트, 흐름 제어는 세션 편집 창에서 바꿉니다");
        });
    } else {
        ui.horizontal(|ui| {
            field_label(ui, "터미널 셸");
            let before = d.shell;
            egui::ComboBox::from_id_salt("details_shell")
                .selected_text(d.shell.label())
                .show_ui(ui, |ui| {
                    for sh in crate::sessions::LocalShell::ALL {
                        let changed = ui.selectable_value(&mut d.shell, sh, sh.label()).changed();
                        if changed && d.shell != before {
                            d.dirty = true;
                        }
                    }
                });
        });
        // A shell bookmark whose name looks like a server is probably meant to
        // be an SSH bookmark; offer the switch.
        if crate::sessions::host_from_text(name).is_some() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new("이 북마크는 SSH가 아니라 로컬 셸로 열립니다.")
                        .color(crate::theme::FOLDER),
                )
                .wrap(),
            );
            if ui.button("SSH 북마크로 만들기").clicked() {
                d.prefill_shell_to_ssh(name);
            }
        }
    }

    // ---- error message ----
    if !d.error.is_empty() {
        ui.colored_label(crate::theme::ERROR(), &d.error);
    }

    // ---- buttons: they only ask the app to act ----
    // "연결" is the main action and is filled with the tab blue, like the
    // session editor's "확인"; the buttons get room between them.
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.spacing_mut().button_padding = egui::vec2(10.0, 3.0);
        let connect = ui
            .add(
                egui::Button::new(egui::RichText::new("연결").color(egui::Color32::WHITE))
                    .fill(crate::theme::TAB_BLUE),
            )
            .clicked();
        let save = ui.button("저장").clicked();
        let revert = ui.button("되돌리기").clicked();
        if connect {
            out.action = DetailsAction::Connect;
        } else if save {
            out.action = DetailsAction::Save;
        } else if revert {
            out.action = DetailsAction::Revert;
        }
    });

    out
}

/// Width of the label column, so every field of the panel starts at the same x.
const LABEL_W: f32 = 90.0;

/// A field's label in a column of fixed width (`LABEL_W`), left-aligned.
fn field_label(ui: &mut egui::Ui, text: &str) {
    let h = ui.spacing().interact_size.y;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL_W, h), egui::Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text,
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
    );
}

/// Switches the buffer to `kind`. A switch to SSH prefills the host, port and
/// user from the bookmark name when the name looks like a server address.
fn set_type(d: &mut Details, kind: DetailsKind, name: &str) {
    if d.kind == kind {
        return;
    }
    if kind == DetailsKind::Ssh {
        // Fills host/port/user when the name is a server address; the kind is
        // set below either way because the user asked for SSH.
        d.prefill_shell_to_ssh(name);
    }
    d.kind = kind;
    d.dirty = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssh_session() -> Session {
        Session {
            name: "web".into(),
            folder: "Work".into(),
            kind: SessionKind::Ssh {
                host: "10.0.0.1".into(),
                port: 2222,
                user: "bob".into(),
                key_file: "C:\\keys\\id".into(),
                command: "top".into(),
                jump: "gw".into(),
            },
        }
    }

    fn shell_session(sh: LocalShell) -> Session {
        Session {
            name: "local".into(),
            folder: String::new(),
            kind: SessionKind::Shell(sh),
        }
    }

    #[test]
    fn ssh_round_trip() {
        let s = ssh_session();
        let d = Details::from_session(3, &s);
        assert_eq!(d.index, 3);
        assert_eq!(d.kind, DetailsKind::Ssh);
        assert_eq!(d.host, "10.0.0.1");
        assert_eq!(d.port, 2222);
        assert_eq!(d.user, "bob");
        assert_eq!(d.key_file, "C:\\keys\\id");
        assert!(!d.dirty);
        assert!(d.error.is_empty());

        let mut target = ssh_session();
        d.apply_to(&mut target).expect("apply should succeed");
        match &target.kind {
            SessionKind::Ssh { host, port, user, key_file, command, jump } => {
                assert_eq!(jump, "gw");
                assert_eq!(host, "10.0.0.1");
                assert_eq!(*port, 2222);
                assert_eq!(user, "bob");
                assert_eq!(key_file, "C:\\keys\\id");
                assert_eq!(command, "top");
            }
            other => panic!("expected an SSH entry, got {other:?}"),
        }
        // The name and the folder are not part of this panel.
        assert_eq!(target.name, "web");
        assert_eq!(target.folder, "Work");
    }

    /// The command is carried over from the stored session; a session that was
    /// not an SSH entry has no command.
    #[test]
    fn apply_to_shell_target_has_no_command() {
        let d = Details::from_session(0, &ssh_session());
        let mut target = shell_session(LocalShell::Cmd);
        d.apply_to(&mut target).expect("apply should succeed");
        match &target.kind {
            SessionKind::Ssh { command, .. } => assert!(command.is_empty()),
            other => panic!("expected an SSH entry, got {other:?}"),
        }
    }

    #[test]
    fn shell_round_trip() {
        let s = shell_session(LocalShell::Bash);
        let d = Details::from_session(1, &s);
        assert_eq!(d.kind, DetailsKind::Shell);
        assert_eq!(d.shell, LocalShell::Bash);
        assert_eq!(d.host, "");
        assert_eq!(d.port, crate::sessions::DEFAULT_SSH_PORT);
        assert!(d.user.is_empty());
        assert!(d.key_file.is_empty());
        assert!(!d.dirty);

        let mut target = shell_session(LocalShell::PowerShell);
        d.apply_to(&mut target).expect("apply should succeed");
        assert_eq!(target.kind, SessionKind::Shell(LocalShell::Bash));
    }

    #[test]
    fn prefill_shell_to_ssh_from_name() {
        let mut d = Details::from_session(0, &shell_session(LocalShell::PowerShell));
        assert!(d.prefill_shell_to_ssh("203.0.113.10"));
        assert_eq!(d.kind, DetailsKind::Ssh);
        assert_eq!(d.host, "203.0.113.10");
        assert_eq!(d.port, 22);
        assert_eq!(d.user, "");
        assert!(d.dirty);
    }

    #[test]
    fn for_editing_opens_a_server_named_shell_entry_as_ssh() {
        let s = Session { name: "203.0.113.10".into(), folder: String::new(), kind: SessionKind::Shell(LocalShell::PowerShell) };
        let d = Details::for_editing(0, &s);
        assert_eq!(d.kind, DetailsKind::Ssh);
        assert_eq!(d.host, "203.0.113.10");
        assert_eq!(d.port, 22);
        assert!(d.converted && d.dirty);
        // A plain local shell stays a local shell.
        let d = Details::for_editing(0, &shell_session(LocalShell::Cmd));
        assert_eq!(d.kind, DetailsKind::Shell);
        assert!(!d.converted);
    }

    #[test]
    fn prefill_keeps_shell_buffer_for_plain_name() {
        let mut d = Details::from_session(0, &shell_session(LocalShell::PowerShell));
        assert!(!d.prefill_shell_to_ssh("PowerShell"));
        assert_eq!(d.kind, DetailsKind::Shell);
        assert_eq!(d.shell, LocalShell::PowerShell);
        assert!(d.host.is_empty());
        assert!(!d.dirty);
    }

    #[test]
    fn apply_to_empty_host_leaves_session_untouched() {
        let d = Details::from_session(0, &ssh_session());
        let mut target = ssh_session();
        target.name = "other".into();
        let before = target.clone();
        let mut empty = d;
        empty.host = "   ".into();
        let err = empty.apply_to(&mut target).expect_err("an empty host must fail");
        assert_eq!(err, "원격 호스트를 입력하세요");
        assert_eq!(target, before);
    }

    #[test]
    fn same_as_session_tracks_the_buffer() {
        let s = ssh_session();
        let mut d = Details::from_session(0, &s);
        assert!(d.same_as_session(&s));
        d.host = "10.0.0.2".into();
        assert!(!d.same_as_session(&s));
    }

    #[test]
    fn set_type_to_ssh_prefills_from_the_name() {
        let mut d = Details::from_session(0, &shell_session(LocalShell::PowerShell));
        set_type(&mut d, DetailsKind::Ssh, "203.0.113.10");
        assert_eq!(d.kind, DetailsKind::Ssh);
        assert_eq!(d.host, "203.0.113.10");
        assert_eq!(d.port, 22);
        assert!(d.dirty);
    }

    #[test]
    fn set_type_to_ssh_without_a_server_name_only_switches_the_kind() {
        let mut d = Details::from_session(0, &shell_session(LocalShell::PowerShell));
        set_type(&mut d, DetailsKind::Ssh, "PowerShell");
        assert_eq!(d.kind, DetailsKind::Ssh);
        assert!(d.host.is_empty());
        assert!(d.dirty);
    }

    #[test]
    fn set_type_to_shell_keeps_the_ssh_fields() {
        let mut d = Details::from_session(0, &ssh_session());
        set_type(&mut d, DetailsKind::Shell, "web");
        assert_eq!(d.kind, DetailsKind::Shell);
        assert_eq!(d.shell, LocalShell::PowerShell);
        assert!(d.dirty);
        // The SSH values stay in the buffer, so switching back restores them.
        assert_eq!(d.host, "10.0.0.1");
        assert_eq!(d.port, 2222);
    }

    /// Draws the panel headless in a sidebar of the app's width and returns
    /// what it asked for plus the height it used.
    fn draw_panel(d: &mut Details, name: &str) -> (PanelOutput, f32) {
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());
        // A finite screen, like the app's own window.
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1348.0, 882.0),
        ));
        let mut out = PanelOutput::default();
        let mut height = 0.0;
        let _ = ctx.run(input, |ctx| {
            egui::SidePanel::left("details_panel_test")
                .exact_width(290.0)
                .show(ctx, |ui| {
                    let scope = ui.scope(|ui| {
                        out = panel(ui, d, name, ctx);
                    });
                    height = scope.response.rect.height();
                });
        });
        (out, height)
    }

    #[test]
    fn panel_draws_the_ssh_box_and_asks_for_nothing() {
        let mut d = Details::from_session(0, &ssh_session());
        let (out, height) = draw_panel(&mut d, "web");
        assert_eq!(out.action, DetailsAction::None);
        assert!(!out.text_focused);
        // Drawing alone must not change the buffer.
        assert!(!d.dirty);
        assert!(d.error.is_empty());
        // The box fits the 250 px the sidebar reserves for an SSH entry.
        assert!(height > 120.0, "panel is too small: {height}");
        assert!(height < 250.0, "panel is too tall: {height}");
    }

    #[test]
    fn panel_draws_the_shell_box() {
        let mut d = Details::from_session(0, &shell_session(LocalShell::Bash));
        let (out, height) = draw_panel(&mut d, "local");
        assert_eq!(out.action, DetailsAction::None);
        assert!(!d.dirty);
        assert!(height < 190.0, "panel is too tall: {height}");
    }

    /// A shell bookmark whose name looks like a server gets the hint and the
    /// button that turns it into an SSH bookmark.
    #[test]
    fn panel_offers_the_ssh_switch_for_a_server_like_name() {
        let mut d = Details::from_session(0, &shell_session(LocalShell::PowerShell));
        let (out, height) = draw_panel(&mut d, "203.0.113.10");
        assert_eq!(out.action, DetailsAction::None);
        // The hint and its button take two more rows.
        assert!(height > 100.0, "the hint is missing: {height}");
        assert!(height < 190.0, "panel is too tall: {height}");
    }
}
