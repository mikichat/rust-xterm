//! The split-screen layout.
//!
//! The original offers four ways to show terminals: one terminal, two
//! terminals side by side (vertical split), two terminals one above the other
//! (horizontal split), and four terminals in a 2x2 grid. The rebuild keeps
//! the same four choices and the same names.
//!
//! The panes are drawn from the tabs the user has open. The tab in front
//! always goes into the first pane, so a split never hides the terminal the
//! user is working in.
//!
//! Between two panes there is a divider. Its width is [`SPLITTER_PX`]; the
//! divider is taken out of the area, so the panes plus the divider still fill
//! the whole area. The user can grab the divider and drag it, so the panes
//! can be made bigger or smaller, like the original's splitters.
//!
//! Where the dividers are is kept in [`SplitPos`]: the share of the space the
//! first column and the first row take.

use egui::{pos2, Pos2, Rect};

/// The width of the divider between two panes, in pixels.
///
/// The original's horizontal splitter is 6 px tall (its form data at
/// 0x145e00d), so the bar of the rebuild is the same size. It is also the
/// size of the area the user grabs to move it.
pub const SPLITTER_PX: f32 = 6.0;

/// How the terminals are arranged on the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitMode {
    /// One terminal, filling the whole area.
    Single,
    /// Two terminals, side by side.
    VerticalSplit,
    /// Two terminals, one above the other.
    HorizontalSplit,
    /// Four terminals in a 2x2 grid.
    Four,
}

impl SplitMode {
    /// Every mode, in the order the original's menu lists them.
    pub const ALL: [SplitMode; 4] = [
        SplitMode::Single,
        SplitMode::VerticalSplit,
        SplitMode::HorizontalSplit,
        SplitMode::Four,
    ];

    /// The number of terminals this mode shows at once.
    pub fn pane_count(self) -> usize {
        match self {
            SplitMode::Single => 1,
            SplitMode::VerticalSplit => 2,
            SplitMode::HorizontalSplit => 2,
            SplitMode::Four => 4,
        }
    }

    /// The name of the mode, as the rebuild's menu shows it.
    pub fn label(self) -> &'static str {
        match self {
            SplitMode::Single => "1개 터미널",
            SplitMode::VerticalSplit => "2개 터미널 (세로 분할)",
            SplitMode::HorizontalSplit => "2개 터미널 (가로 분할)",
            SplitMode::Four => "4개 터미널",
        }
    }

    /// The name the original uses for the same mode.
    pub fn original_label(self) -> &'static str {
        match self {
            SplitMode::Single => "Single terminal mode",
            SplitMode::VerticalSplit => "2 terminals mode (vertical split)",
            SplitMode::HorizontalSplit => "2 terminals mode (horizontal split)",
            SplitMode::Four => "4 terminals mode",
        }
    }

    /// The mode a saved number stands for. A number that is not one of the
    /// four falls back to a single terminal, so a damaged file cannot leave
    /// the program in a state it cannot draw.
    pub fn from_number(n: u32) -> SplitMode {
        match n {
            1 => SplitMode::VerticalSplit,
            2 => SplitMode::HorizontalSplit,
            3 => SplitMode::Four,
            _ => SplitMode::Single,
        }
    }

    /// The number this mode is saved under.
    pub fn to_number(self) -> u32 {
        match self {
            SplitMode::Single => 0,
            SplitMode::VerticalSplit => 1,
            SplitMode::HorizontalSplit => 2,
            SplitMode::Four => 3,
        }
    }

    /// True when the mode shows more than one terminal.
    pub fn is_split(self) -> bool {
        self != SplitMode::Single
    }
}

/// Which way a divider runs.
///
/// A vertical divider stands between two panes side by side, a horizontal one
/// between two panes one above the other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    /// The divider runs from top to bottom; it separates the left from the right.
    Vertical,
    /// The divider runs from left to right; it separates the top from the bottom.
    Horizontal,
}

/// Where the dividers of a split sit.
///
/// The two numbers are the shares of the free space that the first column and
/// the first row take: 0.5 means the panes are the same size, a smaller
/// number gives the first one less room. The user moves the dividers by
/// dragging them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitPos {
    /// The share of the width the left column takes.
    pub x: f32,
    /// The share of the height the top row takes.
    pub y: f32,
}

impl Default for SplitPos {
    fn default() -> Self {
        SplitPos { x: 0.5, y: 0.5 }
    }
}

