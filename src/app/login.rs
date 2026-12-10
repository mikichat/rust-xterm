//! The username prompt for an SSH bookmark without a user, and the saved logins
//! typed at a terminal's password prompt.

use super::*;

pub(super) struct LoginPrompt {
    pub(super) session: Session,
    pub(super) user: String,
    pub(super) remember: bool,
    pub(super) focus: bool,
}

/// One login of a terminal whose password is saved in the vault.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AutoLogin {
    user: String,
    host: String,
    /// The vault key; the password is decrypted only when the prompt shows.
    key: String,
    /// Typed already: a wrong password is never sent twice.
    pub(super) sent: bool,
}

/// The logins of a terminal with a saved password: the jump host first,
/// because OpenSSH asks for it first.
pub(super) fn auto_logins(host: &str, port: u16, user: &str, jump: &str) -> Vec<AutoLogin> {
    let mut out = Vec::new();
    if let Some((ju, jh, jp)) = crate::sftp::parse_jump(jump.trim()) {
        let ju = ju.unwrap_or_else(|| user.to_string());
        let key = vault::key(&ju, &jh, jp);
        if !ju.is_empty() && vault::has(&key) {
            out.push(AutoLogin { user: ju, host: jh, key, sent: false });
        }
    }
    let key = vault::key(user, host, port);
    if !user.is_empty() && vault::has(&key) {
        out.push(AutoLogin { user: user.to_string(), host: host.to_string(), key, sent: false });
    }
    out
}

/// "root@h's password:" or "(root@h) Password:" → ("root", "h").
fn prompt_login(line: &str) -> Option<(String, String)> {
    let l = line.trim();
    let who = if let Some(rest) = l.strip_prefix('(') {
        rest.split(')').next()?
    } else {
        let at = l.to_lowercase().find("'s password:")?;
        l[..at].split_whitespace().last()?
    };
    let (u, h) = who.rsplit_once('@')?;
    Some((u.to_string(), h.to_string()))
}

/// Which saved login the password prompt `line` asks for. A prompt that
/// names no login gets the first one not typed yet.
fn pick_auto_login(line: &str, logins: &[AutoLogin]) -> Option<usize> {
    if !is_password_prompt(line) {
        return None;
    }
    match prompt_login(line) {
        Some((u, h)) => logins.iter().position(|l| !l.sent && l.user == u && l.host.eq_ignore_ascii_case(&h)),
        None => logins.iter().position(|l| !l.sent),
    }
}

/// Types a saved password at the terminal's login prompt, once per login.
pub(super) fn auto_login(t: &mut Terminal, logins: &mut [AutoLogin]) {
    let Some(i) = pick_auto_login(&t.cursor_line(), logins) else { return };
    logins[i].sent = true;
    if let Some(pw) = vault::load(&logins[i].key) {
        let mut bytes = pw.into_bytes();
        bytes.push(b'\r');
        t.write(&bytes);
    }
}

impl App {
    pub(super) fn login_window(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.login else { return };
        let mut open = true;
        #[derive(Clone, Copy, PartialEq)]
        enum LoginAction {
            Connect,
            Cancel,
        }
        let mut action: Option<LoginAction> = None;

        egui::Window::new("SSH 로그인")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                let (host, port) = match &prompt.session.kind {
                    SessionKind::Ssh { host, port, .. } => (host.as_str(), *port),
                    _ => ("", 22),
                };
                let target = if port == 22 {
                    format!("{host}에 연결")
                } else {
                    format!("{host}:{port}에 연결")
                };
                ui.horizontal(|ui| {
                    ui.label(target);
                    ui.label(RichText::new(&prompt.session.name).color(theme::DIM()));
                });

                ui.horizontal(|ui| {
                    ui.label("사용자 이름");
                    let r = ui.text_edit_singleline(&mut prompt.user);
                    if prompt.focus {
                        r.request_focus();
                        prompt.focus = false;
                    }
                });

                ui.checkbox(&mut prompt.remember, "이 북마크에 사용자 이름 저장");

                ui.label(RichText::new("비밀번호는 터미널에서 입력합니다.").small().color(theme::DIM()));

                ui.add_space(4.0);

                let valid = is_valid_username(&prompt.user);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));

                if escape {
                    action = Some(LoginAction::Cancel);
                } else if valid && enter {
                    action = Some(LoginAction::Connect);
                }

                ui.horizontal(|ui| {
                    if ui.add_enabled(valid, egui::Button::new("연결")).clicked() {
                        action = Some(LoginAction::Connect);
                    }
                    if ui.button("취소").clicked() {
                        action = Some(LoginAction::Cancel);
                    }
                });
            });

        if !open {
            action = Some(LoginAction::Cancel);
        }

        match action {
            Some(LoginAction::Connect) => {
                let new_session = with_user(&prompt.session, &prompt.user);
                let remember = prompt.remember;
                let user_trimmed = prompt.user.trim().to_string();
                let bookmark_idx = if remember {
                    bookmark_index(&self.sessions, &prompt.session)
                } else {
                    None
                };
                self.login = None;
                if let Some(i) = bookmark_idx {
                    if let SessionKind::Ssh { user, .. } = &mut self.sessions[i].kind {
                        *user = user_trimmed;
                    }
                    self.save_sessions();
                    if self.details.as_ref().map_or(false, |d| d.index == i) {
                        self.details = None;
                    }
                }
                self.open_session(new_session, ctx);
            }
            Some(LoginAction::Cancel) => {
                self.login = None;
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(user: &str, host: &str) -> AutoLogin {
        AutoLogin { user: user.into(), host: host.into(), key: vault::key(user, host, 22), sent: false }
    }

    /// The saved password goes to the login the prompt names: OpenSSH asks
    /// for the jump host first, then for the server behind it.
    #[test]
    fn auto_login_matches_the_prompt() {
        let mut logins = vec![login("admin", "gw.example.com"), login("root", "10.1.0.5")];
        assert_eq!(pick_auto_login("admin@gw.example.com's password: ", &logins), Some(0));
        assert_eq!(pick_auto_login("root@10.1.0.5's password: ", &logins), Some(1));
        assert_eq!(pick_auto_login("(root@10.1.0.5) Password: ", &logins), Some(1));
        assert_eq!(pick_auto_login("bob@10.1.0.5's password: ", &logins), None);
        assert_eq!(pick_auto_login("root@10.1.0.5:~# ", &logins), None);
        // A prompt that names nobody gets the first login not typed yet.
        logins[0].sent = true;
        assert_eq!(pick_auto_login("Password: ", &logins), Some(1));
        // A password is never typed twice.
        logins[1].sent = true;
        assert_eq!(pick_auto_login("root@10.1.0.5's password: ", &logins), None);
    }
}
