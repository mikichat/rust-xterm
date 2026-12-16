//! The session list in the sidebar: folders, sessions, drag and drop between
//! folders, and the folder dialog's target.

use super::*;

/// What a folder menu item asks for; applied after the session list is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FolderCmd {
    /// Opens every session of the folder and its subfolders.
    ConnectAll,
    NewSession,
    AddSub,
    Rename,
    Delete,
}

/// The payload of a session drag: the index of the dragged session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SessionDrag(usize);

/// What the session list asks for while it is drawn. The drawing only reads
/// the sessions, so these events are applied after it.
#[derive(Default)]
struct ListEvents {
    /// The session row clicked (an index into the sessions).
    clicked: Option<usize>,
    /// A session action: (index, "open" | "files" | "edit" | "dup" | "delete").
    action: Option<(usize, &'static str)>,
    /// A folder menu item: (folder path, what to do).
    folder: Option<(String, FolderCmd)>,
    /// A session moved to another folder: (index, new folder path).
    move_to: Option<(usize, String)>,
}

/// Where a folder dialog puts its result.
pub(super) enum FolderDialogMode {
    /// A new folder under `parent` ("" for the top level).
    New { parent: String },
    /// The folder at `path` takes the new name.
    Rename { path: String },
}

/// The small dialog that makes a new folder or renames one.
pub(super) struct FolderDialog {
    pub(super) mode: FolderDialogMode,
    pub(super) name: String,
    pub(super) error: String,
}

/// The id under which a folder of the session list keeps its open state. It
/// depends on the folder path only, not on where the folder is drawn.
fn folder_state_id(path: &str) -> egui::Id {
    egui::Id::new(("session_folder", path))
}

/// Opens (true) or closes (false) every folder in `tree`, subfolders of a
/// closed folder included.
fn set_all_folders_open(ctx: &egui::Context, tree: &[String], open: bool) {
    for path in tree {
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ctx, folder_state_id(path), false);
        state.set_open(open);
        state.store(ctx);
    }
}

/// "모두 연결" asks first when a folder holds more sessions than this.
pub(super) const CONNECT_ALL_CONFIRM: usize = 10;

/// The sessions of the folder `path` and of its subfolders, in list order.
fn folder_sessions(list: &[Session], path: &str) -> Vec<usize> {
    if path.is_empty() {
        return Vec::new();
    }
    list.iter().enumerate().filter(|(_, s)| sessions::is_in_folder(&s.folder, path)).map(|(i, _)| i).collect()
}

