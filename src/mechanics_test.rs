//! The spec sheet measured against the running program.
//!
//! `mechanics.json` is the machine-readable form of `MECHANICS.md`: every
//! value the rebuild takes from the original, with the place it was read from,
//! or the note that it is our own decision. Until now the sheet was only
//! written, never checked. This module closes that gap: it reads the sheet
//! and compares it with what the program actually does, so a value that
//! drifts away from the code is caught by the test suite instead of by a
//! reader with a magnifying glass.

use serde_json::Value;

use crate::app::{Settings, SETTINGS_KEY_SPLIT_MODE};
use crate::split::SplitMode;
use crate::theme;

/// The sheet itself. It is compiled into the test, so the test does not depend
/// on the working directory and never touches the user's own settings file.
const SHEET: &str = include_str!("../mechanics.json");

/// One entry of the sheet.
struct Entry {
    name: String,
    group: String,
    value: Value,
    source: Option<String>,
    estimated: bool,
}

/// Every entry of the sheet.
fn entries() -> Vec<Entry> {
    let sheet: Value = serde_json::from_str(SHEET).expect("the sheet is valid JSON");
    let values = sheet["values"].as_array().expect("the sheet has a values array");
    values
        .iter()
        .map(|v| Entry {
            name: v["name"].as_str().unwrap_or_default().to_string(),
            group: v["group"].as_str().unwrap_or_default().to_string(),
            value: v["value"].clone(),
            source: v["source"].as_str().map(str::to_string),
            estimated: v["estimated"].as_bool().unwrap_or(false),
        })
        .collect()
}

/// The entry with the given name.
fn entry(name: &str) -> Entry {
    entries()
        .into_iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("the sheet has no entry named \"{name}\""))
}

/// The text of an entry, when it holds one.
fn text(name: &str) -> String {
    entry(name)
        .value
        .as_str()
        .unwrap_or_else(|| panic!("the entry \"{name}\" does not hold a text"))
        .to_string()
}

/// Where an entry says its value comes from.
fn source(name: &str) -> String {
    entry(name).source.unwrap_or_default()
}

// ---------- the shape of the sheet ----------

