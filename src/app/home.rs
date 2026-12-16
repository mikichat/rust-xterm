//! The start screen (the Home tab): the recent and the saved sessions, and the
//! list of recently opened sessions it keeps.

use super::*;

/// How many sessions the start screen's recent list holds.
pub const RECENT_MAX: usize = 10;

/// What identifies a saved session in the recent list.
pub(super) fn recent_key(s: &Session) -> String {
    format!("{}\u{1f}{}", s.name, s.display_target())
}

/// Puts `key` first, drops an older copy and keeps `RECENT_MAX` entries.
pub(super) fn push_recent(list: &mut Vec<String>, key: String) {
    list.retain(|k| *k != key);
    list.insert(0, key);
    list.truncate(RECENT_MAX);
}

/// The saved sessions of the recent list, newest first. A session that was
/// deleted or changed since is left out.
fn recent_sessions<'a>(saved: &'a [Session], recent: &[String]) -> Vec<&'a Session> {
    recent.iter().filter_map(|k| saved.iter().find(|s| recent_key(s) == *k)).take(RECENT_MAX).collect()
}

/// Hides the first two numbers of every IPv4 address in `text`:
/// "root@203.0.113.20:22" → "root@*.*.113.20:22". Other text is kept.
fn mask_ip(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        // An address starts where a digit does not follow another digit or a dot.
        let starts = chars[i].is_ascii_digit() && (i == 0 || !(chars[i - 1].is_ascii_digit() || chars[i - 1] == '.'));
        if starts {
            let mut j = i;
            let mut parts: Vec<String> = vec![String::new()];
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                if chars[j] == '.' {
                    parts.push(String::new());
                } else {
                    parts.last_mut().unwrap().push(chars[j]);
                }
                j += 1;
            }
            let ipv4 = parts.len() == 4
                && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u16>().is_ok_and(|n| n <= 255));
            let end_ok = j == chars.len() || !chars[j].is_ascii_alphanumeric();
            if ipv4 && end_ok {
                out.push_str(&format!("*.*.{}.{}", parts[2], parts[3]));
            } else {
                out.extend(&chars[i..j]);
            }
            i = j;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

impl App {
    pub(super) fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, theme::CONTENT_BG());
        let mut open: Option<Session> = None;
        ui.vertical_centered(|ui| {
            ui.add_space(rect.height() * 0.10);
            ui.label(RichText::new(APP_NAME).size(34.0).color(theme::TEXT()).strong());
            ui.label(RichText::new("내장 파일 브라우저를 갖춘 터미널과 SSH").size(14.0).color(theme::DIM()));
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                let w = 3.0 * 170.0 + 2.0 * 12.0;
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                if big_button(ui, Icon::Terminal, "로컬 터미널 시작") {
                    self.open_local(ctx);
                }
                ui.add_space(12.0);
                if big_button(ui, Icon::Session, "새 세션") {
                    self.editor = Some(Editor::new(EditKind::Ssh));
                }
                ui.add_space(12.0);
                if big_button(ui, Icon::Ssh, "빠른 연결") {
                    self.side = SideTab::Sessions;
                    self.settings.show_sidebar = true;
                }
            });
            ui.add_space(26.0);
            // The sessions connected last; before the first connection, the
            // first saved ones.
            let recent = recent_sessions(&self.sessions, &self.settings.recent);
            let (title, shown): (&str, Vec<&Session>) = if recent.is_empty() {
                ("저장된 세션", self.sessions.iter().take(RECENT_MAX).collect())
            } else {
                ("최근 연결한 세션", recent)
            };
            ui.label(RichText::new(title).size(15.0).color(theme::TEXT()));
            ui.add_space(6.0);
            if self.sessions.is_empty() {
                ui.label(RichText::new("주소록이 비어 있습니다.").color(theme::DIM()));
            }
            // One row per session, as wide as the three buttons above: the
            // icon, the name, the address dimmed, and the folder on the right.
            // The row lights up under the mouse, so it reads as clickable.
            ui.spacing_mut().item_spacing.y = 2.0;
            for s in shown {
                let (rect, resp) = ui.allocate_exact_size(vec2(3.0 * 170.0 + 2.0 * 12.0, 30.0), Sense::click());
                let hovered = resp.hovered();
                ui.painter().rect_filled(rect, 4.0, if hovered { theme::HEADER() } else { theme::FRAME() });
                if hovered {
                    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
                }
                let icon = match s.kind {
                    SessionKind::Ssh { .. } => Icon::Ssh,
                    SessionKind::Shell(_) => Icon::Terminal,
                    SessionKind::Serial(_) => Icon::Serial,
                };
                theme::draw_icon(ui.painter(), icon, Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(16.0, 16.0)));
                let painter = ui.painter().with_clip_rect(rect.shrink(2.0));
                let name = painter.text(
                    rect.left_center() + vec2(40.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    mask_ip(&s.name),
                    FontId::proportional(14.0),
                    theme::TEXT(),
                );
                // The first two numbers of an address are hidden on the start
                // screen, which others may see over the user's shoulder.
                let mut target = mask_ip(&s.display_target());
                if matches!(s.kind, SessionKind::Shell(_)) && sessions::host_from_text(&s.name).is_some() {
                    target.push_str("  (로컬 셸)");
                }
                painter.text(
                    name.right_center() + vec2(12.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    target,
                    FontId::proportional(13.0),
                    theme::DIM(),
                );
                if !s.folder.is_empty() {
                    painter.text(
                        rect.right_center() - vec2(12.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        sessions::folder_leaf(&s.folder),
                        FontId::proportional(12.0),
                        theme::HINT(),
                    );
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("클릭하면 연결합니다").clicked() {
                    open = Some(s.clone());
                }
            }
        });
        if let Some(s) = open {
            self.open_session(s, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_ip_hides_the_first_two_numbers() {
        assert_eq!(mask_ip("203.0.113.20"), "*.*.113.20");
        assert_eq!(mask_ip("root@203.0.113.20:10022"), "root@*.*.113.20:10022");
        assert_eq!(mask_ip("웹 198.51.100.52 서버"), "웹 *.*.100.52 서버");
        assert_eq!(mask_ip("웹서버pc"), "웹서버pc");
        assert_eq!(mask_ip("example.com"), "example.com");
        assert_eq!(mask_ip("v1.2.3"), "v1.2.3");
        assert_eq!(mask_ip("1.2.3"), "1.2.3");
        assert_eq!(mask_ip("999.1.1.1"), "999.1.1.1");
    }

    #[test]
    fn the_recent_list_keeps_the_last_ten() {
        let mut list = Vec::new();
        for i in 0..12 {
            push_recent(&mut list, format!("s{i}"));
        }
        assert_eq!(list.len(), RECENT_MAX);
        assert_eq!(list[0], "s11");
        push_recent(&mut list, "s5".into());
        assert_eq!(list[0], "s5");
        assert_eq!(list.iter().filter(|k| *k == "s5").count(), 1);
        let a = Session::new_ssh("10.0.0.1", 22, "root");
        let b = Session::new_ssh("10.0.0.2", 22, "root");
        let saved = vec![a.clone(), b.clone()];
        let recent = vec![recent_key(&b), "gone".into(), recent_key(&a)];
        let got: Vec<&Session> = recent_sessions(&saved, &recent);
        assert_eq!(got, vec![&b, &a]);
    }
}