fn draw_folder_level(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    level: &str,
    tree: &[String],
    list: &[Session],
    selected: Option<usize>,
    ev: &mut ListEvents,
) {
    for path in tree.iter().filter(|p| sessions::folder_parent(p) == level) {
        // The open state is kept per folder path (`folder_state_id`), so the
        // "open all / close all" buttons can reach every folder.
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(ctx, folder_state_id(path), false);
        let mut header_clicked = false;
        let empty = !tree.iter().any(|p| sessions::folder_parent(p) == path.as_str())
            && !list.iter().any(|s| s.folder == *path);
        let mut header = state.show_header(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 0.0, theme::HEADER());
            }
            theme::draw_icon(ui.painter(), Icon::Folder, Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(16.0, 16.0)));
            let name = ui.painter().with_clip_rect(rect).text(
                rect.left_center() + vec2(20.0, 0.0),
                egui::Align2::LEFT_CENTER,
                sessions::folder_leaf(path),
                FontId::proportional(13.0),
                theme::TEXT(),
            );
            if empty {
                ui.painter().with_clip_rect(rect).text(
                    name.right_center() + vec2(8.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "비어 있음",
                    FontId::proportional(11.0),
                    theme::HINT(),
                );
            }
            // A session dragged over the folder is outlined; dropped on it, it moves in.
            if let Some(drag) = resp.dnd_hover_payload::<SessionDrag>() {
                if dropped_folder(list, &drag, path).is_some() {
                    draw_drop_highlight(ui.painter(), rect);
                }
            }
            if let Some(drag) = resp.dnd_release_payload::<SessionDrag>() {
                if let Some(folder) = dropped_folder(list, &drag, path) {
                    ev.move_to = Some((drag.0, folder));
                }
            }
            // A click on the name opens or closes the folder, like its arrow.
            if resp.clicked() {
                header_clicked = true;
            }
            resp.context_menu(|ui| {
                let count = folder_sessions(list, path).len();
                let all = ui
                    .add_enabled(count > 0, egui::Button::new(format!("모두 연결 ({count}개)")))
                    .on_hover_text("이 폴더와 하위 폴더의 세션을 모두 탭으로 엽니다")
                    .on_disabled_hover_text("이 폴더에는 세션이 없습니다");
                if all.clicked() {
                    ev.folder = Some((path.clone(), FolderCmd::ConnectAll));
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("이 폴더에 새 세션").clicked() {
                    ev.folder = Some((path.clone(), FolderCmd::NewSession));
                    ui.close_menu();
                }
                if ui.button("하위 폴더 추가").clicked() {
                    ev.folder = Some((path.clone(), FolderCmd::AddSub));
                    ui.close_menu();
                }
                if ui.button("폴더 이름 바꾸기").clicked() {
                    ev.folder = Some((path.clone(), FolderCmd::Rename));
                    ui.close_menu();
                }
                if ui.button("폴더 삭제").clicked() {
                    ev.folder = Some((path.clone(), FolderCmd::Delete));
                    ui.close_menu();
                }
            });
        });
        if header_clicked {
            header.toggle();
        }
        // An empty folder has no body: an empty one would only leave a stub
        // of the indent line under the header. Its row says "비어 있음" instead.
        if !empty {
            header.body(|ui| draw_folder_level(ui, ctx, path, tree, list, selected, ev));
        }
    }

    for (i, s) in list.iter().enumerate().filter(|(_, s)| s.folder == level) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click_and_drag());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 0.0, theme::HEADER());
        }
        // The selected bookmark stays blue, also under the mouse.
        if selected == Some(i) {
            ui.painter().rect_filled(rect, 0.0, theme::TAB_BLUE);
        }
        let icon = match s.kind {
            SessionKind::Ssh { .. } => Icon::Ssh,
            SessionKind::Shell(_) => Icon::Terminal,
            SessionKind::Serial(_) => Icon::Serial,
        };
        theme::draw_icon(ui.painter(), icon, Rect::from_min_size(rect.min + vec2(4.0, 2.0), vec2(16.0, 16.0)));
        ui.painter().with_clip_rect(rect).text(
            rect.left_center() + vec2(26.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &s.name,
            FontId::proportional(13.0),
            // White on the blue of the selected row, in both themes.
            if selected == Some(i) { Color32::WHITE } else { theme::TEXT() },
        );
        // The row is a drag source: the drag carries its index. While it is
        // dragged, its name follows the pointer (drawn once, by this row only).
        resp.dnd_set_drag_payload(SessionDrag(i));
        if resp.dragged() {
            draw_drag_label(ui.ctx(), &s.name);
        }
        // Another session dropped on this row moves into this row's folder.
        if let Some(drag) = resp.dnd_hover_payload::<SessionDrag>() {
            if drag.0 != i && dropped_folder(list, &drag, &s.folder).is_some() {
                draw_drop_highlight(ui.painter(), rect);
            }
        }
        if let Some(drag) = resp.dnd_release_payload::<SessionDrag>() {
            if drag.0 != i {
                if let Some(folder) = dropped_folder(list, &drag, &s.folder) {
                    ev.move_to = Some((drag.0, folder));
                }
            }
        }
        let resp = resp.on_hover_text(s.display_target());
        if resp.clicked() {
            ev.clicked = Some(i);
        }
        if resp.double_clicked() {
            ev.action = Some((i, "open"));
        }
        resp.context_menu(|ui| {
            if ui.button("실행").clicked() {
                ev.action = Some((i, "open"));
                ui.close_menu();
            }
            if matches!(s.kind, SessionKind::Ssh { .. }) && ui.button("파일 브라우저 열기").clicked() {
                ev.action = Some((i, "files"));
                ui.close_menu();
            }
            if ui.button("세션 편집").clicked() {
                ev.action = Some((i, "edit"));
                ui.close_menu();
            }
            if ui.button("세션 복제").clicked() {
                ev.action = Some((i, "dup"));
                ui.close_menu();
            }
            ui.menu_button("폴더로 이동", |ui| {
                // The folder the session is in now is listed but cannot be picked again.
                if ui.add_enabled(!s.folder.is_empty(), egui::Button::new("(최상위)")).clicked() {
                    ev.move_to = Some((i, String::new()));
                    ui.close_menu();
                }
                for path in tree {
                    if ui.add_enabled(*path != s.folder, egui::Button::new(folder_display(path))).clicked() {
                        ev.move_to = Some((i, path.clone()));
                        ui.close_menu();
                    }
                }
            });
            if ui.button("세션 삭제").clicked() {
                ev.action = Some((i, "delete"));
                ui.close_menu();
            }
        });
    }
}