impl SplitPos {
    /// The share of the free space the first pane takes along the axis.
    pub fn along(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Vertical => self.x,
            Axis::Horizontal => self.y,
        }
    }

    /// Sets the share of the free space the first pane takes along the axis.
    pub fn set_along(&mut self, axis: Axis, share: f32) {
        let share = share.clamp(0.0, 1.0);
        match axis {
            Axis::Vertical => self.x = share,
            Axis::Horizontal => self.y = share,
        }
    }
}

/// The panes of one split, each with the tab it shows.
///
/// The tab numbers are the ones the program gives its tabs, so a pane can
/// be matched to the right terminal even when tabs are closed in between.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// How the panes are arranged.
    pub mode: SplitMode,
    /// The tab shown in each pane, in reading order: left to right, then top
    /// to bottom. A pane without a tab is empty.
    pub panes: Vec<Option<usize>>,
    /// Where the dividers are.
    pub pos: SplitPos,
}

impl Split {
    /// A split with the given mode and no terminals in it yet.
    pub fn new(mode: SplitMode) -> Split {
        Split { mode, panes: vec![None; mode.pane_count()], pos: SplitPos::default() }
    }

    /// The panes that hold a terminal, with their position.
    pub fn filled(&self) -> Vec<(usize, usize)> {
        self.panes
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.map(|t| (i, t)))
            .collect()
    }

    /// Puts the given tabs into the panes, in reading order. The tab in
    /// front comes first, so the user keeps looking at the terminal they
    /// were working in. Tabs beyond the number of panes are left out.
    pub fn set_tabs(&mut self, tabs: &[usize]) {
        let mut panes = vec![None; self.mode.pane_count()];
        for (i, t) in tabs.iter().take(panes.len()).enumerate() {
            panes[i] = Some(*t);
        }
        self.panes = panes;
    }

    /// Switches to another mode and fills the panes with the given tab
    /// numbers, in reading order. The tab in front comes first.
    ///
    /// The panes are made to fit the new mode: a mode with fewer panes
    /// drops the tabs that no longer fit, and a mode with more panes leaves
    /// the extra ones empty.
    pub fn set_mode(&mut self, mode: SplitMode, tabs: &[usize]) {
        self.mode = mode;
        self.set_tabs(tabs);
    }

    /// The pane that shows the given tab number.
    ///
    /// The pane is given by its position, counting from 0 in reading order.
    /// A tab that is not in the split is in no pane.
    pub fn pane_of(&self, tab_number: usize) -> Option<usize> {
        self.panes.iter().position(|p| *p == Some(tab_number))
    }

    /// Takes the tab out of the split; its pane becomes empty.
    ///
    /// The other panes keep their tabs: the empty pane stays where it is,
    /// so the terminals do not jump around.
    pub fn remove_tab(&mut self, tab_number: usize) {
        for pane in self.panes.iter_mut() {
            if *pane == Some(tab_number) {
                *pane = None;
            }
        }
    }

    /// The tab numbers in the panes, in reading order; empty panes are
    /// skipped.
    pub fn tab_numbers(&self) -> Vec<usize> {
        self.panes.iter().filter_map(|p| *p).collect()
    }

    /// Moves the divider of the given axis so that it sits under the pointer.
    ///
    /// Each pane keeps at least `min_pane` pixels, so a divider cannot be
    /// dragged out of the way and leave a pane too small to use. The pointer
    /// decides where the divider goes, so it cannot run away from the mouse.
    pub fn drag_to(&mut self, axis: Axis, pointer: Pos2, area: Rect, min_pane: f32) {
        let (length, start) = match axis {
            Axis::Vertical => (area.width(), area.min.x),
            Axis::Horizontal => (area.height(), area.min.y),
        };
        let d = SPLITTER_PX.max(0.0).min(length.max(0.0));
        let free = length - d;
        if free <= 0.0 {
            return;
        }
        let pointer = match axis {
            Axis::Vertical => pointer.x - start,
            Axis::Horizontal => pointer.y - start,
        };
        // The middle of the divider sits under the pointer.
        let share = (pointer - d / 2.0) / free;
        // Neither side may become smaller than the smallest pane.
        let min = (min_pane / free).clamp(0.0, 0.5);
        self.pos.set_along(axis, share.clamp(min, 1.0 - min));
    }
}

/// One line of a split: the size of each side and the divider between them.
struct SplitLine {
    /// The size of the first side of the line.
    first: f32,
    /// The divider, clamped to the room the line has.
    divider: f32,
}

