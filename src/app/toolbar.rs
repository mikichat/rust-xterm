//! The menu bar and the toolbar: font size, theme, split and multi-execution buttons.

use super::*;

impl App {
    // ---------- top parts ----------

    pub(super) fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu")
            .frame(egui::Frame::new().fill(theme::BG()).inner_margin(egui::Margin::symmetric(4, 2)))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("터미널", |ui| {
                        if ui.button("새 로컬 터미널 열기").clicked() {
                            self.open_local(ctx);
                            ui.close_menu();
                        }
                        if ui.button("명령 모음…").clicked() {
                            self.snippets_win.open = true;
                            ui.close_menu();
                        }
                        if !self.snippets.is_empty() {
                            let list = self.snippets.clone();
                            ui.menu_button("명령 보내기", |ui| {
                                if let Some(bytes) = crate::snippets::menu_items(ui, &list) {
                                    self.send_to_terminals(&bytes, false);
                                    ui.close_menu();
                                }
                            });
                        }
                        if let Some(a) = self.active {
                            if ui.button("탭 복제").clicked() {
                                let s = self.tabs[a].session.clone();
                                self.open_session(s, ctx);
                                ui.close_menu();
                            }
                            if ui.button("탭 이름 바꾸기").clicked() {
                                self.rename = Some((a, self.tabs[a].title.clone()));
                                ui.close_menu();
                            }
                            if ui.button("탭 닫기").clicked() {
                                self.close_tab(a);
                                ui.close_menu();
                            }
                        }
                        if ui.button("모든 탭 닫기").clicked() {
                            while !self.tabs.is_empty() {
                                self.close_tab(0);
                            }
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("터미널에서 찾기").on_hover_text("터미널 화면과 기록에서 텍스트 찾기 (Ctrl+F)").clicked() {
                            self.open_find();
                            ui.close_menu();
                        }
                        if ui
                            .checkbox(&mut self.settings.multi_execution, "다중 실행 모드")
                            .on_hover_text(format!(
                                "입력한 내용이 열려 있는 모든 터미널로 보내집니다\n{}",
                                crate::multiexec::ORIGINAL_HINT
                            ))
                            .changed()
                        {
                            self.settings.save();
                        }
                        // The original has an item that leaves the mode. It is
                        // only there while the mode is on.
                        if self.settings.multi_execution {
                            if ui
                                .button("다중 실행 모드 종료")
                                .on_hover_text(format!(
                                    "다중 실행 모드를 끕니다 (원본의 항목 이름: {})",
                                    crate::multiexec::ORIGINAL_EXIT_CAPTION
                                ))
                                .clicked()
                            {
                                self.settings.multi_execution = false;
                                self.settings.save();
                                ui.close_menu();
                            }
                        }
                        if ui.button("터미널 글꼴 크게").clicked() {
                            self.change_font(1.0);
                        }
                        if ui.button("터미널 글꼴 작게").clicked() {
                            self.change_font(-1.0);
                        }
                    });
                    ui.menu_button("세션", |ui| {
                        if ui.button("새 세션").clicked() {
                            self.editor = Some(Editor::new(EditKind::Ssh));
                            ui.close_menu();
                        }
                        if ui.button("세션 목록 보기").clicked() {
                            self.side = SideTab::Sessions;
                            self.settings.show_sidebar = true;
                            ui.close_menu();
                        }
                        if !self.sessions.is_empty() {
                            ui.separator();
                            let list = self.sessions.clone();
                            for s in list {
                                if ui.button(&s.name).clicked() {
                                    self.open_session(s, ctx);
                                    ui.close_menu();
                                }
                            }
                        }
                    });
                    ui.menu_button("보기", |ui| {
                        if ui.checkbox(&mut self.settings.show_sidebar, "사이드바 표시").changed() {
                            self.settings.save();
                        }
                        if ui.button("주소록").clicked() {
                            self.side = SideTab::Sessions;
                            self.settings.show_sidebar = true;
                            ui.close_menu();
                        }
                        if ui.button("파일 브라우저").clicked() {
                            self.side = SideTab::Files;
                            self.settings.show_sidebar = true;
                            ui.close_menu();
                        }
                        if ui.button("홈 탭").clicked() {
                            self.active = None;
                            ui.close_menu();
                        }
                        ui.separator();
                        // The original keeps the four layouts in its View menu
                        // (the captions at 0x146b93b and the three next to it),
                        // so they are here as well.
                        ui.menu_button("화면 분할", |ui| {
                            for m in split::SplitMode::ALL {
                                let on = self.settings.split_mode == m;
                                if ui.selectable_label(on, m.label()).on_hover_text(m.original_label()).clicked() {
                                    self.set_split_mode(m);
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                    ui.menu_button("설정", |ui| {
                        if ui.button("환경 설정").clicked() {
                            self.settings_open = true;
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("도움말", |ui| {
                        if ui.button("업데이트 확인").clicked() {
                            self.start_update_check(ctx, true);
                            ui.close_menu();
                        }
                        if ui.button("정보").clicked() {
                            self.about_open = true;
                            ui.close_menu();
                        }
                    });
                });
            });
    }

    pub(super) fn change_font(&mut self, d: f32) {
        self.settings.font_pt = (self.settings.font_pt + d).clamp(FONT_PT_MIN, FONT_PT_MAX);
        self.settings.save();
    }

    pub(super) fn toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar")
            .exact_height(52.0)
            .frame(egui::Frame::new().fill(theme::BG()).inner_margin(egui::Margin { left: 6, right: 6, top: 2, bottom: 2 }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if tool_button(ui, Icon::Session, "새 세션", "새 세션 만들기(SSH 또는 로컬 셸)") {
                        self.editor = Some(Editor::new(EditKind::Ssh));
                    }
                    if tool_button(ui, Icon::Star, "주소록", "주소록 보기") {
                        self.side = SideTab::Sessions;
                        self.settings.show_sidebar = true;
                    }
                    if tool_button(ui, Icon::Sftp, "파일", "현재 SSH 세션의 파일 브라우저 열기") {
                        let active = self.active.and_then(|a| self.tabs.get(a)).map(|t| t.session.clone());
                        match active {
                            Some(s) => self.open_file_browser(s, ctx),
                            None => self.toast = "먼저 SSH 세션을 여세요.".into(),
                        }
                    }
                    if tool_button(ui, Icon::Terminal, "터미널", "로컬 터미널 열기") {
                        self.open_local(ctx);
                    }
                    if tool_button(ui, Icon::Sidebar, "보기", "사이드바 표시 또는 숨기기") {
                        self.settings.show_sidebar = !self.settings.show_sidebar;
                        self.settings.save();
                    }
                    self.split_tool_button(ui);
                    self.multiexec_tool_button(ui);
                    if tool_button(ui, Icon::Gear, "설정", "터미널 설정") {
                        self.settings_open = true;
                    }
                    if tool_button(ui, Icon::Help, "도움말", "이 프로그램 정보") {
                        self.about_open = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if tool_button(ui, Icon::Exit, "종료", "프로그램 종료") {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        ui.add_space(10.0);
                        self.theme_switch(ui, ctx);
                    });
                });
            });
    }

    /// The theme switch of the toolbar: the switch over the caption, like the
    /// other toolbar buttons. Off = dark (블랙), on = light (화이트).
    fn theme_switch(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.allocate_ui_with_layout(vec2(56.0, 48.0), egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            let mut light = self.settings.light_theme;
            let tip = if light { "블랙 테마로 바꾸기" } else { "화이트 테마로 바꾸기" };
            if toggle_switch(ui, &mut light).on_hover_text(tip).changed() {
                self.set_theme(ctx, light);
            }
            ui.add_space(3.0);
            ui.label(RichText::new(if light { "화이트" } else { "블랙" }).size(12.0));
        });
    }

    /// Switches the main theme and keeps the choice in the settings file.
    pub(super) fn set_theme(&mut self, ctx: &egui::Context, light: bool) {
        self.settings.light_theme = light;
        apply_theme(ctx, light);
        self.settings.save();
    }

    /// The "Split" button of the toolbar.
    ///
    /// It opens the list of the ways the terminals can be shown: one terminal,
    /// two side by side, two one above the other, or four in a grid. The
    /// original has the same button.
    fn split_tool_button(&mut self, ui: &mut egui::Ui) {
        let resp = tool_button_resp(ui, Icon::Split, "분할", "화면을 여러 터미널로 나눠 보기");
        let popup_id = ui.id().with("split_popup");
        if resp.clicked() {
            ui.memory_mut(|mem| mem.open_popup(popup_id));
        }
        egui::popup::popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(180.0);
                for m in split::SplitMode::ALL {
                    let on = self.settings.split_mode == m;
                    if ui.selectable_label(on, m.label()).on_hover_text(m.original_label()).clicked() {
                        self.set_split_mode(m);
                        ui.memory_mut(|mem| mem.close_popup());
                    }
                }
            },
        );
    }

    /// The "MultiExec" button of the toolbar.
    ///
    /// It turns the multi-execution mode on and off: while the mode is on,
    /// what is typed goes to every open terminal. The original has the same
    /// button (`BtnMultiExecL`).
    ///
    /// While the mode is on the icon keeps the accent colour and a line
    /// surrounds the button, so the user sees that the mode is running.
    fn multiexec_tool_button(&mut self, ui: &mut egui::Ui) {
        let on = self.settings.multi_execution;
        let resp = tool_button_resp_on(ui, Icon::MultiExec, "다중 실행", crate::multiexec::TOOLBAR_TIP, on);
        if resp.clicked() {
            self.settings.multi_execution = !on;
            self.settings.save();
        }
        if on {
            ui.painter().rect_stroke(resp.rect.expand(0.5), 3.0, Stroke::new(1.0f32, theme::ACCENT), egui::StrokeKind::Inside);
        }
    }
}
