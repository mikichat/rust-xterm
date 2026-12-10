//! The settings window, and the list of saved passwords it shows.

use super::*;

/// The settings window's list of saved passwords: one row per login with a
/// delete button. The passwords themselves are never decrypted here.
fn saved_passwords_list(ui: &mut egui::Ui) {
    let keys = vault::keys();
    if keys.is_empty() {
        ui.label(
            RichText::new("저장된 비밀번호가 없습니다. 세션 설정에서 '암호화하여 저장'을 켜면 여기에 나옵니다.")
                .size(11.5)
                .color(theme::DIM()),
        );
        return;
    }
    egui::Grid::new("saved_passwords").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
        for k in &keys {
            ui.label(RichText::new(k).monospace());
            if ui.small_button("삭제").on_hover_text("이 로그인의 저장된 비밀번호를 지웁니다").clicked() {
                vault::remove(k);
            }
            ui.end_row();
        }
    });
    ui.label(
        RichText::new("Windows 계정으로 암호화(DPAPI)되어 있어 이 PC의 지금 사용자만 풀 수 있습니다.")
            .size(11.5)
            .color(theme::DIM()),
    );
}

impl App {
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if self.settings_open {
            let mut open = true;
            let mut changed = false;
            let mut light = self.settings.light_theme;
            egui::Window::new("설정")
                .collapsible(false)
                .resizable(false)
                .default_width(440.0)
                .open(&mut open)
                .show(ctx, |ui| {
                    // The window scrolls when its sections are taller than
                    // the program's window.
                    egui::ScrollArea::vertical().max_height(ctx.screen_rect().height() - 120.0).min_scrolled_height((ctx.screen_rect().height() - 160.0).min(720.0)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    // One labelled grid per section, so every value starts at
                    // the same x and the sections read as groups.
                    let section = |ui: &mut egui::Ui, title: &str| {
                        ui.add_space(4.0);
                        ui.label(RichText::new(title).strong().size(14.0));
                        ui.add_space(2.0);
                    };

                    section(ui, "화면");
                    egui::Grid::new("settings_screen").num_columns(2).spacing([16.0, 8.0]).min_col_width(110.0).show(ui, |ui| {
                        ui.label("테마");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("블랙").color(if light { theme::DIM() } else { theme::TEXT() }));
                            toggle_switch(ui, &mut light);
                            ui.label(RichText::new("화이트").color(if light { theme::TEXT() } else { theme::DIM() }));
                        });
                        ui.end_row();
                    });

                    ui.separator();
                    section(ui, "터미널 글꼴");
                    egui::Grid::new("settings_font").num_columns(2).spacing([16.0, 8.0]).min_col_width(110.0).show(ui, |ui| {
                        // The original keeps the font name under the INI key
                        // "Font2" and the size under "FontHeight2".
                        ui.label("글꼴");
                        egui::ComboBox::from_id_salt("terminal_font")
                            .selected_text(self.settings.font_name.clone())
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for (name, _) in FONT_CHOICES {
                                    if ui.selectable_value(&mut self.settings.font_name, name.to_string(), name).changed() {
                                        self.font_changed = true;
                                        changed = true;
                                    }
                                }
                            });
                        ui.end_row();
                        ui.label("글꼴 크기");
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(egui::DragValue::new(&mut self.settings.font_pt).range(FONT_PT_MIN..=FONT_PT_MAX).speed(0.2).suffix(" pt"))
                                .changed();
                        });
                        ui.end_row();
                    });
                    // The original's own font cannot be copied, so it is only
                    // named here; the terminal draws with D2Coding.
                    ui.label(
                        RichText::new(format!(
                            "원본 글꼴 {FONT_NAME_ORIGINAL}은 복사할 수 없어 목록의 글꼴로 그립니다. (설정 키: {FONT_NAME_KEY}, {FONT_HEIGHT_KEY})"
                        ))
                        .size(11.5)
                        .color(theme::DIM()),
                    );

                    ui.separator();
                    section(ui, "터미널");
                    egui::Grid::new("settings_terminal").num_columns(2).spacing([16.0, 8.0]).min_col_width(110.0).show(ui, |ui| {
                        ui.label("터미널 색");
                        let current = theme::Palette::from_key(&self.settings.palette);
                        egui::ComboBox::from_id_salt("terminal_palette")
                            .selected_text(current.label())
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for pal in theme::Palette::ALL {
                                    if ui.selectable_label(pal == current, pal.label()).clicked() {
                                        self.settings.palette = pal.key().to_string();
                                        theme::set_palette(pal);
                                        changed = true;
                                    }
                                }
                            });
                        ui.end_row();
                        ui.label("스크롤백 줄 수");
                        changed |= ui
                            .add(egui::DragValue::new(&mut self.settings.scrollback).range(SCROLLBACK_MIN..=360_000_000).speed(100.0))
                            .on_hover_text("바꾼 값은 새로 여는 탭부터 적용됩니다")
                            .changed();
                        ui.end_row();
                        ui.label("로컬 터미널 셸");
                        egui::ComboBox::from_id_salt("default_shell")
                            .selected_text(self.settings.local_shell.label())
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for sh in LocalShell::ALL {
                                    changed |= ui.selectable_value(&mut self.settings.local_shell, sh, sh.label()).changed();
                                }
                            });
                        ui.end_row();
                    });
                    changed |= ui.checkbox(&mut self.settings.paste_right_click, "오른쪽 클릭으로 붙여넣기").changed();
                    changed |= ui.checkbox(&mut self.settings.copy_on_select, "선택한 텍스트 자동 복사").changed();
                    changed |= ui.checkbox(&mut self.settings.backspace_ctrl_h, "Backspace 키로 ^H 보내기").changed();

                    ui.separator();
                    section(ui, "붙여넣기");
                    egui::Grid::new("settings_paste").num_columns(2).spacing([16.0, 8.0]).min_col_width(110.0).show(ui, |ui| {
                        ui.label("붙여넣기 지연");
                        egui::ComboBox::from_id_salt("paste_delay")
                            .selected_text(paste_delay_label(self.settings.paste_delay_ms))
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                // Auto first, then the choices the original
                                // offers, each with its own place in the list.
                                changed |= ui
                                    .selectable_value(&mut self.settings.paste_delay_ms, PASTE_DELAY_AUTO_ITEM, paste_delay_label(PASTE_DELAY_AUTO_ITEM))
                                    .changed();
                                for ms in PASTE_DELAY_CHOICES.iter() {
                                    let item = ms + PASTE_DELAY_ITEM_OFFSET;
                                    changed |= ui.selectable_value(&mut self.settings.paste_delay_ms, item, paste_delay_label(item)).changed();
                                }
                            });
                        ui.end_row();
                    });
                    ui.label(
                        RichText::new("Auto 또는 지연 없음이면 붙여넣은 내용을 한 번에 보냅니다. 느린 서버에는 한 줄씩 기다리는 값을 고르세요.")
                            .size(11.5)
                            .color(theme::DIM()),
                    );

                    ui.separator();
                    section(ui, "시작과 파일 목록");
                    changed |= ui.checkbox(&mut self.settings.terminal_on_start, "시작할 때 로컬 터미널 열기").changed();
                    changed |= ui
                        .checkbox(&mut self.settings.check_updates, "시작할 때 새 버전 확인")
                        .on_hover_text("GitHub에서 새 릴리스가 있는지 확인합니다")
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.settings.auto_reconnect, "끊긴 SSH 연결 자동으로 다시 연결")
                        .on_hover_text("연결이 끊기면 5초 뒤 다시 연결합니다 (최대 3번). 직접 exit로 끝낸 세션은 다시 연결하지 않습니다")
                        .changed();
                    changed |= ui.checkbox(&mut self.settings.follow_folder, "파일 목록이 터미널 폴더를 따라가기").changed();

                    ui.separator();
                    section(ui, "다중 실행과 기록");
                    changed |= ui
                        .checkbox(&mut self.settings.multi_execution, "다중 실행 모드 (모든 터미널에 입력)")
                        .on_hover_text("입력한 내용이 열려 있는 모든 터미널로 보내집니다")
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.settings.logging, "터미널 내용을 파일로 저장")
                        .on_hover_text("각 터미널의 화면 내용을 텍스트 파일에 남깁니다")
                        .changed();

                    ui.separator();
                    section(ui, "저장된 비밀번호");
                    saved_passwords_list(ui);
                    });
                });
            if light != self.settings.light_theme {
                self.set_theme(ctx, light);
            }
            if changed {
                self.settings.save();
            }
            // A new font has to be set up again, otherwise the terminal keeps
            // drawing with the old one until the program is started again.
            if self.font_changed {
                setup_fonts(ctx, &self.settings.font_name);
                self.font_changed = false;
            }
            self.settings_open = open;
        }
    }
}
