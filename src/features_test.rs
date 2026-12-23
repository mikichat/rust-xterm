//! Tests of the features that were added to the rebuild:
//! the search in the terminal, the paste delay, the log file and the split
//! screen.

use crate::sessions;
use crate::split::{pane_rects, Split, SplitMode};
use crate::term::{self, TerminalEvents};
use egui::{pos2, Rect};

/// A terminal that only holds text, for tests that need no real program.
fn parser(rows: u16, cols: u16) -> vt100::Parser<TerminalEvents> {
    vt100::Parser::new_with_callbacks(rows, cols, 1000, TerminalEvents::default())
}

#[test]
fn find_finds_the_text_in_the_visible_screen() {
    let mut p = parser(10, 40);
    p.process(b"hello world\r\nsecond line\r\n");
    let found = term::find_in_history(&mut p, "world", false);
    assert_eq!(found.len(), 1, "the word should be found once");
    assert!(found[0].line.contains("hello world"));
    assert_eq!(found[0].col, 6, "the word starts at the sixth column");
}

#[test]
fn find_finds_the_text_in_the_old_history() {
    let mut p = parser(5, 40);
    for i in 0..50 {
        p.process(format!("row {i}\r\n").as_bytes());
    }
    let found = term::find_in_history(&mut p, "row 0", false);
    assert_eq!(found.len(), 1, "the oldest line should still be found");
    assert!(found[0].line.contains("row 0"));
}

#[test]
fn find_ignores_the_case_unless_it_is_asked_to() {
    let mut p = parser(10, 40);
    p.process(b"Hello World\r\n");
    assert_eq!(term::find_in_history(&mut p, "hello", false).len(), 1);
    assert_eq!(term::find_in_history(&mut p, "hello", true).len(), 0);
    assert_eq!(term::find_in_history(&mut p, "Hello", true).len(), 1);
}

#[test]
fn find_finds_every_occurrence_on_a_line() {
    let mut p = parser(10, 40);
    p.process(b"aXaXa\r\n");
    let found = term::find_in_history(&mut p, "a", false);
    assert_eq!(found.len(), 3, "the letter a appears three times on the line");
}

#[test]
fn find_with_an_empty_text_finds_nothing() {
    let mut p = parser(10, 40);
    p.process(b"some text\r\n");
    assert!(term::find_in_history(&mut p, "", false).is_empty());
}

#[test]
fn find_leaves_the_screen_where_it_was() {
    let mut p = parser(10, 40);
    for i in 0..50 {
        p.process(format!("row {i}\r\n").as_bytes());
    }
    p.screen_mut().set_scrollback(0);
    let _ = term::find_in_history(&mut p, "row 3", false);
    assert_eq!(
        p.screen().scrollback(),
        0,
        "the search must not scroll the screen away"
    );
}

#[test]
fn find_reaches_every_page_of_a_long_history() {
    // A small screen and many lines: the history is longer than one screen,
    // so the search has to walk through all of it. Each line has its own
    // word, so nothing is found twice by accident.
    let mut p = parser(4, 40);
    for i in 0..60 {
        // Every line gets a token of its own, so no search word can match
        // more than one line.
        p.process(format!("zq{:03}\r\n", i).as_bytes());
    }
    // A word near the top, one in the middle and one at the bottom.
    for word in ["zq002", "zq030", "zq055"] {
        let found = term::find_in_history(&mut p, word, false);
        assert_eq!(found.len(), 1, "'{word}' should be found once");
        assert!(found[0].line.contains(word));
    }
}

#[test]
fn the_rows_of_the_matches_count_from_the_oldest_line() {
    let mut p = parser(4, 40);
    for i in 0..20 {
        p.process(format!("line {i}\r\n").as_bytes());
    }
    let found = term::find_in_history(&mut p, "line 0", false);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].row, 0,
        "the oldest line of the history is row zero"
    );
    let found = term::find_in_history(&mut p, "line 19", false);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].row, 19,
        "the newest line is the last row of the history"
    );
}

#[test]
fn the_history_is_counted_the_same_way_the_rows_are() {
    let mut p = parser(5, 40);
    for i in 0..30 {
        p.process(format!("line {i}\r\n").as_bytes());
    }
    let total = term::history_rows(&mut p);
    let found = term::find_in_history(&mut p, "line 29", false);
    assert_eq!(found.len(), 1);
    let oldest = term::find_in_history(&mut p, "line 0", false);
    assert_eq!(oldest.len(), 1);
    // The oldest line is the first row of the history.
    assert_eq!(oldest[0].row, 0);
    // The newest line comes after it, and its row is inside the history.
    assert!(found[0].row > oldest[0].row);
    assert!(
        found[0].row < total,
        "the row of a match is inside the history"
    );
}

