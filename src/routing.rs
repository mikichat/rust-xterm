//! Where the bytes a person types or pastes are sent.
//!
//! The original sends a command to every open terminal when multi-execution
//! mode is on, and it sends a pasted text to every terminal for
//! Ctrl+Shift+Insert. A password is the one thing that never leaves the
//! terminal it was typed in.
//!
//! This file holds the rules on their own, so they can be checked without
//! opening a window.

/// What should happen to a piece of text the person typed or pasted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The terminals that get the text, by their number.
    pub targets: Vec<usize>,
}

/// Decides which terminals get a paste.
///
/// `active` is the terminal in front. `all` is every terminal that is open.
/// `broadcast` says the text goes everywhere (multi-execution mode or
/// Ctrl+Shift+Insert).
///
/// The text always reaches every target exactly once.
pub fn paste_targets(active: usize, all: &[usize], broadcast: bool) -> Route {
    if broadcast {
        // Every terminal, the one in front included, and each of them once.
        let mut targets: Vec<usize> = Vec::new();
        for t in all {
            if !targets.contains(t) {
                targets.push(*t);
            }
        }
        if !targets.contains(&active) {
            targets.push(active);
        }
        Route { targets }
    } else {
        // Only the terminal in front.
        Route {
            targets: vec![active],
        }
    }
}

/// What the user did with the keyboard or with the clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// The multi-execution mode is on: what is typed goes to every terminal.
    pub multi_exec: bool,
    /// The bytes came from the clipboard and not from the keyboard.
    pub pasted: bool,
    /// The paste was asked for with `Ctrl+Shift+Insert`.
    pub paste_to_all: bool,
    /// The bytes are a password.
    pub is_password: bool,
}

/// Decides which terminals get what the user typed or pasted.
///
/// A password belongs to one terminal, so it never goes to the others even
/// when multi-execution mode is on.
///
/// A paste goes to every terminal only when it was asked for with
/// `Ctrl+Shift+Insert`. The original's own help says so: in multi-execution
/// mode the commands are *typed* to all terminals, and the paste needs that
/// key. A plain paste therefore stays in the terminal in front, even while
/// the mode is on.
pub fn input_targets(active: usize, all: &[usize], input: Input) -> Route {
    if input.is_password {
        // A password stays where it was typed.
        return Route {
            targets: vec![active],
        };
    }
    let broadcast = if input.pasted { input.paste_to_all } else { input.multi_exec };
    paste_targets(active, all, broadcast)
}

/// Decides which terminals get a mouse report.
///
/// A mouse report belongs to the terminal under the mouse, so it never goes
/// to another one, not even while multi-execution mode is on.
pub fn mouse_targets(active: usize) -> Route {
    Route {
        targets: vec![active],
    }
}

/// Who gets the bytes of one input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// The terminal the bytes are written to at once: the one the user is
    /// typing in. It always gets them, so the user sees what they type.
    pub here: usize,
    /// The terminals that get the bytes as well. It is empty when only the
    /// terminal in front gets them.
    pub others: Vec<usize>,
}

/// Splits a route into the terminal in front and the other ones.
///
/// The terminal in front is never in the list of the others, so nobody
/// receives the bytes twice.
pub fn delivery(active: usize, route: &Route) -> Delivery {
    Delivery {
        here: active,
        others: route.targets.iter().copied().filter(|t| *t != active).collect(),
    }
}