/// A folder path as the lists show it: "A\\B" gives "A / B".
pub(super) fn folder_display(path: &str) -> String {
    path.replace(sessions::FOLDER_SEP, " / ")
}

/// Where a session dropped on a folder goes: `Some(folder)` when the drop moves
/// the session there, `None` when the session is in that folder already, so the
/// drop changes nothing. `target_folder` is "" for the top level.
fn drop_target(current_folder: &str, target_folder: &str) -> Option<String> {
    (current_folder != target_folder).then(|| target_folder.to_string())
}

/// The folder a dragged session moves to when it is dropped on `target_folder`,
/// or `None` when the drop changes nothing or the session no longer exists.
fn dropped_folder(list: &[Session], drag: &SessionDrag, target_folder: &str) -> Option<String> {
    let s = list.get(drag.0)?;
    drop_target(&s.folder, target_folder)
}

/// Outlines a row or a zone that a dragged session would be dropped on.
fn draw_drop_highlight(painter: &egui::Painter, rect: Rect) {
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0f32, theme::ACCENT), egui::StrokeKind::Inside);
}

/// Draws the name of the session being dragged next to the pointer. It is
/// painted on a layer above the list, so no row covers it.
fn draw_drag_label(ctx: &egui::Context, name: &str) {
    let Some(pos) = ctx.pointer_latest_pos() else { return };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("session_drag")));
    let galley = painter.layout_no_wrap(name.to_string(), FontId::proportional(13.0), theme::TEXT());
    let rect = Rect::from_min_size(pos + vec2(14.0, 6.0), galley.size() + vec2(12.0, 6.0));
    painter.rect_filled(rect, 3.0, theme::HEADER());
    painter.galley(rect.min + vec2(6.0, 3.0), galley, theme::TEXT());
}

/// A folder in a choice list: the top level is "(최상위)".
pub(super) fn folder_label(path: &str) -> String {
    if path.is_empty() {
        "(최상위)".to_string()
    } else {
        folder_display(path)
    }
}

/// The path a folder dialog creates or renames to, or the reason it cannot be
/// used. `tree` holds every folder in use (see `sessions::folder_tree`).
pub(super) fn folder_dialog_target(mode: &FolderDialogMode, name: &str, tree: &[String]) -> Result<String, String> {
    let name = sessions::check_folder_name(name)?;
    let (parent, old) = match mode {
        FolderDialogMode::New { parent } => (parent.as_str(), None),
        FolderDialogMode::Rename { path } => (sessions::folder_parent(path), Some(path.as_str())),
    };
    let target = sessions::folder_join(parent, &name);
    // A folder renamed to its own name is not a clash with itself.
    if Some(target.as_str()) != old && tree.contains(&target) {
        return Err("같은 이름의 폴더가 이미 있습니다.".into());
    }
    Ok(target)
}