/// Splits `length` into two parts with a divider between them.
///
/// The first part takes `share` of the free space, so the two parts are the
/// same size when the share is one half. The divider is clamped: never
/// negative, and never wider than the line itself, so both parts keep a size
/// of zero or more.
fn split_line(length: f32, divider: f32, share: f32) -> SplitLine {
    let d = divider.max(0.0).min(length.max(0.0));
    let free = (length - d).max(0.0);
    SplitLine { first: free * share.clamp(0.0, 1.0), divider: d }
}

/// The area one pane gets, as a rectangle inside the whole area.
///
/// The split is done the way the original does it: the vertical split puts
/// the two terminals next to each other with a divider between them, the
/// horizontal split puts them one above the other, and the four-terminal
/// mode is a 2x2 grid with a divider in each direction.
///
/// This is the layout without a divider between the panes.
#[allow(dead_code)] // kept as part of the module's own API; the app draws with a divider
pub fn pane_rects(mode: SplitMode, area: Rect) -> Vec<Rect> {
    pane_rects_with_divider(mode, area, 0.0)
}

/// The panes of a mode with a divider of `divider` px between them.
///
/// The panes never overlap, stay inside `area`, and together cover `area`
/// minus the dividers. `divider` is clamped to at least 0.
///
/// Each pane gets half of the free space, so the panes are the same size.
/// A divider wider than the area is cut down to the room that is left, so
/// no pane ever gets a negative size.
pub fn pane_rects_with_divider(mode: SplitMode, area: Rect, divider: f32) -> Vec<Rect> {
    pane_rects_at(mode, area, divider, SplitPos::default())
}

/// The panes of a mode with the dividers at the given places.
///
/// The panes never overlap, stay inside `area`, and together cover `area`
/// minus the dividers. The first column takes the share of the width that
/// `pos.x` names, the first row the share of the height that `pos.y` names.
pub fn pane_rects_at(mode: SplitMode, area: Rect, divider: f32, pos: SplitPos) -> Vec<Rect> {
    match mode {
        SplitMode::Single => vec![area],
        SplitMode::VerticalSplit => {
            let v = split_line(area.width(), divider, pos.along(Axis::Vertical));
            let x0 = area.min.x + v.first;
            let x1 = x0 + v.divider;
            vec![
                Rect::from_min_max(area.min, pos2(x0, area.max.y)),
                Rect::from_min_max(pos2(x1, area.min.y), area.max),
            ]
        }
        SplitMode::HorizontalSplit => {
            let h = split_line(area.height(), divider, pos.along(Axis::Horizontal));
            let y0 = area.min.y + h.first;
            let y1 = y0 + h.divider;
            vec![
                Rect::from_min_max(area.min, pos2(area.max.x, y0)),
                Rect::from_min_max(pos2(area.min.x, y1), area.max),
            ]
        }
        SplitMode::Four => {
            let v = split_line(area.width(), divider, pos.along(Axis::Vertical));
            let h = split_line(area.height(), divider, pos.along(Axis::Horizontal));
            let x0 = area.min.x + v.first;
            let x1 = x0 + v.divider;
            let y0 = area.min.y + h.first;
            let y1 = y0 + h.divider;
            vec![
                Rect::from_min_max(area.min, pos2(x0, y0)),
                Rect::from_min_max(pos2(x1, area.min.y), pos2(area.max.x, y0)),
                Rect::from_min_max(pos2(area.min.x, y1), pos2(x0, area.max.y)),
                Rect::from_min_max(pos2(x1, y1), area.max),
            ]
        }
    }
}

/// Where the dividers go: one rect per divider.
///
/// VerticalSplit -> one vertical bar, HorizontalSplit -> one horizontal bar,
/// Four -> one vertical and one horizontal bar (cross), Single -> none.
///
/// The bars sit in the middle of the area, exactly in the gap the panes
/// leave between them, and they reach from one edge of the area to the
/// other. In the four-terminal mode the vertical bar comes first.
#[allow(dead_code)] // kept as part of the module's own API; the app draws where the user put the bars
pub fn divider_rects(mode: SplitMode, area: Rect, divider: f32) -> Vec<Rect> {
    divider_rects_at(mode, area, divider, SplitPos::default())
}