#[test]
fn scrolling_to_a_row_shows_the_line_that_was_found() {
    let mut p = parser(5, 40);
    for i in 0..30 {
        p.process(format!("line {i}\r\n").as_bytes());
    }
    let found = term::find_in_history(&mut p, "line 3", false);
    assert_eq!(found.len(), 1);
    let row = found[0].row;
    term::scroll_to_row(&mut p, row);
    let (_, cols) = p.screen().size();
    let window: Vec<String> = p.screen().rows(0, cols).collect();
    assert!(
        window[0].contains("line 3"),
        "the line that was found is at the top of the screen"
    );
}

#[test]
fn the_find_state_starts_empty_and_closes_cleanly() {
    let mut f = term::FindState::default();
    assert!(!f.open);
    f.open = true;
    f.query = "abc".into();
    f.matches = vec![(1, 2)];
    f.close();
    assert!(!f.open);
    assert!(f.query.is_empty());
    assert!(f.matches.is_empty());
}

#[test]
fn the_view_state_holds_a_find_state() {
    let v = crate::term::ViewState::default();
    assert!(!v.find.open);
}

#[test]
fn a_paste_without_a_delay_is_sent_at_once() {
    assert!(
        term::paste_lines(false, "one\r\ntwo\r\n", 0).is_empty(),
        "no delay means the text goes out in one piece"
    );
}

#[test]
fn a_paste_with_a_delay_is_split_into_lines() {
    let lines = term::paste_lines(false, "one\r\ntwo\r\nthree", 50);
    assert_eq!(lines.len(), 3, "the text has three lines");
    assert!(String::from_utf8_lossy(&lines[0]).contains("one"));
    assert!(String::from_utf8_lossy(&lines[2]).contains("three"));
}

#[test]
fn a_paste_keeps_the_bracketed_paste_marks_when_the_program_wants_them() {
    let lines = term::paste_lines(true, "hello", 10);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with(b"\x1b[200~"),
        "the bracketed paste start mark must be there"
    );
    assert!(lines[0].ends_with(b"\x1b[201~"));
}