#[test]
fn the_sheet_has_the_shape_the_checker_expects() {
    let sheet: Value = serde_json::from_str(SHEET).expect("the sheet is valid JSON");
    let object = sheet.as_object().expect("the sheet is an object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, vec!["values", "version"], "the sheet has other keys");
    assert_eq!(sheet["version"].as_u64(), Some(1), "the sheet keeps version 1");
    assert!(sheet["values"].is_array(), "the sheet has a values array");
}

#[test]
fn every_entry_of_the_sheet_says_what_it_is_and_where_it_comes_from() {
    let mut problems = Vec::new();
    for e in entries() {
        if e.name.is_empty() {
            problems.push("an entry has no name".to_string());
        }
        if e.group.is_empty() {
            problems.push(format!("\"{}\" has no group", e.name));
        }
        let has_value = e.value.is_number() || e.value.is_string() || e.value.is_boolean();
        if !has_value {
            problems.push(format!("\"{}\" has a value that is not a number, a text or true/false", e.name));
        }
        let has_source = e.source.as_ref().is_some_and(|s| !s.trim().is_empty());
        if !has_source && !e.estimated {
            problems.push(format!("\"{}\" has neither a source nor \"estimated\": true", e.name));
        }
    }
    assert!(problems.is_empty(), "the sheet has entries without a source: {problems:?}");
}

// ---------- the split screen, measured against the code ----------

#[test]
fn the_captions_of_the_original_are_the_ones_the_code_uses() {
    let sheet = text("terminal layout modes");
    for mode in SplitMode::ALL {
        let caption = mode.original_label();
        assert!(
            sheet.contains(caption),
            "the sheet does not hold the caption \"{caption}\" of {mode:?}"
        );
    }
}

#[test]
fn the_number_of_terminals_of_a_mode_is_the_one_its_caption_says() {
    // The captions of the original say how many terminals a mode shows:
    // "Single terminal mode", "2 terminals mode ...", "4 terminals mode".
    for mode in SplitMode::ALL {
        let caption = mode.original_label();
        let said = match caption.split_whitespace().next() {
            Some("Single") => 1,
            Some(n) => n.parse::<usize>().unwrap_or_else(|_| {
                panic!("the caption \"{caption}\" does not say how many terminals it shows")
            }),
            None => panic!("the caption of {mode:?} is empty"),
        };
        assert_eq!(
            mode.pane_count(),
            said,
            "the caption \"{caption}\" says {said} terminals, the code shows {}",
            mode.pane_count()
        );
    }
}

#[test]
fn the_numbers_of_the_modes_are_the_ones_the_sheet_keeps() {
    // The sheet says: "0 = one terminal, 1 = vertical split, 2 = horizontal
    // split, 3 = four terminals".
    let sheet = text("split mode numbers in the rebuild");
    for (mode, said) in [
        (SplitMode::Single, "0 = one terminal"),
        (SplitMode::VerticalSplit, "1 = vertical split"),
        (SplitMode::HorizontalSplit, "2 = horizontal split"),
        (SplitMode::Four, "3 = four terminals"),
    ] {
        assert!(
            sheet.contains(said),
            "the sheet does not say \"{said}\" for {mode:?}"
        );
        let number = mode.to_number();
        assert_eq!(
            number,
            said.split(" = ").next().unwrap().parse::<u32>().unwrap(),
            "the code numbers {mode:?} as {number}, the sheet says \"{said}\""
        );
    }
}

#[test]
fn a_mode_survives_the_number_the_sheet_gives_it() {
    for mode in SplitMode::ALL {
        assert_eq!(
            SplitMode::from_number(mode.to_number()),
            mode,
            "{mode:?} does not come back from its own number"
        );
    }
}

#[test]
fn a_number_that_is_not_one_of_the_four_gives_a_single_terminal() {
    for n in [4u32, 9, 99, u32::MAX] {
        assert_eq!(
            SplitMode::from_number(n),
            SplitMode::Single,
            "the number {n} should not give a layout the program cannot draw"
        );
    }
}

#[test]
fn the_settings_key_of_the_split_mode_is_the_one_the_sheet_names() {
    let sheet = text("split mode setting key in the rebuild");
    assert_eq!(
        sheet, SETTINGS_KEY_SPLIT_MODE,
        "the sheet names another key than the one the program reads and writes"
    );
}

#[test]
fn the_settings_file_gives_the_mode_back_under_that_key() {
    // The whole chain: a mode is written into the settings under the key, and
    // reading the settings back gives the same mode.
    for mode in SplitMode::ALL {
        let mut settings = Settings::default();
        settings.split_mode = mode;
        let file = settings.to_value();
        assert_eq!(
            file[SETTINGS_KEY_SPLIT_MODE].as_u64(),
            Some(mode.to_number() as u64),
            "the mode {mode:?} is not written under the key \"{SETTINGS_KEY_SPLIT_MODE}\""
        );
        let back = Settings::from_value(&file);
        assert_eq!(back.split_mode, mode, "the mode {mode:?} does not come back");
    }
}

#[test]
fn the_theme_is_saved_as_dark_or_light_and_dark_is_the_default() {
    use crate::app::SETTINGS_KEY_THEME;
    assert_eq!(SETTINGS_KEY_THEME, "theme");
    assert!(!Settings::default().light_theme, "the program starts dark");
    for light in [false, true] {
        let mut s = Settings::default();
        s.light_theme = light;
        let file = s.to_value();
        assert_eq!(file[SETTINGS_KEY_THEME].as_str(), Some(if light { "light" } else { "dark" }));
        assert_eq!(Settings::from_value(&file).light_theme, light, "the theme does not come back");
    }
    // A value the program does not know keeps the dark theme.
    for value in [serde_json::json!("blue"), serde_json::json!(1), serde_json::json!(null)] {
        let file = serde_json::json!({ SETTINGS_KEY_THEME: value });
        assert!(!Settings::from_value(&file).light_theme);
    }
}

#[test]
fn the_theme_switch_changes_the_frame_colours_but_not_the_terminal() {
    use crate::theme;
    // The palette test switches the terminal colours; hold the lock so the
    // terminal background cannot change between the two reads below.
    let _palette = theme::PALETTE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dark_bg = theme::BG();
    let term = theme::TERM_BG();
    theme::set_light(true);
    let (light_bg, light_text) = (theme::BG(), theme::TEXT());
    theme::set_light(false);
    assert_ne!(dark_bg, light_bg, "the window background must change");
    assert!(light_text.r() < 0x60, "the light theme draws dark text");
    assert_eq!(theme::TERM_BG(), term, "the terminal keeps its own colours");
    assert_eq!(theme::BG(), dark_bg, "switching back gives the dark colours again");
}

#[test]
fn every_launch_starts_with_one_terminal_whatever_the_file_says() {
    // A split chosen last time is still written in the file, but the program
    // opens with one terminal; the other settings come through unchanged.
    for mode in SplitMode::ALL {
        let mut saved = Settings::default();
        saved.split_mode = mode;
        saved.font_pt = 14.0;
        let start = Settings::from_value(&saved.to_value()).at_start();
        assert_eq!(start.split_mode, SplitMode::Single, "{mode:?} was kept at start");
        assert_eq!(start.font_pt, 14.0, "the other settings must not change");
    }
}

#[test]
fn a_damaged_settings_file_leaves_a_single_terminal() {
    for value in [serde_json::json!(7), serde_json::json!("four"), serde_json::json!(null)] {
        let file = serde_json::json!({ SETTINGS_KEY_SPLIT_MODE: value });
        let settings = Settings::from_value(&file);
        assert_eq!(
            settings.split_mode,
            SplitMode::Single,
            "a settings file that cannot be read must not change the layout"
        );
    }
}

#[test]
fn the_divider_is_the_width_the_sheet_says() {
    // The sheet says how wide the divider is, for example "a 6 px bar ...".
    let sheet = text("split divider in the rebuild");
    let words: Vec<&str> = sheet.split_whitespace().collect();
    let said = words
        .windows(2)
        .find_map(|w| {
            let number = w[0]
                .trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
                .parse::<f32>()
                .ok()?;
            if w[1] == "px" {
                Some(number)
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("the sheet does not say how wide the divider is: {sheet}"));
    assert_eq!(
        crate::split::SPLITTER_PX,
        said,
        "the sheet says a divider of {said} px, the code draws one of {} px",
        crate::split::SPLITTER_PX
    );
}

#[test]
fn the_divider_bars_are_the_ones_the_sheet_describes() {
    // The sheet says: "one bar in the two-terminal modes, one in each
    // direction in the 2x2 grid".
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 80.0));
    for (mode, said) in [
        (SplitMode::Single, 0),
        (SplitMode::VerticalSplit, 1),
        (SplitMode::HorizontalSplit, 1),
        (SplitMode::Four, 2),
    ] {
        let bars = crate::split::divider_rects(mode, area, crate::split::SPLITTER_PX);
        assert_eq!(
            bars.len(),
            said,
            "the code draws {} bars for {mode:?}, the sheet describes {said}",
            bars.len()
        );
    }
}

/// The area the rectangles cover, counted once even where two of them cross.
///
/// In the four-terminal mode the two bars cross in the middle, so the area of
/// the bars cannot simply be added up.
fn union_area(rects: &[egui::Rect]) -> f32 {
    let mut xs: Vec<f32> = rects.iter().flat_map(|r| [r.min.x, r.max.x]).collect();
    let mut ys: Vec<f32> = rects.iter().flat_map(|r| [r.min.y, r.max.y]).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    xs.dedup();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup();
    let mut area = 0.0;
    for xi in 0..xs.len().saturating_sub(1) {
        for yi in 0..ys.len().saturating_sub(1) {
            let cell = egui::Rect::from_min_max(
                egui::pos2(xs[xi], ys[yi]),
                egui::pos2(xs[xi + 1], ys[yi + 1]),
            );
            let covered = rects.iter().any(|r| {
                let hit = r.intersect(cell);
                hit.width() > 0.0 && hit.height() > 0.0
            });
            if covered {
                area += cell.width() * cell.height();
            }
        }
    }
    area
}

#[test]
fn the_panes_and_the_divider_fill_the_whole_area() {
    // The sheet says the bar is "taken out of the area, so the panes and the
    // bar still fill it".
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 80.0));
    for mode in SplitMode::ALL {
        let panes = crate::split::pane_rects_with_divider(mode, area, crate::split::SPLITTER_PX);
        let bars = crate::split::divider_rects(mode, area, crate::split::SPLITTER_PX);
        let covered = union_area(&[panes, bars].concat());
        assert!(
            (covered - area.width() * area.height()).abs() < 0.01,
            "the panes and the bars of {mode:?} cover {covered} of {}",
            area.width() * area.height()
        );
    }
}