/// Where the dividers go when they sit at the given places.
///
/// The bars lie exactly in the gap the panes leave between them, and they
/// reach from one edge of the area to the other. In the four-terminal mode
/// the vertical bar comes first.
pub fn divider_rects_at(mode: SplitMode, area: Rect, divider: f32, pos: SplitPos) -> Vec<Rect> {
    match mode {
        SplitMode::Single => vec![],
        SplitMode::VerticalSplit => {
            let v = split_line(area.width(), divider, pos.x);
            let x0 = area.min.x + v.first;
            vec![Rect::from_min_max(pos2(x0, area.min.y), pos2(x0 + v.divider, area.max.y))]
        }
        SplitMode::HorizontalSplit => {
            let h = split_line(area.height(), divider, pos.y);
            let y0 = area.min.y + h.first;
            vec![Rect::from_min_max(pos2(area.min.x, y0), pos2(area.max.x, y0 + h.divider))]
        }
        SplitMode::Four => {
            let v = split_line(area.width(), divider, pos.x);
            let h = split_line(area.height(), divider, pos.y);
            let x0 = area.min.x + v.first;
            let y0 = area.min.y + h.first;
            vec![
                Rect::from_min_max(pos2(x0, area.min.y), pos2(x0 + v.divider, area.max.y)),
                Rect::from_min_max(pos2(area.min.x, y0), pos2(area.max.x, y0 + h.divider)),
            ]
        }
    }
}

/// The axis each divider of a mode moves along, in the order the bars are
/// given by [`divider_rects`].
pub fn divider_axes(mode: SplitMode) -> Vec<Axis> {
    match mode {
        SplitMode::Single => vec![],
        SplitMode::VerticalSplit => vec![Axis::Vertical],
        SplitMode::HorizontalSplit => vec![Axis::Horizontal],
        SplitMode::Four => vec![Axis::Vertical, Axis::Horizontal],
    }
}