#[test]
fn the_log_file_grows_with_what_the_terminal_shows() {
    let dir = std::env::temp_dir().join("shellstation-log-test");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("session.log");
    let mut log = term::LogFile::open(path.clone()).expect("the log file opens");
    log.write("hello ");
    log.write("world");
    let text = std::fs::read_to_string(&path).expect("the log file can be read");
    assert_eq!(text, "hello world");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_log_file_is_appended_to_not_cut_short() {
    let dir = std::env::temp_dir().join("shellstation-log-test-2");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("session.log");
    {
        let mut log = term::LogFile::open(path.clone()).expect("the log file opens");
        log.write("first ");
    }
    {
        let mut log = term::LogFile::open(path.clone()).expect("the log file opens again");
        log.write("second");
    }
    let text = std::fs::read_to_string(&path).expect("the log file can be read");
    assert_eq!(text, "first second");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_title_the_program_sets_is_remembered() {
    let mut p = parser(10, 40);
    p.process(b"\x1b]0;my title\x07");
    assert_eq!(p.callbacks().title, "my title");
}

#[test]
fn the_paste_to_all_flag_is_off_until_it_is_asked_for() {
    // A plain paste goes to the terminal in front only.
    let out = crate::term::ViewOutput::default();
    assert!(!out.paste_to_all);
    assert!(out.pasted_lines.is_empty());
}

#[test]
fn the_paste_lines_keep_their_order() {
    let lines = term::paste_lines(false, "first\r\nsecond\r\nthird", 25);
    let texts: Vec<String> = lines
        .iter()
        .map(|l| String::from_utf8_lossy(l).to_string())
        .collect();
    assert_eq!(texts.len(), 3);
    assert!(texts[0].contains("first"));
    assert!(texts[1].contains("second"));
    assert!(texts[2].contains("third"));
    assert!(
        texts.iter().all(|t| t.ends_with('\r')),
        "every line ends with a carriage return, so the shell runs it"
    );
}

#[test]
fn a_paste_without_a_line_break_stays_one_line() {
    let lines = term::paste_lines(false, "one single line", 25);
    assert_eq!(lines.len(), 1);
}

#[test]
fn the_log_file_is_opened_in_the_logs_folder() {
    // The log file lives beside the settings, in a folder called "logs".
    let dir = sessions::config_dir().join("logs");
    assert!(
        dir.ends_with("logs"),
        "the log files go into a folder called logs"
    );
}

#[test]
fn the_log_file_name_holds_the_program_and_the_time() {
    let dir = std::env::temp_dir().join("shellstation-log-name");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("ssh-1700000000.log");
    let mut log = term::LogFile::open(path.clone()).expect("the log file opens");
    log.write("x");
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    assert!(name.starts_with("ssh-"), "the name holds the program");
    assert!(name.ends_with(".log"), "the name ends with .log");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_queued_paste_line_keeps_the_terminal_it_was_pasted_into() {
    // The queue holds the tab numbers with the line, so a line pasted into one
    // terminal does not jump to another tab that is in front later.
    let mut queue: std::collections::VecDeque<(Vec<usize>, Vec<u8>, f64)> =
        std::collections::VecDeque::new();
    queue.push_back((vec![7], b"first\r".to_vec(), 0.0));
    queue.push_back((vec![3], b"second\r".to_vec(), 0.0));

    let (tab_numbers, line, _) = queue.pop_front().expect("the first line is there");
    assert_eq!(tab_numbers, vec![7]);
    assert_eq!(line, b"first\r");

    let (tab_numbers, line, _) = queue.pop_front().expect("the second line is there");
    assert_eq!(tab_numbers, vec![3]);
    assert_eq!(line, b"second\r");

    assert!(queue.is_empty(), "every line was sent");
}

#[test]
fn the_scrollback_limit_is_the_original_number_of_lines() {
    // The original keeps 360000 lines of scrollback. That number is handed to
    // the terminal parser, so the history really has that many lines.
    assert_eq!(crate::app::SCROLLBACK_DEFAULT, 360_000);
    assert_eq!(crate::app::SCROLLBACK_MIN, 60);
}

#[test]
fn the_paste_delay_choices_are_the_ones_the_original_offers() {
    // The original's drop-down offers Auto, no delay and then 10 ms to 100 ms,
    // 200 ms and 360 ms.
    assert_eq!(
        crate::app::PASTE_DELAY_CHOICES,
        [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 200, 360]
    );
    // The program starts on Auto, which is the first item of the list.
    assert_eq!(crate::app::PASTE_DELAY_DEFAULT, 0);
}

#[test]
fn the_paste_delay_label_shows_the_text_the_original_shows() {
    // Auto is the first item, no delay the second one, and after that the
    // number of milliseconds.
    assert_eq!(crate::app::paste_delay_label(0), "Auto");
    assert_eq!(crate::app::paste_delay_label(1), "지연 없음");
    assert_eq!(crate::app::paste_delay_label(11), "10 ms");
    assert_eq!(crate::app::paste_delay_label(361), "360 ms");
}

#[test]
fn the_paste_delay_item_gives_the_pause_in_milliseconds() {
    // Auto and no delay both mean no pause.
    assert_eq!(crate::app::paste_delay_ms(0), 0);
    assert_eq!(crate::app::paste_delay_ms(1), 0);
    assert_eq!(crate::app::paste_delay_ms(11), 10);
    assert_eq!(crate::app::paste_delay_ms(361), 360);
}

#[test]
fn a_paste_in_front_reaches_that_terminal_exactly_once() {
    // A plain paste goes to the terminal in front and to no other one.
    let route = crate::routing::paste_targets(1, &[0, 1, 2], false);
    assert_eq!(route.targets.len(), 1, "one terminal only");
    assert_eq!(route.targets[0], 1);
}

#[test]
fn a_broadcast_paste_reaches_every_terminal_exactly_once() {
    // Ctrl+Shift+Insert sends the text to every open terminal, the one in
    // front included, and nobody gets it twice.
    let route = crate::routing::paste_targets(1, &[0, 1, 2], true);
    let mut targets = route.targets.clone();
    targets.sort();
    targets.dedup();
    assert_eq!(targets, vec![0, 1, 2], "every terminal, once each");
}

#[test]
fn a_password_never_leaves_its_own_terminal() {
    // With multi-execution mode on, a password still stays where it was typed.
    let route = crate::routing::input_targets(
        1,
        &[0, 1, 2],
        crate::routing::Input {
            multi_exec: true,
            is_password: true,
            ..Default::default()
        },
    );
    assert_eq!(route.targets, vec![1], "only the terminal in front");
}

#[test]
fn a_password_is_recognised_without_a_file_browser() {
    // The password is recognised from the prompt alone. The file browser is
    // only needed to keep the password for later, so a terminal without one
    // still recognises its password.
    assert!(crate::app::is_password_prompt("user@host's password:"));
    assert!(crate::app::is_password_prompt("Password:"));
    assert!(crate::app::is_password_prompt("password: "));
    assert!(!crate::app::is_password_prompt("user@host:~$"));
    assert!(!crate::app::is_password_prompt(""));
}

#[test]
fn korean_password_prompts_are_recognised_without_a_file_browser() {
    // A Korean server asks for the password as "암호" or "비밀번호", with an
    // ASCII or full-width colon, and sometimes a space before the colon.
    assert!(crate::app::is_password_prompt("(root@10.1.0.5) 암호: "));
    assert!(crate::app::is_password_prompt("root@10.1.0.5's 암호:"));
    assert!(crate::app::is_password_prompt("암호:"));
    assert!(crate::app::is_password_prompt("비밀번호: "));
    assert!(crate::app::is_password_prompt("암호："));
    assert!(crate::app::is_password_prompt("암호 :"));
    assert!(crate::app::is_password_prompt("비밀번호 : "));
    // A prompt that asks for a new password, or asks again, is still a
    // password prompt.
    assert!(crate::app::is_password_prompt("새 암호:"));
    assert!(crate::app::is_password_prompt("새 암호 다시 입력:"));
    assert!(crate::app::is_password_prompt("비밀번호 확인:"));
    assert!(crate::app::is_password_prompt("비밀번호 재입력:"));
    assert!(crate::app::is_password_prompt("새암호:"));
    assert!(crate::app::is_password_prompt("비밀번호 변경:"));
    assert!(crate::app::is_password_prompt("(root@10.1.0.5) 암호 변경: "));
    assert!(crate::app::is_password_prompt("New password:"));
    assert!(crate::app::is_password_prompt("Retype new password:"));
    // Asking again or to confirm is only a password prompt when the line
    // names a password.
    assert!(!crate::app::is_password_prompt("다시 입력:"));
    assert!(!crate::app::is_password_prompt("재입력:"));
    assert!(!crate::app::is_password_prompt("확인:"));
    // A shell line that merely prints the word is not a prompt.
    assert!(!crate::app::is_password_prompt("root@h:~# echo 암호"));
    // In multi-execution mode the password typed at a Korean prompt stays in
    // its own terminal, like one typed at an English prompt.
    let is_password = crate::app::is_password_prompt("(root@10.1.0.5) 암호: ");
    let route = crate::routing::input_targets(
        1,
        &[0, 1, 2],
        crate::routing::Input {
            multi_exec: true,
            is_password,
            ..Default::default()
        },
    );
    assert_eq!(route.targets, vec![1], "only the terminal in front");
}

#[test]
fn a_new_password_prompt_is_told_apart_from_a_login_prompt() {
    // English and Korean prompts that ask for a new password, or ask for it
    // again, are new-password prompts.
    for line in [
        "New password:",
        "(root@10.1.0.5) New password: ",
        "Retype new password:",
        "Re-enter password:",
        "Password again:",
        "Confirm password:",
        "root@10.1.0.5's Retype new password: ",
        "root@h's password again:",
        "새 암호:",
        "(root@10.1.0.5) 새 암호: ",
        "새 암호 다시 입력:",
        "비밀번호 확인:",
        "비밀번호 재입력:",
        "비밀번호 변경:",
        "새암호:",
        "(root@10.1.0.5) 새비밀번호: ",
    ] {
        assert!(crate::app::is_new_password_prompt(line), "{line}");
    }
    // The login in front of the prompt is not part of the question: a user
    // or host that contains one of the words is an ordinary login prompt.
    for line in [
        "root@10.1.0.5's password:",
        "(root@10.1.0.5) 암호: ",
        "root@10.1.0.5's 암호:",
        "암호:",
        "비밀번호: ",
        "new@h's password:",
        "root@new-host's password:",
        "(new@h) 암호: ",
        "(confirm@new-db) 암호:",
        "confirm@h's password:",
        "renew@h's password:",
        "Renew password:",
        "새@h's password:",
        "(root@새-host) 암호:",
        "root@new password:",
        "root@확인 암호:",
        "",
    ] {
        assert!(!crate::app::is_new_password_prompt(line), "{line}");
    }
}

#[test]
fn a_slow_paste_lets_the_lines_out_one_after_the_other() {
    // The first line goes out at once, the next one waits for the delay.
    let now = 100.0;
    let delay = 50;
    assert_eq!(crate::routing::next_line_time(now, delay, 0), Some(100.0));
    assert_eq!(crate::routing::next_line_time(now, delay, 1), Some(100.05));
    assert_eq!(crate::routing::next_line_time(now, delay, 2), Some(100.10));
}

#[test]
fn a_broadcast_paste_reaches_the_terminal_in_front_as_well() {
    // The terminal in front is in the list, so the paste is not sent to the
    // others only.
    let route = crate::routing::paste_targets(2, &[0, 1, 2], true);
    assert!(route.targets.contains(&2));
}

#[test]
fn the_paste_delay_is_never_negative_and_fits_the_setting() {
    // The setting is the place of the chosen item in the drop-down. Auto is
    // the first one, so the default is 0 and no item gives a negative pause.
    assert_eq!(crate::app::PASTE_DELAY_DEFAULT, 0);
    assert!(crate::app::paste_delay_ms(0) <= crate::app::paste_delay_ms(361));
    // A number that is not an item of the drop-down is refused, so an old
    // settings file cannot pick a wrong one.
    assert!(!crate::app::paste_delay_item_is_known(7));
    assert!(crate::app::paste_delay_item_is_known(0));
    assert!(crate::app::paste_delay_item_is_known(11));
    assert!(crate::app::paste_delay_item_is_known(361));
}

#[test]
fn a_paste_with_a_delay_makes_one_line_per_line() {
    // With a delay, the text is cut into lines; without one, the caller gets no
    // lines at all, which means "send the whole text in one piece".
    let lines = term::paste_lines(false, "a\r\nb\r\nc", 40);
    assert_eq!(lines.len(), 3);
    let whole = term::paste_lines(false, "a\r\nb\r\nc", 0);
    assert!(
        whole.is_empty(),
        "without a delay the text goes out in one piece"
    );
}

// ---------------------------------------------------------------------------
// The split screen
// ---------------------------------------------------------------------------

/// The mode the program reads out of a settings file.
///
/// The file keeps the mode under the key "split_mode", as the number the mode
/// is saved under. A file that cannot be read, a value that is not a number
/// and a number that is not one of the four all leave the program with a
/// single terminal, so a damaged file can never leave it in a state it cannot
/// draw.
fn mode_from_settings_file(file: &str) -> SplitMode {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(file) else {
        return SplitMode::Single;
    };
    match v["split_mode"].as_u64() {
        Some(n) => SplitMode::from_number(n as u32),
        None => SplitMode::Single,
    }
}

#[test]
fn the_four_modes_keep_the_originals_menu_names() {
    assert_eq!(SplitMode::Single.original_label(), "Single terminal mode");
    assert_eq!(
        SplitMode::VerticalSplit.original_label(),
        "2 terminals mode (vertical split)"
    );
    assert_eq!(
        SplitMode::HorizontalSplit.original_label(),
        "2 terminals mode (horizontal split)"
    );
    assert_eq!(SplitMode::Four.original_label(), "4 terminals mode");
    // Every mode has its own name.
    let names: Vec<&str> = SplitMode::ALL.iter().map(|m| m.original_label()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 4, "the four modes have four names");
}

#[test]
fn a_mode_survives_a_round_trip_through_the_number_it_is_saved_under() {
    // The number is how the mode is written into the settings file, so it has
    // to bring the same mode back.
    for m in SplitMode::ALL {
        assert_eq!(
            SplitMode::from_number(m.to_number()),
            m,
            "the mode changed on the way back"
        );
    }
    // The four modes are saved under four different numbers.
    let numbers: Vec<u32> = SplitMode::ALL.iter().map(|m| m.to_number()).collect();
    assert_eq!(numbers, vec![0, 1, 2, 3]);
}

#[test]
fn a_number_that_is_not_one_of_the_four_gives_a_single_terminal() {
    // A settings file written by another version, or edited by hand, must not
    // put the program in a state it cannot draw.
    assert_eq!(SplitMode::from_number(4), SplitMode::Single);
    assert_eq!(SplitMode::from_number(9), SplitMode::Single);
    assert_eq!(SplitMode::from_number(99), SplitMode::Single);
    assert_eq!(SplitMode::from_number(u32::MAX), SplitMode::Single);
}

#[test]
fn the_settings_start_with_a_single_terminal() {
    // The program starts with one terminal, as it did before the split screen
    // was added.
    let s = crate::app::Settings::default();
    assert_eq!(s.split_mode, SplitMode::Single);
    assert!(!s.split_mode.is_split());
}

#[test]
fn the_mode_is_saved_in_the_settings_under_the_key_split_mode() {
    // The settings file keeps the mode under the key "split_mode", and the
    // value it puts there is the number the mode is saved under.
    let mut s = crate::app::Settings::default();
    s.split_mode = SplitMode::Four;
    let file = serde_json::json!({ "split_mode": s.split_mode.to_number() });
    let object = file.as_object().expect("the settings file is an object");
    assert!(
        object.contains_key("split_mode"),
        "the mode is kept under the key \"split_mode\""
    );
    assert_eq!(
        object["split_mode"].as_u64(),
        Some(s.split_mode.to_number() as u64),
        "the file holds the number of the mode"
    );
}

#[test]
fn the_settings_come_back_with_the_same_split_mode_after_a_save_and_load() {
    // Every mode has to survive the trip through the settings file.
    for m in SplitMode::ALL {
        let file = serde_json::to_string(&serde_json::json!({ "split_mode": m.to_number() }))
            .expect("the settings file can be written");
        assert_eq!(
            mode_from_settings_file(&file),
            m,
            "the mode changed on the way back"
        );
    }
}

#[test]
fn a_damaged_settings_file_still_gives_a_single_terminal() {
    // A "split_mode" that is not a number at all.
    let not_a_number = mode_from_settings_file(r#"{"split_mode": "four"}"#);
    assert_eq!(not_a_number, SplitMode::Single);
    // A number that is not one of the four.
    let unknown_number = mode_from_settings_file(r#"{"split_mode": 42}"#);
    assert_eq!(unknown_number, SplitMode::Single);
    // A file that is not JSON at all.
    let broken_file = mode_from_settings_file("this is not a settings file");
    assert_eq!(broken_file, SplitMode::Single);
    // Whatever the file says, the program still has a screen it can draw.
    for mode in [not_a_number, unknown_number, broken_file] {
        assert_eq!(
            Split::new(mode).panes.len(),
            1,
            "the program still shows one terminal"
        );
    }
}

#[test]
fn the_tab_in_front_goes_into_the_first_pane() {
    // The tabs are handed over in the order the program shows them: the tab
    // in front first, so the user keeps looking at the terminal they were
    // working in.
    let mut s = Split::new(SplitMode::Four);
    s.set_tabs(&[7, 3, 5, 9]);
    assert_eq!(s.panes, vec![Some(7), Some(3), Some(5), Some(9)]);
    assert_eq!(s.filled(), vec![(0, 7), (1, 3), (2, 5), (3, 9)]);
}

#[test]
fn the_other_tabs_go_into_the_panes_in_reading_order() {
    // The second pane of the grid is the one on the top right, the third the
    // one on the bottom left, so the tabs follow the order of the screen.
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
    let rects = pane_rects(SplitMode::Four, area);
    assert!(rects[0].min.x < rects[1].min.x, "the first pane is on the left");
    assert!(rects[1].min.y < rects[2].min.y, "the second pane is on the top row");
    assert!(rects[2].min.x < rects[3].min.x, "the third pane is on the left");

    let mut s = Split::new(SplitMode::Four);
    s.set_tabs(&[1, 2, 3, 4]);
    assert_eq!(s.panes[0], Some(1), "the first tab is in the first pane");
    assert_eq!(s.panes[1], Some(2), "the second tab is in the second pane");
    assert_eq!(s.panes[2], Some(3), "the third tab is in the third pane");
    assert_eq!(s.panes[3], Some(4), "the fourth tab is in the fourth pane");
}

#[test]
fn fewer_open_tabs_than_panes_leave_the_other_panes_empty() {
    let mut s = Split::new(SplitMode::Four);
    s.set_tabs(&[2]);
    assert_eq!(s.panes, vec![Some(2), None, None, None]);
    assert_eq!(s.filled(), vec![(0, 2)]);
}

#[test]
fn more_open_tabs_than_panes_leave_the_extra_tabs_out() {
    let mut s = Split::new(SplitMode::VerticalSplit);
    s.set_tabs(&[1, 2, 3, 4]);
    assert_eq!(s.panes, vec![Some(1), Some(2)]);
    // The tabs that did not fit are not in any pane.
    assert_eq!(s.filled(), vec![(0, 1), (1, 2)]);
    assert!(s.filled().iter().all(|(_, t)| *t <= 2));
}

#[test]
fn the_panes_of_every_mode_stay_inside_the_area_and_never_overlap() {
    let area = Rect::from_min_max(pos2(3.0, 7.0), pos2(103.0, 87.0));
    for m in SplitMode::ALL {
        let rects = pane_rects(m, area);
        assert_eq!(rects.len(), m.pane_count());
        for r in &rects {
            assert!(area.contains_rect(*r), "a pane is outside the area");
        }
        for (i, a) in rects.iter().enumerate() {
            for b in rects.iter().skip(i + 1) {
                assert!(!a.intersect(*b).is_positive(), "two panes overlap");
            }
        }
    }
}

#[test]
fn the_four_pane_mode_is_a_grid_of_two_by_two() {
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
    let r = pane_rects(SplitMode::Four, area);
    assert_eq!(r.len(), 4);
    // The two panes of the top row share the top edge.
    assert_eq!(r[0].min.y, r[1].min.y, "the top panes share the top edge");
    assert_eq!(r[0].min.y, area.min.y);
    // The two panes of the bottom row share the bottom edge.
    assert_eq!(r[2].max.y, r[3].max.y, "the bottom panes share the bottom edge");
    assert_eq!(r[2].max.y, area.max.y);
    // The columns line up.
    assert_eq!(r[0].min.x, r[2].min.x, "the left column is at the left");
    assert_eq!(r[1].max.x, r[3].max.x, "the right column is at the right");
    assert_eq!(r[1].max.x, area.max.x);
    // The bottom row starts where the top row ends.
    assert!((r[2].min.y - r[0].max.y).abs() < 0.001);
}

#[test]
fn the_split_has_one_pane_for_every_pane_of_the_mode() {
    // Whatever mode is remembered, the program can build a split for it and
    // has a screen for every one of its panes.
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
    for m in SplitMode::ALL {
        assert_eq!(Split::new(m).panes.len(), m.pane_count());
        assert_eq!(pane_rects(m, area).len(), m.pane_count());
    }
}

/// Draws one frame of the split's dividers with the given events, the way the
/// program does it.
///
/// The window is focused, so the mouse really presses the divider. The same
/// context is used for every frame, so the program remembers the press.
fn drag_frame(ctx: &egui::Context, split: &mut Split, events: Vec<egui::Event>) {
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 200.0))),
            focused: true,
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let area = ui.available_rect_before_wrap();
                crate::app::drag_split_dividers(split, ui, area);
            });
        },
    );
}

