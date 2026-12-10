//! Command snippets: saved commands that are sent to the terminal with one click.
//!
//! The list lives in `snippets.json` in the config folder. `SnippetsWindow`
//! edits the list and saves it itself; the caller only receives the bytes
//! that should be sent to a terminal.

/// One saved command.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Snippet {
    pub name: String,
    /// Text sent to the terminal. Multiple lines allowed (sent as typed lines).
    pub text: String,
    /// Press Enter after the text (append "\r").
    #[serde(default = "yes")]
    pub enter: bool,
}

fn yes() -> bool {
    true
}

const FILE_NAME: &str = "snippets.json";

/// Reads the saved list. A missing or broken file gives an empty list.
pub fn load() -> Vec<Snippet> {
    let path = crate::sessions::config_dir().join(FILE_NAME);
    std::fs::read_to_string(path).map(|s| parse(&s)).unwrap_or_default()
}

/// Turns the JSON text into the list; anything that does not parse gives an empty list.
fn parse(json: &str) -> Vec<Snippet> {
    serde_json::from_str(json).unwrap_or_default()
}

/// Writes the list as pretty JSON. The text goes to a `.tmp` file first and
/// then replaces the saved file, so a failed write never leaves a half-written file.
pub fn save(list: &[Snippet]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(list)
        .map_err(|e| format!("명령 모음을 변환하지 못했습니다: {e}"))?;
    let dir = crate::sessions::config_dir();
    let path = dir.join(FILE_NAME);
    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    std::fs::write(&tmp, json).map_err(|e| format!("명령 모음을 저장하지 못했습니다: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("명령 모음 파일을 바꾸지 못했습니다: {e}"))
}

/// The bytes sent to the terminal for a snippet.
pub(crate) fn to_bytes(s: &Snippet) -> Vec<u8> {
    encode(&s.text, s.enter)
}

/// Line breaks become the carriage return a terminal gets when a line is typed,
/// and a carriage return is added at the end when `enter` is on.
fn encode(text: &str, enter: bool) -> Vec<u8> {
    let mut body = text.replace("\r\n", "\r").replace('\n', "\r");
    if enter && !body.ends_with('\r') {
        body.push('\r');
    }
    body.into_bytes()
}

/// What the user asked the terminal to do with a snippet.
pub enum SnippetAction {
    /// Send to the terminal in front.
    Send(Vec<u8>),
    /// Send to every open terminal.
    SendToAll(Vec<u8>),
}

/// The snippets window. `open` decides whether it is drawn.
#[derive(Default)]
pub struct SnippetsWindow {
    pub open: bool,
    edit: Editor,
}

/// Edit state of the window: which snippet is shown and what is typed in it.
#[derive(Default)]
struct Editor {
    /// Index into the list of the snippet being edited.
    selected: Option<usize>,
    /// A new snippet is being typed in and is not in the list yet.
    drafting: bool,
    name: String,
    text: String,
    enter: bool,
    /// Message shown in red under the fields.
    error: Option<String>,
}

impl SnippetsWindow {
    /// Draws the window when open. `list` is the saved list; the window edits it and
    /// calls `save()` itself on changes. Returns an action when the user clicks a send button.
    pub fn show(&mut self, ctx: &egui::Context, list: &mut Vec<Snippet>) -> Option<SnippetAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        egui::Window::new("명령 모음")
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .open(&mut self.open)
            .show(ctx, |ui| {
                action = self.edit.ui(ui, list);
            });
        action
    }
}

impl Editor {
    fn ui(&mut self, ui: &mut egui::Ui, list: &mut Vec<Snippet>) -> Option<SnippetAction> {
        let mut action = None;
        if list.is_empty() {
            ui.label("자주 쓰는 명령을 저장해 두고 클릭 한 번으로 터미널에 보냅니다.");
            ui.separator();
        }
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(160.0);
                if ui.button("+ 새 명령").clicked() {
                    self.start_new();
                }
                ui.separator();
                let mut clicked = None;
                egui::ScrollArea::vertical()
                    .id_salt("snippet_names")
                    .max_height(300.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, s) in list.iter().enumerate() {
                            let label = if s.name.trim().is_empty() {
                                "(이름 없음)"
                            } else {
                                s.name.as_str()
                            };
                            if ui.selectable_label(self.selected == Some(i), label).clicked() {
                                clicked = Some(i);
                            }
                        }
                    });
                if let Some(i) = clicked {
                    self.select(i, &list[i]);
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                action = self.editor(ui, list);
            });
        });
        action
    }

    /// The fields of the snippet being edited, and its buttons.
    fn editor(&mut self, ui: &mut egui::Ui, list: &mut Vec<Snippet>) -> Option<SnippetAction> {
        let mut action = None;
        if self.selected.is_none() && !self.drafting {
            ui.label("왼쪽에서 명령을 고르거나 + 새 명령을 누르세요.");
            return None;
        }
        ui.label("이름");
        ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
        ui.label("명령");
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .font(egui::TextStyle::Monospace)
                .desired_rows(6)
                .desired_width(f32::INFINITY),
        );
        ui.checkbox(&mut self.enter, "끝에 Enter 보내기");
        ui.horizontal(|ui| {
            if ui.button("저장").clicked() {
                self.commit(list);
            }
            if ui.add_enabled(self.selected.is_some(), egui::Button::new("삭제")).clicked() {
                self.remove(list);
            }
        });
        if let Some(err) = &self.error {
            ui.colored_label(egui::Color32::from_rgb(0xe0, 0x50, 0x50), err);
        }
        ui.separator();
        // The buttons send what is in the fields now, saved or not.
        let ready = !self.text.trim().is_empty();
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new("터미널로 보내기")).clicked() {
                action = Some(SnippetAction::Send(encode(&self.text, self.enter)));
            }
            if ui.add_enabled(ready, egui::Button::new("모든 터미널로 보내기")).clicked() {
                action = Some(SnippetAction::SendToAll(encode(&self.text, self.enter)));
            }
        });
        action
    }

    /// Saves the fields: a new snippet is appended, a selected one is replaced.
    fn commit(&mut self, list: &mut Vec<Snippet>) {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.error = Some("이름을 입력하세요".to_string());
            return;
        }
        let snippet = Snippet { name: name.clone(), text: self.text.clone(), enter: self.enter };
        match self.selected.filter(|&i| i < list.len()) {
            Some(i) => list[i] = snippet,
            None => {
                list.push(snippet);
                self.selected = Some(list.len() - 1);
                self.drafting = false;
            }
        }
        self.name = name;
        self.error = save(list).err();
    }

    /// Deletes the selected snippet from the list and saves the list.
    fn remove(&mut self, list: &mut Vec<Snippet>) {
        let Some(i) = self.selected.filter(|&i| i < list.len()) else {
            return;
        };
        list.remove(i);
        self.clear();
        self.error = save(list).err();
    }

    fn start_new(&mut self) {
        self.clear();
        self.drafting = true;
        self.enter = true;
    }

    fn select(&mut self, i: usize, s: &Snippet) {
        self.selected = Some(i);
        self.drafting = false;
        self.name = s.name.clone();
        self.text = s.text.clone();
        self.enter = s.enter;
        self.error = None;
    }

    fn clear(&mut self) {
        self.selected = None;
        self.drafting = false;
        self.name.clear();
        self.text.clear();
        self.enter = true;
        self.error = None;
    }
}