/// The moment the next line of a slow paste is due.
///
/// The first line goes out at once; every line after that waits for the
/// delay. `now` is the current time in seconds. `line_number` counts the
/// lines that go out before this one, so the first line is number zero.
pub fn next_line_time(now: f64, delay_ms: u64, line_number: usize) -> Option<f64> {
    if delay_ms == 0 {
        return None;
    }
    Some(now + line_number as f64 * delay_ms as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_paste_goes_to_the_terminal_in_front_only() {
        let r = paste_targets(1, &[0, 1, 2], false);
        assert_eq!(r.targets, vec![1]);
    }

    #[test]
    fn a_broadcast_paste_reaches_every_terminal_once() {
        let r = paste_targets(1, &[0, 1, 2], true);
        assert_eq!(r.targets, vec![0, 1, 2]);
        // No terminal is in the list twice.
        let mut seen = r.targets.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), r.targets.len());
    }

    #[test]
    fn a_broadcast_paste_still_reaches_the_terminal_in_front() {
        let r = paste_targets(2, &[0, 1, 2], true);
        assert!(r.targets.contains(&2), "the terminal in front is a target too");
    }

    #[test]
    fn a_password_stays_in_its_own_terminal() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                multi_exec: true,
                is_password: true,
                ..Default::default()
            },
        );
        assert_eq!(r.targets, vec![1]);
    }

    #[test]
    fn typed_text_goes_everywhere_when_multi_execution_is_on() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                multi_exec: true,
                ..Default::default()
            },
        );
        assert_eq!(r.targets, vec![0, 1, 2]);
    }

    #[test]
    fn the_first_line_of_a_slow_paste_goes_out_at_once() {
        assert_eq!(next_line_time(10.0, 50, 0), Some(10.0));
    }

    #[test]
    fn every_line_after_the_first_waits_for_the_delay() {
        assert_eq!(next_line_time(10.0, 50, 1), Some(10.05));
        assert_eq!(next_line_time(10.0, 50, 2), Some(10.10));
    }

    #[test]
    fn without_a_delay_nothing_waits() {
        assert_eq!(next_line_time(10.0, 0, 1), None);
    }

    #[test]
    fn a_typed_keystroke_goes_everywhere_while_the_mode_is_on() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                multi_exec: true,
                ..Default::default()
            },
        );
        assert_eq!(r.targets, vec![0, 1, 2]);
    }

    #[test]
    fn a_plain_paste_stays_in_the_terminal_in_front_even_with_the_mode_on() {
        // The original's help says the paste needs Ctrl+Shift+Insert, so a
        // paste on its own is not sent to the other terminals.
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                multi_exec: true,
                pasted: true,
                ..Default::default()
            },
        );
        assert_eq!(r.targets, vec![1]);
    }

    #[test]
    fn a_paste_with_ctrl_shift_insert_goes_everywhere() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                pasted: true,
                paste_to_all: true,
                ..Default::default()
            },
        );
        assert_eq!(r.targets, vec![0, 1, 2]);
    }

    #[test]
    fn a_pasted_password_stays_in_its_own_terminal() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                pasted: true,
                paste_to_all: true,
                is_password: true,
                ..Default::default()
            },
        );
        assert_eq!(r.targets, vec![1]);
    }

    #[test]
    fn a_mouse_report_stays_in_the_terminal_under_the_mouse() {
        let r = mouse_targets(1);
        assert_eq!(r.targets, vec![1]);
    }

    #[test]
    fn the_terminal_in_front_always_gets_the_bytes() {
        // Even when the bytes go to every terminal, the terminal the user is
        // typing in is one of them: it must see what is typed.
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                multi_exec: true,
                ..Default::default()
            },
        );
        let d = delivery(1, &r);
        assert_eq!(d.here, 1);
        assert!(d.others.contains(&0) && d.others.contains(&2));
    }

    #[test]
    fn nobody_receives_the_bytes_twice() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input {
                multi_exec: true,
                pasted: true,
                paste_to_all: true,
                ..Default::default()
            },
        );
        let d = delivery(1, &r);
        assert!(!d.others.contains(&d.here), "the terminal in front is not in the list of the others");
        let mut all = d.others.clone();
        all.push(d.here);
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 3, "every terminal, once each");
    }

    #[test]
    fn a_delivery_on_its_own_has_no_other_terminal() {
        let r = input_targets(
            1,
            &[0, 1, 2],
            Input::default(),
        );
        let d = delivery(1, &r);
        assert_eq!(d.here, 1);
        assert!(d.others.is_empty());
    }
}