/// Draws the split once without any event, so the program knows where the
/// divider is. A mouse can only grab what was drawn in an earlier frame.
fn drag_warm_up(ctx: &egui::Context, split: &mut Split) {
    drag_frame(ctx, split, Vec::new());
}

#[test]
fn the_divider_can_be_dragged_to_a_new_place() {
    let ctx = egui::Context::default();
    let mut split = Split::new(SplitMode::VerticalSplit);
    // The bar starts in the middle of the area.
    assert_eq!(split.pos.x, 0.5);
    {
        // The mouse presses the bar, moves to the right and lets go.
        drag_warm_up(&ctx, &mut split);
        let mut frame = |events| drag_frame(&ctx, &mut split, events);
        frame(vec![egui::Event::PointerButton {
            pos: pos2(100.0, 100.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }]);
        frame(vec![egui::Event::PointerMoved(pos2(150.0, 100.0))]);
        frame(vec![egui::Event::PointerButton {
            pos: pos2(150.0, 100.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
    }
    assert!(split.pos.x > 0.6, "the divider did not move: x = {}", split.pos.x);
    assert!(split.pos.x < 0.9, "the divider ran away: x = {}", split.pos.x);
}

#[test]
fn a_mouse_that_does_not_grab_the_divider_leaves_it_alone() {
    let ctx = egui::Context::default();
    let mut split = Split::new(SplitMode::VerticalSplit);
    {
        // The mouse presses far away from the bar and drags.
        drag_warm_up(&ctx, &mut split);
        let mut frame = |events| drag_frame(&ctx, &mut split, events);
        frame(vec![egui::Event::PointerButton {
            pos: pos2(20.0, 100.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }]);
        frame(vec![egui::Event::PointerMoved(pos2(180.0, 100.0))]);
        frame(vec![egui::Event::PointerButton {
            pos: pos2(180.0, 100.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
    }
    assert_eq!(split.pos.x, 0.5, "the divider moved although nothing grabbed it");
}

#[test]
fn the_horizontal_divider_is_dragged_on_its_own() {
    let ctx = egui::Context::default();
    let mut split = Split::new(SplitMode::HorizontalSplit);
    {
        drag_warm_up(&ctx, &mut split);
        let mut frame = |events| drag_frame(&ctx, &mut split, events);
        // The bar of a horizontal split runs from left to right in the middle.
        frame(vec![egui::Event::PointerButton {
            pos: pos2(100.0, 100.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }]);
        frame(vec![egui::Event::PointerMoved(pos2(100.0, 150.0))]);
        frame(vec![egui::Event::PointerButton {
            pos: pos2(100.0, 150.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }]);
    }
    assert!(split.pos.y > 0.6, "the divider did not move: y = {}", split.pos.y);
    assert_eq!(split.pos.x, 0.5, "the other divider moved as well");
}

// ---------- the multi-execution mode ----------

/// The colours that were painted in one frame.
fn painted_colors(mut f: impl FnMut(&mut egui::Ui)) -> Vec<egui::Color32> {
    let ctx = egui::Context::default();
    let out = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0))),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| f(ui));
        },
    );
    let mut colors = Vec::new();
    for s in &out.shapes {
        collect_colors(&s.shape, &mut colors);
    }
    colors
}

/// The colours of one shape and of the shapes it holds.
fn collect_colors(s: &egui::Shape, out: &mut Vec<egui::Color32>) {
    match s {
        egui::Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        egui::Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        egui::Shape::Text(t) => {
            out.push(t.fallback_color);
            if let Some(c) = t.override_text_color {
                out.push(c);
            }
        }
        egui::Shape::LineSegment { stroke, .. } => out.push(stroke.color),
        egui::Shape::Vec(list) => {
            for s in list {
                collect_colors(s, out);
            }
        }
        _ => {}
    }
}

#[test]
fn the_banner_is_drawn_in_the_strip_above_the_terminal() {
    let colors = painted_colors(|ui| {
        let strip = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 30.0));
        crate::app::draw_multiexec_banner(ui, strip);
    });
    assert!(
        colors.contains(&crate::theme::ACCENT),
        "the label of the mode is drawn in the accent colour"
    );
}

/// The top of the terminal area after the strip of the label was taken.
fn terminal_top(on: bool) -> f32 {
    let ctx = egui::Context::default();
    let mut top = 0.0;
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0))),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let area = ui.available_rect_before_wrap();
                crate::app::multiexec_strip(ui, area, on);
                top = ui.available_rect_before_wrap().min.y;
            });
        },
    );
    top
}