impl App {
    /// Opens every session of the folder `path` and its subfolders, each in
    /// its own tab. An SSH session without a user name would need the login
    /// window, which asks for one session at a time, so it is skipped and
    /// named in the message.
    /// Asks before "모두 연결" opens more than `CONNECT_ALL_CONFIRM` tabs.
    pub(super) fn connect_all_window(&mut self, ctx: &egui::Context) {
        let Some((path, n)) = self.confirm_connect_all.clone() else { return };
        let mut go = false;
        let mut cancel = false;
        egui::Window::new("모두 연결")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(format!("\"{}\" 폴더의 세션 {n}개를 한 번에 엽니다.", sessions::folder_leaf(&path)));
                ui.label(RichText::new("탭이 많으면 컴퓨터와 서버에 부담이 됩니다. 파일 목록은 각 탭을 볼 때 연결합니다.").size(12.0).color(theme::DIM()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(format!("{n}개 모두 연결")).color(Color32::WHITE)).fill(theme::TAB_BLUE)).clicked() {
                        go = true;
                    }
                    if ui.button("취소").clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            self.confirm_connect_all = None;
            self.connect_folder(&path, ctx);
        } else if cancel {
            self.confirm_connect_all = None;
        }
    }

    fn connect_folder(&mut self, path: &str, ctx: &egui::Context) {
        let leaf = sessions::folder_leaf(path).to_string();
        let mut opened = 0;
        let mut skipped: Vec<String> = Vec::new();
        self.toast.clear();
        // Many tabs at once: each file browser connects when its tab is shown,
        // not all of them together.
        self.lazy_panels = true;
        for i in folder_sessions(&self.sessions, path) {
            let s = self.sessions[i].clone();
            if matches!(&s.kind, SessionKind::Ssh { user, .. } if user.trim().is_empty()) {
                skipped.push(s.name);
                continue;
            }
            let before = self.tabs.len();
            self.open_session(s, ctx);
            if self.tabs.len() > before {
                opened += 1;
            }
        }
        self.lazy_panels = false;
        // open_session leaves its own message when a session cannot start;
        // that one is kept, as it says what went wrong.
        if skipped.is_empty() {
            if self.toast.is_empty() {
                self.toast = format!("\"{leaf}\" 폴더의 세션 {opened}개를 열었습니다.");
            }
        } else {
            self.toast = format!(
                "\"{leaf}\" 폴더의 세션 {opened}개를 열었습니다. 사용자 이름이 없는 세션 {}개는 건너뛰었습니다: {}",
                skipped.len(),
                truncate_chars(&skipped.join(", "), 80)
            );
        }
    }

    pub(super) fn sessions_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // The list is a pane of its own: clicking a bookmark gives it the keyboard
        // focus (like the original's tree view), so Enter opens the selection
        // without stealing the Enter key from the terminal.
        let list_id = ui.id().with("sessions_list");
        // The stored session can change behind the panel's back (the session
        // editor), so the buffer is rebuilt when it no longer matches it and
        // the user has no unsaved edits.
        let mut rebuild = None;
        let mut clear = false;
        if let Some(d) = &self.details {
            match self.sessions.get(d.index) {
                Some(s) => {
                    if !d.dirty && !d.same_as_session(s) {
                        rebuild = Some(d.index);
                    }
                }
                None => clear = true,
            }
        }
        if clear {
            self.selected = None;
            self.details = None;
        } else if let Some(i) = rebuild {
            self.details = Some(details::Details::for_editing(i, &self.sessions[i]));
        }

        // The list keeps the top of the sidebar, the details box the bottom.
        let avail = ui.available_rect_before_wrap();
        // Tall enough for the SSH fields (host, port, username, key), the hint line
        // and the Connect / Save / Revert buttons; a local shell needs less.
        let details_h = match &self.details {
            Some(d) if d.kind == details::DetailsKind::Ssh => 250.0,
            Some(_) => 190.0,
            None => 72.0,
        };
        let split = (avail.max.y - details_h).max(avail.min.y + 40.0).min(avail.max.y);
        let list_rect = Rect::from_min_max(avail.min, pos2(avail.max.x, split));
        let details_rect = Rect::from_min_max(pos2(avail.min.x, split), avail.max);
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));

        let (hdr, hdr_resp) = list_ui.allocate_exact_size(vec2(list_ui.available_width(), 20.0), Sense::hover());
        list_ui.painter().rect_filled(hdr, 0.0, theme::HEADER());
        theme::draw_icon(list_ui.painter(), Icon::Star, Rect::from_min_size(hdr.min + vec2(3.0, 2.0), vec2(16.0, 16.0)));
        list_ui.painter().text(hdr.left_center() + vec2(24.0, 0.0), egui::Align2::LEFT_CENTER, "사용자 세션", FontId::proportional(13.0), theme::TEXT());
        // "펴기" and "접기" on the right of the header open or close every
        // folder of the tree at once.
        let mut right = hdr.max.x - 4.0;
        for (caption, open, tip) in [("접기", false, "모든 폴더 접기"), ("펴기", true, "모든 폴더 펴기")] {
            let w = 34.0;
            let r = Rect::from_min_max(pos2(right - w, hdr.min.y + 1.0), pos2(right, hdr.max.y - 1.0));
            right -= w + 4.0;
            let resp = list_ui.interact(r, list_ui.id().with(("tree_all", caption)), Sense::click());
            if resp.hovered() {
                list_ui.painter().rect_filled(r, 3.0, theme::FRAME());
                list_ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0_f32, theme::ACCENT), egui::StrokeKind::Inside);
            }
            let color = if resp.hovered() { theme::TEXT() } else { theme::DIM() };
            list_ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, caption, FontId::proportional(12.0), color);
            if resp.on_hover_text(tip).clicked() {
                self.tree_cmd = Some(open);
            }
        }
        // The rows only read the sessions, so what the user does is collected in
        // `ev` and applied after the drawing.
        let mut ev = ListEvents::default();
        // Dropping a session on this header moves it to the top level.
        if let Some(drag) = hdr_resp.dnd_hover_payload::<SessionDrag>() {
            if dropped_folder(&self.sessions, &drag, "").is_some() {
                draw_drop_highlight(list_ui.painter(), hdr);
            }
        }
        if let Some(drag) = hdr_resp.dnd_release_payload::<SessionDrag>() {
            if let Some(folder) = dropped_folder(&self.sessions, &drag, "") {
                ev.move_to = Some((drag.0, folder));
            }
        }
        // Two full-size buttons with room around them, so they do not stick to
        // the header above or the first folder below.
        list_ui.add_space(5.0);
        list_ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().button_padding = vec2(8.0, 3.0);
            if ui.button("+ 새 세션").on_hover_text("새 SSH 또는 로컬 셸 세션 만들기").clicked() {
                self.editor = Some(Editor::new(EditKind::Ssh));
            }
            if ui.button("+ 새 폴더").on_hover_text("맨 위에 새 폴더 만들기").clicked() {
                self.folder_dialog = Some(FolderDialog { mode: FolderDialogMode::New { parent: String::new() }, name: String::new(), error: String::new() });
            }
        });
        list_ui.add_space(4.0);
        // Every folder in use, parents included, in the order the tree is drawn.
        let tree = sessions::folder_tree(&self.sessions, &self.folders);
        // "펴기"/"접기", and the folded tree at program start.
        if let Some(open) = self.tree_cmd.take() {
            set_all_folders_open(ctx, &tree, open);
        }
        let enter_pressed = list_ui.input(|i| i.key_pressed(egui::Key::Enter));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut list_ui, |ui| {
            if self.sessions.is_empty() && self.folders.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("저장된 세션이 없습니다.\n위쪽의 \"새 세션\"을 눌러 서버를 추가하세요.").color(theme::DIM()));
            }
            draw_folder_level(ui, ctx, "", &tree, &self.sessions, self.selected, &mut ev);
            // The empty space under the last row is a drop zone for the top level.
            let (zone, zone_resp) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(20.0)), Sense::hover());
            if let Some(drag) = zone_resp.dnd_hover_payload::<SessionDrag>() {
                if dropped_folder(&self.sessions, &drag, "").is_some() {
                    draw_drop_highlight(ui.painter(), zone);
                }
            }
            if let Some(drag) = zone_resp.dnd_release_payload::<SessionDrag>() {
                if let Some(folder) = dropped_folder(&self.sessions, &drag, "") {
                    ev.move_to = Some((drag.0, folder));
                }
            }
        });
        let mut action = ev.action;
        // A single click selects the bookmark and fills the details box.
        if let Some(i) = ev.clicked {
            if i < self.sessions.len() {
                self.selected = Some(i);
                self.details = Some(details::Details::for_editing(i, &self.sessions[i]));
                // The list takes the keyboard focus, so Enter opens the selection.
                ctx.memory_mut(|m| m.request_focus(list_id));
            }
        }
        // A folder menu item, then a session moved to another folder.
        if let Some((path, cmd)) = ev.folder.take() {
            match cmd {
                FolderCmd::ConnectAll => {
                    let n = folder_sessions(&self.sessions, &path).len();
                    if n > CONNECT_ALL_CONFIRM {
                        self.confirm_connect_all = Some((path, n));
                    } else {
                        self.connect_folder(&path, ctx);
                    }
                }
                FolderCmd::NewSession => {
                    let mut e = Editor::new(EditKind::Ssh);
                    e.folder = path;
                    self.editor = Some(e);
                }
                FolderCmd::AddSub => {
                    self.folder_dialog = Some(FolderDialog { mode: FolderDialogMode::New { parent: path }, name: String::new(), error: String::new() });
                }
                FolderCmd::Rename => {
                    let name = sessions::folder_leaf(&path).to_string();
                    self.folder_dialog = Some(FolderDialog { mode: FolderDialogMode::Rename { path }, name, error: String::new() });
                }
                FolderCmd::Delete => {
                    let leaf = sessions::folder_leaf(&path).to_string();
                    sessions::remove_folder(&mut self.sessions, &mut self.folders, &path);
                    self.save_sessions();
                    self.toast = format!("\"{leaf}\" 폴더를 삭제했습니다. 안의 세션은 상위 폴더로 옮겨졌습니다.");
                }
            }
        }
        if let Some((i, path)) = ev.move_to.take() {
            if i < self.sessions.len() {
                self.sessions[i].folder = path;
                self.save_sessions();
            }
        }

        // ---------- the "Session details" box ----------
        let mut details_ui = ui.new_child(egui::UiBuilder::new().max_rect(details_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let name = match &self.details {
            Some(d) => self.sessions.get(d.index).map(|s| s.name.clone()).unwrap_or_default(),
            None => String::new(),
        };
        let mut panel_action = details::DetailsAction::None;
        let mut text_focused = false;
        if let Some(d) = self.details.as_mut() {
            let out = details::panel(&mut details_ui, d, &name, ctx);
            panel_action = out.action;
            text_focused = out.text_focused;
        } else {
            // With nothing selected, the box keeps its title bar, so the
            // sidebar reads as a list above and a details box below, and the
            // hint sits under that title instead of floating on its own.
            let (hdr, _) = details_ui.allocate_exact_size(vec2(details_ui.available_width(), 20.0), Sense::hover());
            details_ui.painter().rect_filled(hdr, 0.0, theme::HEADER());
            details_ui.painter().text(hdr.left_center() + vec2(24.0, 0.0), egui::Align2::LEFT_CENTER, "세션 정보", FontId::proportional(13.0), theme::TEXT());
            details_ui.add_space(8.0);
            details_ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("목록에서 세션을 클릭하면\n주소와 포트를 여기서 고칠 수 있습니다.").color(theme::HINT()).size(12.0));
            });
        }
        // The catch-all keeps this compiling when the panel grows a new action.
        #[allow(unreachable_patterns)]
        match &panel_action {
            details::DetailsAction::None => {}
            details::DetailsAction::Save => {
                let mut err: Option<String> = None;
                if let Some(d) = &self.details {
                    let i = d.index;
                    if i < self.sessions.len() {
                        if let Err(e) = d.apply_to(&mut self.sessions[i]) {
                            err = Some(e);
                        }
                    }
                }
                if let Some(d) = self.details.as_mut() {
                    match &err {
                        Some(e) => d.error = e.clone(),
                        None => {
                            d.dirty = false;
                            d.error.clear();
                        }
                    }
                }
                if err.is_none() {
                    self.save_sessions();
                }
            }
            details::DetailsAction::Connect => {
                let mut err: Option<String> = None;
                let mut changed = false;
                let mut target: Option<usize> = None;
                if let Some(d) = &self.details {
                    let i = d.index;
                    if i < self.sessions.len() {
                        changed = !d.same_as_session(&self.sessions[i]);
                        match d.apply_to(&mut self.sessions[i]) {
                            Ok(()) => target = Some(i),
                            Err(e) => err = Some(e),
                        }
                    }
                }
                if let Some(d) = self.details.as_mut() {
                    match &err {
                        Some(e) => d.error = e.clone(),
                        None => {
                            d.dirty = false;
                            d.error.clear();
                        }
                    }
                }
                if err.is_none() {
                    if changed {
                        self.save_sessions();
                    }
                    if let Some(i) = target {
                        let s = self.sessions[i].clone();
                        self.open_session(s, ctx);
                    }
                }
            }
            details::DetailsAction::Revert => {
                let i = self.details.as_ref().map(|d| d.index);
                if let Some(i) = i {
                    if i < self.sessions.len() {
                        self.details = Some(details::Details::for_editing(i, &self.sessions[i]));
                    }
                }
            }
            _ => {}
        }
        // Enter opens the selected bookmark, but only while the list itself has the
        // keyboard focus: the terminal keeps it otherwise, so Enter there is typed
        // into the shell, and a text field of the details box takes it as well.
        if enter_pressed && !text_focused && ctx.memory(|m| m.has_focus(list_id)) {
            if let Some(sel) = self.selected {
                action = Some((sel, "open"));
            }
        }
        if let Some((i, what)) = action {
            if i >= self.sessions.len() {
                return;
            }
            match what {
                "open" => {
                    let s = self.sessions[i].clone();
                    self.open_session(s, ctx);
                }
                "files" => {
                    let s = self.sessions[i].clone();
                    self.open_file_browser(s, ctx);
                }
                "edit" => self.editor = Some(Editor::from_session(i, &self.sessions[i])),
                "dup" => {
                    let mut s = self.sessions[i].clone();
                    s.name = format!("{} (copy)", s.name);
                    self.sessions.insert(i + 1, s);
                    self.save_sessions();
                    // The copy sits at i + 1, so the rows after i moved down.
                    if let Some(sel) = self.selected {
                        if sel > i {
                            self.selected = Some(sel + 1);
                            if let Some(d) = self.details.as_mut() {
                                d.index = sel + 1;
                            }
                        }
                    }
                }
                "delete" => {
                    self.sessions.remove(i);
                    self.save_sessions();
                    match self.selected {
                        Some(sel) if sel == i => {
                            self.selected = None;
                            self.details = None;
                        }
                        Some(sel) if sel > i => {
                            self.selected = Some(sel - 1);
                            if let Some(d) = self.details.as_mut() {
                                d.index = sel - 1;
                            }
                        }
                        _ => {}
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
    fn open_all_and_close_all_reach_nested_folders() {
        // A folder's open state does not depend on where it is drawn, so a
        // subfolder inside a closed folder is opened or closed as well.
        assert_eq!(folder_state_id("A\\B"), folder_state_id("A\\B"));
        assert_ne!(folder_state_id("A"), folder_state_id("A\\B"));
        let ctx = egui::Context::default();
        let tree = vec!["A".to_string(), "A\\B".to_string(), "C".to_string()];
        let is_open = |p: &str| egui::collapsing_header::CollapsingState::load_with_default_open(&ctx, folder_state_id(p), false).is_open();
        // Folders start closed.
        assert!(tree.iter().all(|p| !is_open(p)));
        set_all_folders_open(&ctx, &tree, true);
        assert!(tree.iter().all(|p| is_open(p)), "펴기 opens every folder");
        set_all_folders_open(&ctx, &tree, false);
        assert!(tree.iter().all(|p| !is_open(p)), "접기 closes every folder");
    }

    /// "모두 연결" takes the folder's own sessions and those of its
    /// subfolders, but not a folder that only starts with the same name.
    #[test]
    fn folder_sessions_include_subfolders_only() {
        let at = |name: &str, folder: &str| {
            let mut s = Session::new_ssh(name, 22, "root");
            s.folder = folder.into();
            s
        };
        let list = vec![at("a", "Web"), at("b", "Web\\Prod"), at("c", "Webmail"), at("d", ""), at("e", "Web")];
        assert_eq!(folder_sessions(&list, "Web"), vec![0, 1, 4]);
        assert_eq!(folder_sessions(&list, "Web\\Prod"), vec![1]);
        assert!(folder_sessions(&list, "").is_empty());
        assert!(folder_sessions(&list, "None").is_empty());
    }

    #[test]
    fn folder_paths_show_with_slashes_and_the_top_level_by_name() {
        assert_eq!(folder_display("A\\B"), "A / B");
        assert_eq!(folder_display("A"), "A");
        assert_eq!(folder_label(""), "(최상위)");
        assert_eq!(folder_label("A\\B"), "A / B");
    }

    #[test]
    fn folder_dialog_makes_and_renames_folders() {
        let tree = vec!["A".to_string(), "A\\B".to_string(), "C".to_string()];
        let new_top = FolderDialogMode::New { parent: String::new() };
        let new_under_a = FolderDialogMode::New { parent: "A".to_string() };
        let rename_b = FolderDialogMode::Rename { path: "A\\B".to_string() };
        assert_eq!(folder_dialog_target(&new_top, " Work ", &tree), Ok("Work".to_string()));
        assert_eq!(folder_dialog_target(&new_under_a, "D", &tree), Ok("A\\D".to_string()));
        assert_eq!(folder_dialog_target(&rename_b, "E", &tree), Ok("A\\E".to_string()));
        // Keeping the same name is not a clash with the folder itself.
        assert_eq!(folder_dialog_target(&rename_b, "B", &tree), Ok("A\\B".to_string()));
    }

    #[test]
    fn folder_dialog_refuses_a_name_in_use_or_a_bad_name() {
        let tree = vec!["A".to_string(), "A\\B".to_string(), "C".to_string()];
        let new_under_a = FolderDialogMode::New { parent: "A".to_string() };
        let rename_a = FolderDialogMode::Rename { path: "A".to_string() };
        let clash = Err("같은 이름의 폴더가 이미 있습니다.".to_string());
        assert_eq!(folder_dialog_target(&new_under_a, "B", &tree), clash);
        // A top-level folder cannot take the name of another top-level folder.
        assert_eq!(folder_dialog_target(&rename_a, "C", &tree), clash);
        assert!(folder_dialog_target(&new_under_a, "a\\b", &tree).is_err());
        assert_eq!(
            folder_dialog_target(&FolderDialogMode::New { parent: String::new() }, "  ", &tree),
            Err("폴더 이름을 입력하세요.".to_string())
        );
    }

    #[test]
    fn a_session_dropped_in_its_own_folder_changes_nothing() {
        let a = sessions::folder_join("", "A");
        let a_b = sessions::folder_join(&a, "B");
        assert_eq!(drop_target("", ""), None);
        assert_eq!(drop_target(&a, &a), None);
        assert_eq!(drop_target(&a_b, &a_b), None);
    }

    #[test]
    fn a_session_dropped_on_another_folder_moves_into_it() {
        let a = sessions::folder_join("", "A");
        let a_b = sessions::folder_join(&a, "B");
        // Into a folder, out to the top level, and between two levels.
        assert_eq!(drop_target("", &a), Some(a.clone()));
        assert_eq!(drop_target(&a, ""), Some(String::new()));
        assert_eq!(drop_target(&a_b, &a), Some(a.clone()));
        assert_eq!(drop_target(&a, &a_b), Some(a_b));
    }

    #[test]
    fn a_drag_moves_only_a_session_that_is_in_the_list() {
        let list = vec![Session::new_ssh("10.0.0.1", 22, "root")];
        // The session in the top level is dropped on folder "X" and moves there.
        assert_eq!(dropped_folder(&list, &SessionDrag(0), "X"), Some("X".to_string()));
        // Dropped on the top level it is already in, nothing happens.
        assert_eq!(dropped_folder(&list, &SessionDrag(0), ""), None);
        // An index that is not in the list (a stale payload) moves nothing.
        assert_eq!(dropped_folder(&list, &SessionDrag(3), "X"), None);
    }
}