#[test]
fn the_cursor_of_a_pane_without_the_focus_is_hollow() {
    // The sheet says: "the pane with the focus; the other panes are drawn
    // with a hollow cursor".
    assert!(
        crate::term::cursor_is_hollow(false),
        "the cursor of a pane that is not being typed in has to be hollow"
    );
    assert!(
        !crate::term::cursor_is_hollow(true),
        "the cursor of the pane being typed in has to be a solid block"
    );
}

#[test]
fn the_border_of_the_focused_pane_is_the_colour_the_sheet_says() {
    // The sheet says: "1 px border in #ff8300 around the pane that has the
    // keyboard focus".
    let sheet = text("focused split pane border");
    assert!(
        sheet.contains("#ff8300"),
        "the sheet does not name the colour of the border: {sheet}"
    );
    assert_eq!(
        theme::ACCENT,
        egui::Color32::from_rgb(0xff, 0x83, 0x00),
        "the border is not drawn in the colour the sheet names"
    );
}

// ---------- the multi-execution mode, measured against the code ----------

#[test]
fn the_multi_execution_sentence_of_the_original_is_the_one_the_code_uses() {
    // The sheet names the original's own sentence, and the code keeps it, so
    // the two cannot drift apart.
    let sheet = source("multi execution mode");
    assert!(
        sheet.contains(crate::multiexec::ORIGINAL_HINT),
        "the sheet does not hold the sentence the code keeps"
    );
    assert!(crate::multiexec::ORIGINAL_HINT.contains("Ctrl+Shift+Insert"));
}

