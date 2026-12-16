//! The tab strip above the content: drawing the tabs and dragging one to a new place.

use super::*;

/// Where a tab dropped at `x` goes: before the first tab whose middle lies to
/// the right of `x`, or last.
fn tab_drop_index(centers: &[f32], x: f32) -> usize {
    centers.iter().position(|c| x < *c).unwrap_or(centers.len())
}

/// The new order of `n` tabs after tab `from` is dropped before slot `to`,
/// or None when nothing moves.
fn moved_order(n: usize, from: usize, to: usize) -> Option<Vec<usize>> {
    if from >= n || to > n || to == from || to == from + 1 {
        return None;
    }
    let mut order: Vec<usize> = (0..n).collect();
    let t = order.remove(from);
    let at = if to > from { to - 1 } else { to };
    order.insert(at, t);
    Some(order)
}

impl App {
    /// Moves tab `from` so it lands before the tab that is now at `to`
    /// (`to` = the number of tabs puts it last). The tab in front stays in
    /// front; the split keeps its panes, as they hold tab numbers.
    fn move_tab(&mut self, from: usize, to: usize) {
        let active = self.active.map(|a| self.tabs[a].number);
        if let Some(order) = moved_order(self.tabs.len(), from, to) {
            let mut old: Vec<Option<Tab>> = std::mem::take(&mut self.tabs).into_iter().map(Some).collect();
            self.tabs = order.into_iter().filter_map(|i| old[i].take()).collect();
            self.active = active.and_then(|n| self.tabs.iter().position(|t| t.number == n));
        }
    }

