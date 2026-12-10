//! Multi-execution mode: what the user types goes to every open terminal.
//!
//! The original has three pieces for this feature:
//!
//! - a toolbar button (`BtnMultiExecL`) that turns the mode on and off,
//! - a label over the terminal (`sLabel2`) that says what the mode does,
//! - an "Exit multi-execution mode" item in the terminal menu (`sBitBtn16`).
//!
//! The rebuild keeps the three of them, and puts a sign in the corner of every
//! pane of a split, so the user can see that a split really does take the
//! typing at the same time.
//!
//! Where the bytes go is not decided here: that is [`crate::routing`].

/// The label the original draws over the terminal while the mode is on.
///
/// This is the caption of its `sLabel2`, at 0x1460ba9 in the resource data
/// (evidence ev_b5c3331f3f2c7094158394069ccf001d8e724b4c87192f4625ec13f8d3020aaf).
/// The label is centred and drawn over the border of the terminal.
pub const ORIGINAL_HINT: &str =
    "Multi-execution mode: commands are typed to all terminals (use Ctrl+Shift+Insert to paste)";

/// The caption of the original's item that leaves the mode.
///
/// This is the caption of its `sBitBtn16`, at 0x1460ce3 in the resource data
/// (evidence ev_22ab2cccfdd69bc74735e595aef4ab58485e7d3c777592f63df22b7f64c7dd7a).
pub const ORIGINAL_EXIT_CAPTION: &str = "Exit multi-execution mode";

/// The banner the rebuild draws over the terminal while the mode is on.
pub const HINT: &str =
    "다중 실행 모드: 입력한 명령이 모든 터미널로 전송됩니다 (붙여넣기는 Ctrl+Shift+Insert)";

/// The tooltip of the toolbar button.
pub const TOOLBAR_TIP: &str = "다중 실행 모드: 입력한 명령이 열려 있는 모든 터미널로 전송됩니다";

/// The sign that marks a pane of a split as one of the receivers.
pub const BADGE: &str = "⇉";

/// The banner to draw over the terminal, if the mode is on.
pub fn banner(on: bool) -> Option<&'static str> {
    if on {
        Some(HINT)
    } else {
        None
    }
}

/// The sign that marks a pane as one of the receivers, if the mode is on.
///
/// The number behind the sign is the number of terminals that receive what is
/// typed, so the user can see how far the typing goes.
pub fn badge(on: bool, receivers: usize) -> Option<String> {
    if on {
        Some(format!("{BADGE} {receivers}"))
    } else {
        None
    }
}

/// The panes of a split that receive what is typed.
///
/// `panes` are the numbers of the tabs the panes show and `open` the numbers
/// of the terminals that are running. A pane whose terminal is not running
/// gets nothing, so it is not a receiver. With the mode off there is no
/// receiver at all.
pub fn receiver_panes(panes: &[usize], open: &[usize], on: bool) -> Vec<usize> {
    if !on {
        return Vec::new();
    }
    panes.iter().copied().filter(|p| open.contains(p)).collect()
}

/// The number of terminals that receive what is typed.
///
/// With the mode off nothing is sent to another terminal, so the number is
/// zero. With the mode on it is the number of open terminals, the one in
/// front included.
pub fn receiver_count(open: &[usize], on: bool) -> usize {
    if on {
        open.len()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_is_only_shown_while_the_mode_is_on() {
        assert!(banner(false).is_none());
        assert_eq!(banner(true), Some(HINT));
    }

    #[test]
    fn the_banner_says_what_the_mode_does_and_how_to_paste() {
        // The original's own words: the commands are typed to every terminal,
        // and the paste needs Ctrl+Shift+Insert.
        assert!(HINT.contains("모든 터미널"));
        assert!(HINT.contains("Ctrl+Shift+Insert"));
        assert!(ORIGINAL_HINT.contains("typed to all terminals"));
        assert!(ORIGINAL_HINT.contains("Ctrl+Shift+Insert"));
    }

    #[test]
    fn the_badge_counts_the_terminals_that_receive_the_typing() {
        assert!(badge(false, 3).is_none());
        assert_eq!(badge(true, 3).as_deref(), Some("⇉ 3"));
        assert_eq!(badge(true, 1).as_deref(), Some("⇉ 1"));
    }

    #[test]
    fn with_the_mode_off_nothing_is_a_receiver() {
        assert_eq!(receiver_panes(&[1, 2], &[1, 2, 3], false), Vec::<usize>::new());
        assert_eq!(receiver_count(&[1, 2, 3], false), 0);
    }

    #[test]
    fn with_the_mode_on_every_pane_of_a_running_terminal_is_a_receiver() {
        assert_eq!(receiver_panes(&[1, 2], &[1, 2, 3], true), vec![1, 2]);
        assert_eq!(receiver_count(&[1, 2, 3], true), 3);
    }

    #[test]
    fn a_pane_whose_terminal_is_not_running_receives_nothing() {
        assert_eq!(receiver_panes(&[1, 9], &[1, 2, 3], true), vec![1]);
    }

    #[test]
    fn the_original_captions_are_the_ones_that_were_found() {
        assert_eq!(
            ORIGINAL_HINT,
            "Multi-execution mode: commands are typed to all terminals (use Ctrl+Shift+Insert to paste)"
        );
        assert_eq!(ORIGINAL_EXIT_CAPTION, "Exit multi-execution mode");
    }
}