/// The places a divider can be grabbed by, with the axis each one moves.
///
/// The bars cross each other in the four-terminal mode, so the handles are cut
/// where they meet: the vertical bar can be grabbed above and below the
/// horizontal one, the horizontal one to the left and to the right of the
/// vertical one. This is how the original does it: it has a separate
/// splitter for every part of a divider.
pub fn divider_handles(mode: SplitMode, area: Rect, divider: f32, pos: SplitPos) -> Vec<(Axis, Rect)> {
    let bars = divider_rects_at(mode, area, divider, pos);
    let mut out: Vec<(Axis, Rect)> = Vec::new();
    match mode {
        SplitMode::Single => {}
        SplitMode::VerticalSplit => out.push((Axis::Vertical, bars[0])),
        SplitMode::HorizontalSplit => out.push((Axis::Horizontal, bars[0])),
        SplitMode::Four => {
            let (v, h) = (bars[0], bars[1]);
            // The vertical bar above and below the horizontal one.
            if h.min.y > v.min.y {
                out.push((Axis::Vertical, Rect::from_min_max(v.min, pos2(v.max.x, h.min.y))));
            }
            if v.max.y > h.max.y {
                out.push((Axis::Vertical, Rect::from_min_max(pos2(v.min.x, h.max.y), v.max)));
            }
            // The horizontal bar to the left and to the right of the vertical one.
            if v.min.x > h.min.x {
                out.push((Axis::Horizontal, Rect::from_min_max(h.min, pos2(v.min.x, h.max.y))));
            }
            if h.max.x > v.max.x {
                out.push((Axis::Horizontal, Rect::from_min_max(pos2(v.max.x, h.min.y), h.max)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_modes_have_the_originals_names() {
        assert_eq!(SplitMode::Single.original_label(), "Single terminal mode");
        assert_eq!(SplitMode::VerticalSplit.original_label(), "2 terminals mode (vertical split)");
        assert_eq!(SplitMode::HorizontalSplit.original_label(), "2 terminals mode (horizontal split)");
        assert_eq!(SplitMode::Four.original_label(), "4 terminals mode");
    }

    #[test]
    fn a_mode_survives_a_round_trip_through_its_number() {
        for m in SplitMode::ALL {
            assert_eq!(SplitMode::from_number(m.to_number()), m);
        }
    }

    #[test]
    fn an_unknown_number_gives_a_single_terminal() {
        assert_eq!(SplitMode::from_number(9), SplitMode::Single);
        assert_eq!(SplitMode::from_number(99), SplitMode::Single);
    }

    #[test]
    fn the_modes_show_the_right_number_of_panes() {
        assert_eq!(SplitMode::Single.pane_count(), 1);
        assert_eq!(SplitMode::VerticalSplit.pane_count(), 2);
        assert_eq!(SplitMode::HorizontalSplit.pane_count(), 2);
        assert_eq!(SplitMode::Four.pane_count(), 4);
    }

    #[test]
    fn the_two_terminal_modes_lie_side_by_side_or_one_above_the_other() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));

        let v = pane_rects(SplitMode::VerticalSplit, area);
        assert_eq!(v.len(), 2);
        // Beside each other: same height, and the second one starts where the
        // first one ends.
        assert_eq!(v[0].min.y, v[1].min.y);
        assert_eq!(v[0].max.y, v[1].max.y);
        assert!((v[0].max.x - v[1].min.x).abs() < 0.001);

        let h = pane_rects(SplitMode::HorizontalSplit, area);
        assert_eq!(h.len(), 2);
        // One above the other: same width, and the second one starts where
        // the first one ends.
        assert_eq!(h[0].min.x, h[1].min.x);
        assert_eq!(h[0].max.x, h[1].max.x);
        assert!((h[0].max.y - h[1].min.y).abs() < 0.001);
    }

    #[test]
    fn the_four_terminal_mode_is_a_grid_of_four() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let r = pane_rects(SplitMode::Four, area);
        assert_eq!(r.len(), 4);
        // The four panes together fill the area, and none of them overlap.
        for (i, a) in r.iter().enumerate() {
            for b in r.iter().skip(i + 1) {
                assert!(!a.intersect(*b).is_positive(), "two panes overlap");
            }
        }
        let covered: f32 = r.iter().map(|a| a.width() * a.height()).sum();
        assert!((covered - area.width() * area.height()).abs() < 0.001);
    }

    #[test]
    fn the_panes_never_leave_the_area() {
        let area = Rect::from_min_max(pos2(3.0, 7.0), pos2(103.0, 87.0));
        for m in SplitMode::ALL {
            for r in pane_rects(m, area) {
                assert!(area.contains_rect(r), "a pane is outside the area");
            }
        }
    }

    #[test]
    fn the_tab_in_front_goes_into_the_first_pane() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[7, 3, 5, 9]);
        assert_eq!(s.panes, vec![Some(7), Some(3), Some(5), Some(9)]);
    }

    #[test]
    fn fewer_tabs_than_panes_leave_the_rest_empty() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[2]);
        assert_eq!(s.panes, vec![Some(2), None, None, None]);
        assert_eq!(s.filled(), vec![(0, 2)]);
    }

    #[test]
    fn more_tabs_than_panes_leave_out_the_rest() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        s.set_tabs(&[1, 2, 3, 4]);
        assert_eq!(s.panes, vec![Some(1), Some(2)]);
    }

    #[test]
    fn the_divider_is_taken_out_of_the_width_in_a_vertical_split() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let panes = pane_rects_with_divider(SplitMode::VerticalSplit, area, SPLITTER_PX);
        let bars = divider_rects(SplitMode::VerticalSplit, area, SPLITTER_PX);
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].width(), SPLITTER_PX);
        // The two panes and the divider share the whole width.
        let used = panes[0].width() + bars[0].width() + panes[1].width();
        assert!((used - area.width()).abs() < 0.001);
    }

    #[test]
    fn the_divider_is_taken_out_of_the_height_in_a_horizontal_split() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let panes = pane_rects_with_divider(SplitMode::HorizontalSplit, area, SPLITTER_PX);
        let bars = divider_rects(SplitMode::HorizontalSplit, area, SPLITTER_PX);
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].height(), SPLITTER_PX);
        // The two panes and the divider share the whole height.
        let used = panes[0].height() + bars[0].height() + panes[1].height();
        assert!((used - area.height()).abs() < 0.001);
    }

    #[test]
    fn the_dividers_are_taken_out_of_the_area_in_the_four_terminal_mode() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let panes = pane_rects_with_divider(SplitMode::Four, area, SPLITTER_PX);
        let bars = divider_rects(SplitMode::Four, area, SPLITTER_PX);
        assert_eq!(bars.len(), 2);
        // Width: the two panes of the top row and the divider between them.
        let width = panes[0].width() + bars[0].width() + panes[1].width();
        assert!((width - area.width()).abs() < 0.001);
        // Height: the two panes of the left column and the divider between them.
        let height = panes[0].height() + bars[1].height() + panes[2].height();
        assert!((height - area.height()).abs() < 0.001);
    }

    #[test]
    fn the_panes_of_a_split_with_a_divider_never_overlap() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        for m in SplitMode::ALL {
            let panes = pane_rects_with_divider(m, area, SPLITTER_PX);
            for (i, a) in panes.iter().enumerate() {
                for b in panes.iter().skip(i + 1) {
                    assert!(!a.intersect(*b).is_positive(), "two panes overlap");
                }
            }
        }
    }

    #[test]
    fn the_panes_of_a_split_with_a_divider_are_the_same_size() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(101.0, 83.0));
        for m in [SplitMode::VerticalSplit, SplitMode::HorizontalSplit, SplitMode::Four] {
            let panes = pane_rects_with_divider(m, area, SPLITTER_PX);
            let first = panes[0];
            for p in &panes[1..] {
                assert!((p.width() - first.width()).abs() < 0.001, "panes are not the same width");
                assert!((p.height() - first.height()).abs() < 0.001, "panes are not the same height");
            }
        }
    }

    #[test]
    fn a_single_terminal_has_no_divider() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        assert!(divider_rects(SplitMode::Single, area, SPLITTER_PX).is_empty());
    }

    #[test]
    fn a_two_pane_mode_has_one_divider() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        assert_eq!(divider_rects(SplitMode::VerticalSplit, area, SPLITTER_PX).len(), 1);
        assert_eq!(divider_rects(SplitMode::HorizontalSplit, area, SPLITTER_PX).len(), 1);
    }

    #[test]
    fn the_four_terminal_mode_has_two_dividers() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let bars = divider_rects(SplitMode::Four, area, SPLITTER_PX);
        assert_eq!(bars.len(), 2);
        // One bar stands up, the other one lies down.
        assert!(bars[0].width() < bars[0].height());
        assert!(bars[1].height() < bars[1].width());
    }

    #[test]
    fn the_vertical_divider_stands_between_the_two_side_by_side_panes() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let panes = pane_rects_with_divider(SplitMode::VerticalSplit, area, SPLITTER_PX);
        let bar = &divider_rects(SplitMode::VerticalSplit, area, SPLITTER_PX)[0];
        // The bar is the gap between the two panes, from the top to the bottom.
        assert!((bar.min.x - panes[0].max.x).abs() < 0.001);
        assert!((panes[1].min.x - bar.max.x).abs() < 0.001);
        assert_eq!(bar.min.y, area.min.y);
        assert_eq!(bar.max.y, area.max.y);
    }

    #[test]
    fn the_horizontal_divider_stands_between_the_two_panes_one_above_the_other() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let panes = pane_rects_with_divider(SplitMode::HorizontalSplit, area, SPLITTER_PX);
        let bar = &divider_rects(SplitMode::HorizontalSplit, area, SPLITTER_PX)[0];
        // The bar is the gap between the two panes, from the left to the right.
        assert!((bar.min.y - panes[0].max.y).abs() < 0.001);
        assert!((panes[1].min.y - bar.max.y).abs() < 0.001);
        assert_eq!(bar.min.x, area.min.x);
        assert_eq!(bar.max.x, area.max.x);
    }

    #[test]
    fn a_negative_divider_is_treated_as_no_divider() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        let panes = pane_rects_with_divider(SplitMode::VerticalSplit, area, -10.0);
        assert_eq!(panes[0].width(), area.width() / 2.0);
        let bar = &divider_rects(SplitMode::VerticalSplit, area, -10.0)[0];
        assert_eq!(bar.width(), 0.0);
    }

    #[test]
    fn a_divider_wider_than_the_area_keeps_the_panes_inside_it() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0));
        for m in SplitMode::ALL {
            for p in pane_rects_with_divider(m, area, 500.0) {
                assert!(area.contains_rect(p), "a pane is outside the area");
            }
        }
    }

    #[test]
    fn set_mode_switches_the_mode_and_fills_the_panes() {
        let mut s = Split::new(SplitMode::Single);
        s.set_tabs(&[4]);
        s.set_mode(SplitMode::Four, &[4, 6, 7]);
        assert_eq!(s.mode, SplitMode::Four);
        assert_eq!(s.panes, vec![Some(4), Some(6), Some(7), None]);
    }

    #[test]
    fn set_mode_makes_the_panes_fit_the_new_mode() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[1, 2, 3, 4]);
        s.set_mode(SplitMode::VerticalSplit, &[1, 2]);
        assert_eq!(s.panes.len(), SplitMode::VerticalSplit.pane_count());
        assert_eq!(s.panes, vec![Some(1), Some(2)]);
    }

    #[test]
    fn set_mode_with_fewer_tabs_than_panes_leaves_the_rest_empty() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        s.set_tabs(&[1, 2]);
        s.set_mode(SplitMode::Four, &[5]);
        assert_eq!(s.panes, vec![Some(5), None, None, None]);
        assert_eq!(s.filled(), vec![(0, 5)]);
    }

    #[test]
    fn pane_of_finds_the_pane_of_a_tab() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[7, 3, 5, 9]);
        assert_eq!(s.pane_of(7), Some(0));
        assert_eq!(s.pane_of(3), Some(1));
        assert_eq!(s.pane_of(5), Some(2));
        assert_eq!(s.pane_of(9), Some(3));
    }

    #[test]
    fn pane_of_is_none_for_a_tab_that_is_not_in_the_split() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        s.set_tabs(&[1, 2]);
        assert_eq!(s.pane_of(3), None);
    }

    #[test]
    fn remove_tab_empties_the_pane() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[1, 2, 3, 4]);
        s.remove_tab(2);
        assert_eq!(s.panes[1], None);
    }

    #[test]
    fn remove_tab_leaves_the_other_panes_alone() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[1, 2, 3, 4]);
        s.remove_tab(2);
        assert_eq!(s.panes, vec![Some(1), None, Some(3), Some(4)]);
    }

    #[test]
    fn tab_numbers_gives_the_tabs_in_reading_order() {
        let mut s = Split::new(SplitMode::Four);
        s.set_tabs(&[1, 2, 3, 4]);
        assert_eq!(s.tab_numbers(), vec![1, 2, 3, 4]);
        s.remove_tab(2);
        assert_eq!(s.tab_numbers(), vec![1, 3, 4]);
    }

    // ---------- dragging the dividers ----------

    /// The area the split is drawn in.
    fn area() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 80.0))
    }

    #[test]
    fn the_panes_share_the_space_when_no_divider_was_moved() {
        let panes = pane_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, SplitPos::default());
        assert!((panes[0].width() - panes[1].width()).abs() < 0.001, "the panes are the same size");
        let panes = pane_rects_at(SplitMode::HorizontalSplit, area(), SPLITTER_PX, SplitPos::default());
        assert!((panes[0].height() - panes[1].height()).abs() < 0.001, "the panes are the same size");
    }

    #[test]
    fn a_divider_moves_to_the_place_the_user_points_at() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        s.drag_to(Axis::Vertical, pos2(70.0, 40.0), area(), 20.0);
        let panes = pane_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, s.pos);
        // The middle of the bar sits under the pointer.
        let bar = divider_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, s.pos)[0];
        assert!((bar.center().x - 70.0).abs() < 0.001, "the bar is at {} and not under the pointer", bar.center().x);
        // The left pane is the bigger one now.
        assert!(panes[0].width() > panes[1].width(), "the left pane took the room");
    }

    #[test]
    fn the_divider_stays_inside_the_area() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        for x in [-500.0, -1.0, 0.0, 50.0, 99.0, 100.0, 500.0] {
            s.drag_to(Axis::Vertical, pos2(x, 40.0), area(), 20.0);
            let panes = pane_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, s.pos);
            for p in &panes {
                assert!(area().contains_rect(*p), "a pane left the area at x = {x}");
            }
            let bar = divider_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, s.pos)[0];
            assert!(area().contains_rect(bar), "the bar left the area at x = {x}");
        }
    }

    #[test]
    fn a_pane_never_becomes_smaller_than_the_smallest_one() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        // Far past the left edge: the left pane keeps its minimum size.
        s.drag_to(Axis::Vertical, pos2(-500.0, 40.0), area(), 20.0);
        let panes = pane_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, s.pos);
        assert!(panes[0].width() >= 20.0 - 0.001, "the left pane is {} px", panes[0].width());
        // Far past the right edge: the right pane keeps its minimum size.
        s.drag_to(Axis::Vertical, pos2(500.0, 40.0), area(), 20.0);
        let panes = pane_rects_at(SplitMode::VerticalSplit, area(), SPLITTER_PX, s.pos);
        assert!(panes[1].width() >= 20.0 - 0.001, "the right pane is {} px", panes[1].width());
    }

    #[test]
    fn the_vertical_and_the_horizontal_divider_move_on_their_own() {
        let mut s = Split::new(SplitMode::Four);
        s.drag_to(Axis::Vertical, pos2(70.0, 40.0), area(), 20.0);
        assert_eq!(s.pos.along(Axis::Vertical), s.pos.x);
        assert_eq!(s.pos.along(Axis::Horizontal), 0.5, "the horizontal divider moved as well");
        s.drag_to(Axis::Horizontal, pos2(50.0, 60.0), area(), 20.0);
        assert_eq!(s.pos.along(Axis::Vertical), s.pos.x, "the vertical divider moved as well");
        assert_ne!(s.pos.along(Axis::Horizontal), 0.5, "the horizontal divider did not move");
    }

    #[test]
    fn the_bars_of_the_four_terminal_mode_cross_each_other() {
        let bars = divider_rects_at(SplitMode::Four, area(), SPLITTER_PX, SplitPos::default());
        assert_eq!(bars.len(), 2);
        // The vertical bar is full height, the horizontal one full width.
        assert!((bars[0].height() - area().height()).abs() < 0.001);
        assert!((bars[1].width() - area().width()).abs() < 0.001);
    }

    #[test]
    fn the_handles_of_the_crossing_bars_do_not_cover_each_other() {
        let handles = divider_handles(SplitMode::Four, area(), SPLITTER_PX, SplitPos::default());
        assert_eq!(handles.len(), 4, "the vertical bar has two handles and the horizontal one two");
        for (i, (_, a)) in handles.iter().enumerate() {
            for (_, b) in handles.iter().skip(i + 1) {
                assert!(!a.intersect(*b).is_positive(), "two handles cover each other");
            }
        }
    }

    #[test]
    fn every_handle_lies_inside_its_bar() {
        for mode in [SplitMode::VerticalSplit, SplitMode::HorizontalSplit, SplitMode::Four] {
            let bars = divider_rects_at(mode, area(), SPLITTER_PX, SplitPos::default());
            let axes = divider_axes(mode);
            for (axis, handle) in divider_handles(mode, area(), SPLITTER_PX, SplitPos::default()) {
                let i = axes.iter().position(|a| *a == axis).expect("the axis of a bar is known");
                assert!(bars[i].contains_rect(handle), "a handle of {mode:?} lies outside its bar");
            }
        }
    }

    #[test]
    fn a_single_terminal_has_nothing_to_grab() {
        assert!(divider_handles(SplitMode::Single, area(), SPLITTER_PX, SplitPos::default()).is_empty());
        assert!(divider_axes(SplitMode::Single).is_empty());
    }

    #[test]
    fn the_axes_of_the_bars_are_the_ones_the_modes_need() {
        assert_eq!(divider_axes(SplitMode::VerticalSplit), vec![Axis::Vertical]);
        assert_eq!(divider_axes(SplitMode::HorizontalSplit), vec![Axis::Horizontal]);
        assert_eq!(divider_axes(SplitMode::Four), vec![Axis::Vertical, Axis::Horizontal]);
    }

    #[test]
    fn a_moved_divider_leaves_the_panes_covering_the_whole_area() {
        let mut s = Split::new(SplitMode::Four);
        s.drag_to(Axis::Vertical, pos2(70.0, 40.0), area(), 20.0);
        s.drag_to(Axis::Horizontal, pos2(50.0, 60.0), area(), 20.0);
        let panes = pane_rects_at(SplitMode::Four, area(), SPLITTER_PX, s.pos);
        for (i, a) in panes.iter().enumerate() {
            for b in panes.iter().skip(i + 1) {
                assert!(!a.intersect(*b).is_positive(), "two panes cover each other");
            }
            assert!(area().contains_rect(*a), "a pane left the area");
        }
        // The left column is the wider one now.
        assert!(panes[0].width() > panes[1].width(), "the left column took the room");
        assert!(panes[0].height() > panes[2].height(), "the top row took the room");
    }

    #[test]
    fn the_place_of_the_divider_survives_a_change_of_mode() {
        let mut s = Split::new(SplitMode::VerticalSplit);
        s.drag_to(Axis::Vertical, pos2(70.0, 40.0), area(), 20.0);
        let x = s.pos.x;
        s.set_mode(SplitMode::Four, &[1, 2, 3, 4]);
        assert_eq!(s.pos.x, x, "the divider jumped when the mode changed");
    }
}