    pub(super) fn tab_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(bar, 0.0, theme::BG());
        let mut x = bar.min.x + 4.0;
        let font = FontId::proportional(13.0);
        let mut clicked: Option<Option<usize>> = None;
        let mut close: Option<usize> = None;
        let mut ctx_action: Option<(usize, &'static str)> = None;

        // The tab being dragged and where it would land.
        let mut dragging: Option<usize> = None;
        let mut dropped: Option<usize> = None;
        let mut centers: Vec<f32> = Vec::with_capacity(self.tabs.len());
        let mut lefts: Vec<f32> = Vec::with_capacity(self.tabs.len());
        let mut last_right = x;

        // Whether this window is the one the user works in. While another
        // program has the focus, the tab in front loses its orange bar.
        let win_focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        // The tab in front: as tall as the bar, filled with the colour of the
        // pane under it (so it joins the terminal), an accent bar on top and
        // no line under it. The others are lower, greyer and dimmer.
        let active_fill = |under_term: bool| if under_term { theme::TERM_BG() } else { theme::CONTENT_BG() };
        let draw_tab = |x: f32, w: f32, active: bool, under_term: bool, id: egui::Id, sense: Sense| -> (Rect, egui::Response) {
            let top = if active { bar.min.y + 1.0 } else { bar.min.y + 4.0 };
            let r = Rect::from_min_max(pos2(x, top), pos2(x + w, bar.max.y));
            let slant = 8.0;
            let fill = if active { active_fill(under_term) } else { theme::TAB_IDLE() };
            let pts = vec![
                pos2(r.min.x, r.max.y),
                pos2(r.min.x + slant, r.min.y),
                pos2(r.max.x - slant, r.min.y),
                pos2(r.max.x, r.max.y),
            ];
            p.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::new(1.0f32, theme::BORDER())));
            if active {
                p.line_segment(
                    [pos2(r.min.x + slant - 1.0, r.min.y + 1.5), pos2(r.max.x - slant + 1.0, r.min.y + 1.5)],
                    Stroke::new(3.0f32, theme::tab_accent(win_focused)),
                );
            }
            let resp = ui.interact(r, id, sense);
            (r, resp)
        };
        // Where the tab in front stands, so the line under the bar leaves a
        // gap there and the tab runs into the pane.
        let mut active_span: Option<(f32, f32, Color32)> = None;

        // Home tab
        let (r, resp) = draw_tab(x, 40.0, self.active.is_none(), false, ui.id().with("home_tab"), Sense::click());
        if self.active.is_none() {
            active_span = Some((r.min.x, r.max.x, active_fill(false)));
        }
        theme::draw_icon(&p, Icon::House, Rect::from_center_size(r.center() + vec2(0.0, 1.0), vec2(16.0, 16.0)));
        if resp.on_hover_text("홈").clicked() {
            clicked = Some(None);
        }
        x += 38.0;

        for i in 0..self.tabs.len() {
            // Only SSH tabs follow the remote title: Windows' console host sets the
            // local shell's title to its exe path, which would hide the session name.
            let term_title = match (&self.tabs[i].body, &self.tabs[i].session.kind) {
                (Body::Term { term: Some(t), .. }, SessionKind::Ssh { .. }) => remote_title(t.title()),
                _ => String::new(),
            };
            let renamed = self.tabs[i].renamed;
            let label = format!("{}. {}", self.tabs[i].number, display_title(&self.tabs[i].title, &term_title, renamed));
            let tw = p.layout_no_wrap(label.clone(), font.clone(), theme::TEXT()).size().x;
            let w = (tw + 66.0).clamp(110.0, 280.0);
            let active = self.active == Some(i);
            let under_term = matches!(self.tabs[i].body, Body::Term { .. });
            let (r, resp) = draw_tab(x, w, active, under_term, ui.id().with(("tab", i)), Sense::click_and_drag());
            if active {
                active_span = Some((r.min.x, r.max.x, active_fill(under_term)));
            }
            centers.push(r.center().x);
            lefts.push(r.min.x);
            last_right = r.max.x;
            if resp.dragged() {
                dragging = Some(i);
            }
            if resp.drag_stopped() {
                dropped = Some(i);
            }
            let icon = match (&self.tabs[i].session.kind, &self.tabs[i].body) {
                (_, Body::Sftp { .. }) => Icon::Sftp,
                (SessionKind::Ssh { .. }, _) => Icon::Ssh,
                (SessionKind::Shell(_), _) => Icon::Terminal,
                (SessionKind::Serial(_), _) => Icon::Serial,
            };
            theme::draw_icon(&p, icon, Rect::from_min_size(pos2(r.min.x + 12.0, r.center().y - 7.0), vec2(14.0, 14.0)));
            // A tab whose program ended (a dropped connection) gets a red dot
            // on its icon, so it shows also while another tab is in front.
            let dropped_link = matches!(&self.tabs[i].body, Body::Term { term: Some(t), .. } if t.stopped)
                || matches!(&self.tabs[i].body, Body::Term { error: Some(_), .. });
            if dropped_link {
                p.circle(pos2(r.min.x + 25.0, r.center().y + 5.0), 3.5, theme::ERROR(), Stroke::new(1.0f32, theme::BG()));
            }
            p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.max.x - 26.0, r.max.y))).text(
                pos2(r.min.x + 32.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                &label,
                font.clone(),
                if !active { theme::TAB_IDLE_TEXT() } else if under_term { theme::TERM_FG() } else { theme::TEXT() },
            );
            let xr = Rect::from_center_size(pos2(r.max.x - 18.0, r.center().y), vec2(14.0, 14.0));
            let xresp = ui.interact(xr, ui.id().with(("tabx", i)), Sense::click());
            let xc = if xresp.hovered() { Color32::WHITE } else { theme::DIM() };
            p.line_segment([xr.min + vec2(3.0, 3.0), xr.max - vec2(3.0, 3.0)], Stroke::new(1.3f32, xc));
            p.line_segment([pos2(xr.max.x - 3.0, xr.min.y + 3.0), pos2(xr.min.x + 3.0, xr.max.y - 3.0)], Stroke::new(1.3f32, xc));
            if xresp.clicked() || resp.middle_clicked() {
                close = Some(i);
            } else if resp.clicked() {
                clicked = Some(Some(i));
            }
            let mut tip = format!("{}\n{}", full_title(&self.tabs[i].title, &term_title, renamed), self.tabs[i].session.display_target());
            if dropped_link {
                tip.push_str("\n연결이 끊겼습니다 (우클릭 › 다시 연결)");
            }
            resp.on_hover_text(tip).context_menu(|ui| {
                if dropped_link && ui.button("다시 연결").clicked() {
                    ctx_action = Some((i, "reconnect"));
                    ui.close_menu();
                }
                for (label, what) in [
                    ("탭 이름 바꾸기", "rename"),
                    ("탭 복제", "dup"),
                    ("탭 닫기", "close"),
                    ("왼쪽 탭 모두 닫기", "left"),
                    ("오른쪽 탭 모두 닫기", "right"),
                    ("모든 탭 닫기", "all"),
                ] {
                    if ui.button(label).clicked() {
                        ctx_action = Some((i, what));
                        ui.close_menu();
                    }
                }
            });
            x += w - 6.0;
        }
        // A dragged tab shows where it will land: an orange bar between tabs.
        let pointer_x = ui.ctx().pointer_interact_pos().map(|p| p.x);
        if let (Some(from), Some(px)) = (dragging, pointer_x) {
            let to = tab_drop_index(&centers, px);
            if to != from {
                let lx = if to < lefts.len() { lefts[to] + 3.0 } else { last_right - 3.0 };
                p.line_segment([pos2(lx, bar.min.y + 3.0), pos2(lx, bar.max.y)], Stroke::new(3.0f32, theme::ACCENT));
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        // New tab button
        let (r, resp) = draw_tab(x + 4.0, 38.0, false, false, ui.id().with("plus_tab"), Sense::click());
        theme::draw_icon(&p, Icon::Plus, Rect::from_center_size(r.center() + vec2(0.0, 1.0), vec2(14.0, 14.0)));
        if resp.on_hover_text("새 로컬 터미널 열기").clicked() {
            self.open_local(ctx);
        }
        p.line_segment([pos2(bar.min.x, bar.max.y - 0.5), pos2(bar.max.x, bar.max.y - 0.5)], Stroke::new(1.0f32, theme::BORDER()));
        if let Some((l, r, fill)) = active_span {
            p.line_segment([pos2(l + 1.0, bar.max.y - 0.5), pos2(r - 1.0, bar.max.y - 0.5)], Stroke::new(1.5f32, fill));
        }

        if let Some(c) = clicked {
            self.active = c;
            if let Some(i) = c {
                self.tabs[i].want_focus = true;
            }
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
        if let (Some(from), Some(px)) = (dropped, pointer_x) {
            let to = tab_drop_index(&centers, px);
            self.move_tab(from, to);
        }
        if let Some((i, what)) = ctx_action {
            match what {
                "reconnect" => {
                    self.restart_tab(i, ctx);
                    self.tabs[i].link.attempts = 0;
                }
                "rename" => self.rename = Some((i, self.tabs[i].title.clone())),
                "dup" => {
                    let s = self.tabs[i].session.clone();
                    self.open_session(s, ctx);
                }
                "close" => self.close_tab(i),
                "left" => {
                    for _ in 0..i {
                        self.close_tab(0);
                    }
                }
                "right" => {
                    while self.tabs.len() > i + 1 {
                        self.close_tab(i + 1);
                    }
                }
                "all" => {
                    while !self.tabs.is_empty() {
                        self.close_tab(0);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_in_front_shows_whether_the_window_has_the_focus() {
        assert_eq!(theme::tab_accent(true), theme::ACCENT, "orange while this window has the focus");
        let away = theme::tab_accent(false);
        assert_ne!(away, theme::ACCENT, "another program has the focus: the bar turns grey");
        assert!(away.r() == away.g() && away.g() == away.b(), "grey has no colour");
    }

    #[test]
    fn dragging_a_tab_reorders_the_tabs() {
        let centers = [50.0, 150.0, 250.0];
        assert_eq!(tab_drop_index(&centers, 10.0), 0);
        assert_eq!(tab_drop_index(&centers, 160.0), 2);
        assert_eq!(tab_drop_index(&centers, 900.0), 3);
        // Tab 0 dropped after the last tab.
        assert_eq!(moved_order(3, 0, 3), Some(vec![1, 2, 0]));
        // Tab 2 dropped before the first.
        assert_eq!(moved_order(3, 2, 0), Some(vec![2, 0, 1]));
        // Dropped on its own place: nothing moves.
        assert_eq!(moved_order(3, 1, 1), None);
        assert_eq!(moved_order(3, 1, 2), None);
        assert_eq!(moved_order(3, 5, 0), None);
    }
}
