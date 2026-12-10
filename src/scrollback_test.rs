//! Checks of the terminal library's scrollback: how far the screen may be
//! scrolled back, and that the old lines stay readable.

#[test]
fn scrollback_far_up_is_readable() {
    let mut p = vt100::Parser::new(24, 80, 1000);
    for i in 0..100 {
        p.process(format!("line {i}\r\n").as_bytes());
    }
    // Ask for the deepest scrollback, the way the scroll bar does.
    p.screen_mut().set_scrollback(usize::MAX);
    let back = p.screen().scrollback();
    assert!(back > 0, "the terminal kept no history");
    // Reading the rows at that offset must not fail.
    let rows: Vec<String> = p.screen().rows(0, 80).collect();
    assert!(!rows.is_empty(), "no rows could be read at the deepest offset");
    // The rows must still be there: scrolling to the very top shows history.
    assert!(
        rows.iter().any(|r| r.contains("line 0")),
        "the oldest line was not reachable"
    );
}

#[test]
fn a_terminal_that_is_one_row_tall_can_still_be_scrolled() {
    let mut p = vt100::Parser::new(1, 80, 100);
    for i in 0..50 {
        p.process(format!("row {i}\r\n").as_bytes());
    }
    p.screen_mut().set_scrollback(usize::MAX);
    let rows: Vec<String> = p.screen().rows(0, 80).collect();
    assert_eq!(rows.len(), 1, "only one row fits on the screen");
    assert!(rows[0].contains("row 0"), "the oldest row was not shown");
}