#[test]
fn the_exit_item_of_the_original_is_the_one_the_code_uses() {
    let sheet = source("multi execution exit item");
    assert!(
        sheet.contains(crate::multiexec::ORIGINAL_EXIT_CAPTION),
        "the sheet does not hold the caption the code keeps"
    );
}

#[test]
fn the_banner_of_the_rebuild_is_the_one_the_sheet_names() {
    let sheet = text("multi execution banner text");
    assert_eq!(
        sheet,
        crate::multiexec::HINT,
        "the sheet names another text than the one the program draws"
    );
}

#[test]
fn the_sign_of_a_pane_is_the_one_the_sheet_names() {
    let sheet = text("multi execution sign text");
    assert_eq!(sheet, crate::multiexec::BADGE);
    // The number behind the sign is the number of terminals that receive
    // what is typed.
    assert_eq!(crate::multiexec::badge(true, 3).as_deref(), Some("⇉ 3"));
}

#[test]
fn the_sheet_and_the_code_send_the_typing_the_same_way() {
    // The sheet says a keystroke with the mode on goes to every open terminal.
    let sheet = text("a typed keystroke with multi-execution on goes to");
    assert!(sheet.contains("every open terminal"), "the sheet says: {sheet}");
    let route = crate::routing::input_targets(
        1,
        &[0, 1, 2],
        crate::routing::Input {
            multi_exec: true,
            ..Default::default()
        },
    );
    assert_eq!(route.targets, vec![0, 1, 2], "the code sends it elsewhere");
}

#[test]
fn the_sheet_and_the_code_send_a_plain_paste_the_same_way() {
    // The sheet says a plain paste stays in the terminal in front, even while
    // the mode is on.
    let sheet = text("a plain paste with multi-execution on goes to");
    assert!(sheet.contains("terminal in front"), "the sheet says: {sheet}");
    let route = crate::routing::input_targets(
        1,
        &[0, 1, 2],
        crate::routing::Input {
            multi_exec: true,
            pasted: true,
            ..Default::default()
        },
    );
    assert_eq!(route.targets, vec![1], "the code sends it elsewhere");
}

#[test]
fn the_sheet_and_the_code_send_a_mouse_report_the_same_way() {
    let sheet = text("a mouse report goes to");
    assert!(sheet.contains("under the mouse"), "the sheet says: {sheet}");
    let route = crate::routing::mouse_targets(2);
    assert_eq!(route.targets, vec![2], "the code sends it elsewhere");
}

#[test]
fn the_terminal_in_front_always_gets_the_bytes_the_sheet_says() {
    let sheet = text("the terminal in front gets the bytes");
    assert!(sheet.contains("always"), "the sheet says: {sheet}");
    let route = crate::routing::input_targets(
        1,
        &[0, 1, 2],
        crate::routing::Input {
            multi_exec: true,
            ..Default::default()
        },
    );
    let d = crate::routing::delivery(1, &route);
    assert_eq!(d.here, 1, "the terminal in front is not the one that gets the bytes");
    assert!(!d.others.contains(&d.here), "it gets the bytes twice");
}

#[test]
fn the_folder_rules_of_the_sheet_are_the_ones_the_code_uses() {
    // The separator between the levels of a folder path, as the sheet names it.
    let sep = text("session folder separator");
    assert_eq!(sep, crate::sessions::FOLDER_SEP.to_string(), "the sheet names another separator");
    // The longest folder name, as the sheet gives it.
    let max = entry("folder name max length")
        .value
        .as_u64()
        .expect("the sheet gives the longest folder name as a number");
    assert_eq!(max, crate::sessions::FOLDER_NAME_MAX as u64, "the sheet names another longest folder name");
}