/// A compact menu for the toolbar or terminal menu: one button per snippet.
/// Returns the bytes of the snippet whose button was clicked.
pub fn menu_items(ui: &mut egui::Ui, list: &[Snippet]) -> Option<Vec<u8>> {
    if list.is_empty() {
        ui.label("저장된 명령이 없습니다.");
        return None;
    }
    let mut out = None;
    for s in list {
        let label = if s.name.trim().is_empty() { "(이름 없음)" } else { s.name.as_str() };
        let mut resp = ui.button(label);
        if !s.text.trim().is_empty() {
            resp = resp.on_hover_text(s.text.as_str());
        }
        if resp.clicked() {
            out = Some(to_bytes(s));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snip(text: &str, enter: bool) -> Snippet {
        Snippet { name: "test".to_string(), text: text.to_string(), enter }
    }

    #[test]
    fn to_bytes_adds_enter() {
        assert_eq!(to_bytes(&snip("ls -l", true)), b"ls -l\r".to_vec());
    }

    #[test]
    fn to_bytes_without_enter_sends_text_only() {
        assert_eq!(to_bytes(&snip("ls -l", false)), b"ls -l".to_vec());
    }

    #[test]
    fn to_bytes_turns_line_breaks_into_carriage_returns() {
        assert_eq!(to_bytes(&snip("a\nb", true)), b"a\rb\r".to_vec());
    }

    #[test]
    fn to_bytes_does_not_double_a_crlf_or_trailing_enter() {
        assert_eq!(to_bytes(&snip("a\r\nb\n", true)), b"a\rb\r".to_vec());
    }

    #[test]
    fn to_bytes_keeps_a_text_that_already_ends_with_cr() {
        assert_eq!(to_bytes(&snip("ls\r", true)), b"ls\r".to_vec());
    }

    #[test]
    fn serde_round_trip_keeps_every_field() {
        let list = vec![
            snip("ls -l", true),
            Snippet { name: "two".to_string(), text: "a\nb".to_string(), enter: false },
        ];
        let json = serde_json::to_string_pretty(&list).unwrap();
        let back: Vec<Snippet> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, list);
    }

    #[test]
    fn missing_enter_key_reads_as_true() {
        let s: Snippet = serde_json::from_str(r#"{"name":"a","text":"b"}"#).unwrap();
        assert!(s.enter);
    }

    #[test]
    fn broken_json_gives_an_empty_list() {
        assert!(parse("{ not json").is_empty());
    }
}