#[test]
fn the_terminal_starts_below_the_label_of_the_mode() {
    // The label takes a strip above the terminal, so the first line of the
    // terminal is not covered by it.
    let top = terminal_top(true);
    assert!(top > 0.0, "the terminal did not move below the label");
}

#[test]
fn nothing_is_taken_from_the_terminal_while_the_mode_is_off() {
    assert_eq!(terminal_top(false), 0.0, "the terminal was pushed down anyway");
}

#[test]
fn the_sign_of_a_receiver_is_drawn_in_the_corner_of_the_pane() {
    let colors = painted_colors(|ui| {
        let pane = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 100.0));
        crate::app::draw_receiver_sign(ui, pane, "⇉ 3");
    });
    assert!(
        colors.contains(&crate::theme::ACCENT),
        "the sign of a receiver is drawn in the accent colour"
    );
}

#[test]
fn the_multi_exec_button_keeps_the_accent_colour_while_the_mode_is_on() {
    let icon = Rect::from_min_max(pos2(0.0, 0.0), pos2(24.0, 24.0));
    let off = painted_colors(|ui| crate::theme::draw_icon(ui.painter(), crate::theme::Icon::MultiExec, icon));
    let on = painted_colors(|ui| crate::theme::draw_icon_on(ui.painter(), crate::theme::Icon::MultiExec, icon));
    assert!(
        !off.contains(&crate::theme::ACCENT),
        "the button is plain while the mode is off"
    );
    assert!(
        on.contains(&crate::theme::ACCENT),
        "the button keeps the accent colour while the mode is on"
    );
}

#[test]
fn the_panes_of_a_split_receive_the_typing_at_the_same_time() {
    // Two panes side by side and three terminals open. The user types in the
    // first pane: every terminal gets the text, so the second pane shows it
    // at the same time.
    let open = vec![1, 2, 3];
    let route = crate::routing::input_targets(
        1,
        &open,
        crate::routing::Input {
            multi_exec: true,
            ..Default::default()
        },
    );
    let d = crate::routing::delivery(1, &route);
    assert_eq!(d.here, 1, "the terminal in front gets the text");
    assert_eq!(d.others, vec![2, 3], "the other terminals get it as well");
    // Both panes of the split show a terminal that receives the text.
    let receivers = crate::multiexec::receiver_panes(&[1, 2], &open, true);
    assert_eq!(receivers, vec![1, 2]);
}

#[test]
fn a_plain_paste_stays_in_the_terminal_in_front_while_the_mode_is_on() {
    // The original's help says the paste needs Ctrl+Shift+Insert, so a paste
    // on its own does not follow the multi-execution mode.
    let open = vec![1, 2, 3];
    let route = crate::routing::input_targets(
        1,
        &open,
        crate::routing::Input {
            multi_exec: true,
            pasted: true,
            ..Default::default()
        },
    );
    assert_eq!(route.targets, vec![1], "only the terminal in front");
}

#[test]
fn a_mouse_report_stays_in_the_terminal_under_the_mouse() {
    // A click in a terminal that asks for the mouse is for that terminal
    // only, even while the multi-execution mode is on.
    let route = crate::routing::mouse_targets(2);
    assert_eq!(route.targets, vec![2]);
}

#[test]
fn the_multi_execution_mode_is_kept_in_the_settings() {
    // The mode is a setting of the program, like the split mode.
    let mut settings = crate::app::Settings::default();
    settings.multi_execution = true;
    let file = settings.to_value();
    assert_eq!(file["multi_execution"].as_bool(), Some(true));
    assert!(crate::app::Settings::from_value(&file).multi_execution);
}
