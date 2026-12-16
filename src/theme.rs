//! Colours (sampled from the original's window, see MECHANICS.md) and
//! small icons drawn with shapes.

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// The main theme: false = dark (the original's colours, the default),
/// true = light (own design). The colours of the program's frame — panels,
/// lists, dialogs, text — are functions that read it; the terminal keeps its
/// own colours (`TERM_BG()`, `TERM_FG()`, `ansi()`, ... from the palette, see
/// `set_palette`) in both themes, so what programs print stays readable.
static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn set_light(light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// The dark colour, or the light one while the light theme is on.
fn pick(dark: Color32, light: Color32) -> Color32 {
    if is_light() {
        light
    } else {
        dark
    }
}

/// Background of the window: toolbar, sidebar, tab bar.
#[allow(non_snake_case)]
pub fn BG() -> Color32 {
    pick(Color32::from_rgb(0x14, 0x14, 0x14), Color32::from_rgb(0xf3, 0xf3, 0xf3))
}
/// Background of the content area when no terminal fills it (start screen).
#[allow(non_snake_case)]
pub fn CONTENT_BG() -> Color32 {
    pick(TERM_BG(), Color32::from_rgb(0xff, 0xff, 0xff))
}
/// Section headers ("사용자 세션") and rows under the mouse.
#[allow(non_snake_case)]
pub fn HEADER() -> Color32 {
    pick(Color32::from_rgb(0x32, 0x32, 0x32), Color32::from_rgb(0xdd, 0xdd, 0xdd))
}
/// Filled boxes: start screen buttons and rows, dividers.
#[allow(non_snake_case)]
pub fn FRAME() -> Color32 {
    pick(Color32::from_rgb(0x2e, 0x2e, 0x2e), Color32::from_rgb(0xe8, 0xe8, 0xe8))
}
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0x83, 0x00);
pub const TAB_BLUE: Color32 = Color32::from_rgb(0x00, 0x49, 0x89);
#[allow(non_snake_case)]
pub fn TEXT() -> Color32 {
    pick(Color32::from_rgb(0xe8, 0xe8, 0xe8), Color32::from_rgb(0x1e, 0x1e, 0x1e))
}
#[allow(non_snake_case)]
pub fn DIM() -> Color32 {
    pick(Color32::from_rgb(0x9d, 0x9d, 0x9d), Color32::from_rgb(0x5c, 0x5c, 0x5c))
}
/// A tab that is not in front.
#[allow(non_snake_case)]
pub fn TAB_IDLE() -> Color32 {
    pick(Color32::from_rgb(0x3c, 0x3c, 0x3c), Color32::from_rgb(0xdc, 0xdc, 0xdc))
}
/// The title of a tab that is not in front.
#[allow(non_snake_case)]
pub fn TAB_IDLE_TEXT() -> Color32 {
    pick(Color32::from_rgb(0x9a, 0x9a, 0x9a), Color32::from_rgb(0x60, 0x60, 0x60))
}
/// The bar on top of the tab in front: orange while this window has the
/// focus, grey while another program has it, so the two states differ.
pub fn tab_accent(window_focused: bool) -> Color32 {
    if window_focused {
        ACCENT
    } else {
        Color32::from_rgb(0x80, 0x80, 0x80)
    }
}
/// Thin lines: tab outlines, the line under the tab bar.
#[allow(non_snake_case)]
pub fn BORDER() -> Color32 {
    pick(Color32::from_rgb(0x5a, 0x5a, 0x5a), Color32::from_rgb(0xb4, 0xb4, 0xb4))
}
/// A panel a bit apart from the window: the find bar, the file list header.
#[allow(non_snake_case)]
pub fn PANEL() -> Color32 {
    pick(Color32::from_rgb(0x24, 0x24, 0x24), Color32::from_rgb(0xea, 0xea, 0xea))
}
/// Background of dialogs.
#[allow(non_snake_case)]
pub fn WINDOW() -> Color32 {
    pick(Color32::from_rgb(0x24, 0x24, 0x24), Color32::from_rgb(0xfa, 0xfa, 0xfa))
}
/// Background of input boxes.
#[allow(non_snake_case)]
pub fn FIELD() -> Color32 {
    pick(Color32::from_rgb(0x0e, 0x0e, 0x0e), Color32::from_rgb(0xff, 0xff, 0xff))
}
/// Outline of buttons and input boxes.
#[allow(non_snake_case)]
pub fn WIDGET_STROKE() -> Color32 {
    pick(Color32::from_rgb(0x50, 0x50, 0x50), Color32::from_rgb(0xbd, 0xbd, 0xbd))
}
/// Error messages.
#[allow(non_snake_case)]
pub fn ERROR() -> Color32 {
    pick(Color32::from_rgb(0xff, 0x70, 0x70), Color32::from_rgb(0xc6, 0x28, 0x28))
}
/// Warnings and their box.
#[allow(non_snake_case)]
pub fn WARN() -> Color32 {
    pick(Color32::from_rgb(0xe0, 0xb0, 0x20), Color32::from_rgb(0x8a, 0x5a, 0x00))
}
#[allow(non_snake_case)]
pub fn WARN_BG() -> Color32 {
    pick(Color32::from_rgb(0x2a, 0x22, 0x0d), Color32::from_rgb(0xff, 0xf4, 0xd6))
}
/// Good news (a test that passed, a host key that matches).
#[allow(non_snake_case)]
pub fn OK() -> Color32 {
    pick(Color32::from_rgb(0x9c, 0xd6, 0x5a), Color32::from_rgb(0x2e, 0x7d, 0x32))
}
/// Hint text in an empty input box ("서버 이름 또는 IP 주소"): fainter than
/// `DIM`, so it never reads as a value that was typed (own design).
#[allow(non_snake_case)]
pub fn HINT() -> Color32 {
    pick(Color32::from_rgb(0x6a, 0x6a, 0x6a), Color32::from_rgb(0xa0, 0xa0, 0xa0))
}
pub const SCROLL_THUMB: Color32 = Color32::from_rgb(0x9d, 0x9d, 0x9d);
pub const FOLDER: Color32 = Color32::from_rgb(0xd4, 0xa0, 0x17);
pub const ROW_SEL: Color32 = Color32::from_rgb(0x00, 0x49, 0x89);

/// The colours of one terminal palette: the text, the cursor, the selection and
/// the 16 ANSI colours. Each colour is an "R, G, B" triple.
struct PaletteColors {
    bg: (u8, u8, u8),
    fg: (u8, u8, u8),
    cursor: (u8, u8, u8),
    selection: (u8, u8, u8),
    ansi: [(u8, u8, u8); 16],
}

/// The colour set the terminal draws with. It changes only what the terminal
/// shows; the frame's colours (`BG()`, `TEXT()`, ...) do not change with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    /// The original's default palette (also the look of PuTTY).
    PuTTY,
    Solarized,
    Dracula,
    OneDark,
    Tango,
}

impl Palette {
    pub const ALL: [Palette; 5] = [Palette::PuTTY, Palette::Solarized, Palette::Dracula, Palette::OneDark, Palette::Tango];

    /// The name shown in the settings window.
    pub fn label(self) -> &'static str {
        match self {
            Palette::PuTTY => "PuTTY (기본)",
            Palette::Solarized => "Solarized Dark",
            Palette::Dracula => "Dracula",
            Palette::OneDark => "One Dark",
            Palette::Tango => "Tango",
        }
    }

    /// The name saved in `settings.json`.
    pub fn key(self) -> &'static str {
        match self {
            Palette::PuTTY => "putty",
            Palette::Solarized => "solarized",
            Palette::Dracula => "dracula",
            Palette::OneDark => "onedark",
            Palette::Tango => "tango",
        }
    }

    /// The palette saved under `k`. An unknown name gives PuTTY.
    pub fn from_key(k: &str) -> Palette {
        Palette::ALL.into_iter().find(|p| p.key() == k).unwrap_or(Palette::PuTTY)
    }

    fn colors(self) -> &'static PaletteColors {
        match self {
            Palette::PuTTY => &PUTTY,
            Palette::Solarized => &SOLARIZED,
            Palette::Dracula => &DRACULA,
            Palette::OneDark => &ONE_DARK,
            Palette::Tango => &TANGO,
        }
    }
}

/// The original's default palette, the values the rebuild has always used. The
/// text, background and cursor are the "ForegroundColour=236,236,236" (string
/// 0x8f4320), "BackgroundColour=30,30,30" (0x8f4334) and "CursorColour=180,180,192"
/// (0x8f4344) strings of its default table; the selection is the rebuild's own
/// choice. The 16 colours are the "R,G,B" strings of the table (0x8f40f0-0x8f4280),
/// in the standard ANSI index order that a terminal expects: 0 Black, 1 Red,
/// 2 Green, 3 Yellow, 4 Blue, 5 Magenta, 6 Cyan, 7 White, and the same eight
/// again in bold form at 8..16.
static PUTTY: PaletteColors = PaletteColors {
    bg: (30, 30, 30),
    fg: (236, 236, 236),
    cursor: (180, 180, 192),
    selection: (38, 79, 120),
    ansi: [
        (30, 30, 30),    // 0  Black
        (255, 96, 96),   // 1  Red
        (14, 177, 108),  // 2  Green
        (190, 190, 18),  // 3  Yellow
        (18, 150, 190),  // 4  Blue
        (255, 77, 255),  // 5  Magenta
        (84, 204, 239),  // 6  Cyan
        (204, 204, 204), // 7  White
        (128, 128, 128), // 8  BoldBlack
        (255, 128, 128), // 9  BoldRed
        (24, 237, 147),  // 10 BoldGreen
        (222, 220, 18),  // 11 BoldYellow
        (27, 186, 233),  // 12 BoldBlue
        (255, 125, 255), // 13 BoldMagenta
        (142, 221, 244), // 14 BoldCyan
        (204, 204, 204), // 15 BoldWhite
    ],
};

/// Ethan Schoonover's Solarized Dark (the usual base03/base0/base1/base02
/// values, with the 16 colours of the Solarized xterm mapping).
static SOLARIZED: PaletteColors = PaletteColors {
    bg: (0, 43, 54),
    fg: (131, 148, 150),
    cursor: (147, 161, 161),
    selection: (7, 54, 66),
    ansi: [
        (7, 54, 66),     // 0  base02
        (220, 50, 47),   // 1  red
        (133, 153, 0),   // 2  green
        (181, 137, 0),   // 3  yellow
        (38, 139, 210),  // 4  blue
        (211, 54, 130),  // 5  magenta
        (42, 161, 152),  // 6  cyan
        (238, 232, 213), // 7  base2
        (0, 43, 54),     // 8  base03
        (203, 75, 22),   // 9  orange
        (88, 110, 117),  // 10 base01
        (101, 123, 131), // 11 base00
        (131, 148, 150), // 12 base0
        (108, 113, 196), // 13 violet
        (147, 161, 161), // 14 base1
        (253, 246, 227), // 15 base3
    ],
};

/// Dracula's official colours.
static DRACULA: PaletteColors = PaletteColors {
    bg: (40, 42, 54),
    fg: (248, 248, 242),
    cursor: (248, 248, 242),
    selection: (68, 71, 90),
    ansi: [
        (33, 34, 44),    // 0  black
        (255, 85, 85),   // 1  red
        (80, 250, 123),  // 2  green
        (241, 250, 140), // 3  yellow
        (189, 147, 249), // 4  blue
        (255, 121, 198), // 5  magenta
        (139, 233, 253), // 6  cyan
        (248, 248, 242), // 7  white
        (98, 114, 164),  // 8  bright black
        (255, 110, 110), // 9  bright red
        (105, 255, 148), // 10 bright green
        (255, 255, 165), // 11 bright yellow
        (214, 172, 255), // 12 bright blue
        (255, 146, 223), // 13 bright magenta
        (164, 255, 255), // 14 bright cyan
        (255, 255, 255), // 15 bright white
    ],
};

/// Atom's One Dark colours, as used by the usual One Dark terminal themes.
static ONE_DARK: PaletteColors = PaletteColors {
    bg: (40, 44, 52),
    fg: (171, 178, 191),
    cursor: (82, 139, 255),
    selection: (62, 68, 81),
    ansi: [
        (40, 44, 52),    // 0  black
        (224, 108, 117), // 1  red
        (152, 195, 121), // 2  green
        (229, 192, 123), // 3  yellow
        (97, 175, 239),  // 4  blue
        (198, 120, 221), // 5  magenta
        (86, 182, 194),  // 6  cyan
        (171, 178, 191), // 7  white
        (92, 99, 112),   // 8  bright black
        (224, 108, 117), // 9  bright red
        (152, 195, 121), // 10 bright green
        (229, 192, 123), // 11 bright yellow
        (97, 175, 239),  // 12 bright blue
        (198, 120, 221), // 13 bright magenta
        (86, 182, 194),  // 14 bright cyan
        (255, 255, 255), // 15 bright white
    ],
};

/// The Tango palette, as GNOME Terminal's Tango scheme uses it.
static TANGO: PaletteColors = PaletteColors {
    bg: (46, 52, 54),
    fg: (211, 215, 207),
    cursor: (211, 215, 207),
    selection: (52, 101, 164),
    ansi: [
        (46, 52, 54),    // 0  black
        (204, 0, 0),     // 1  red
        (78, 154, 6),    // 2  green
        (196, 160, 0),   // 3  yellow
        (52, 101, 164),  // 4  blue
        (117, 80, 123),  // 5  magenta
        (6, 152, 154),   // 6  cyan
        (211, 215, 207), // 7  white
        (85, 87, 83),    // 8  bright black
        (239, 41, 41),   // 9  bright red
        (138, 226, 52),  // 10 bright green
        (252, 233, 79),  // 11 bright yellow
        (114, 159, 207), // 12 bright blue
        (173, 127, 168), // 13 bright magenta
        (52, 226, 226),  // 14 bright cyan
        (238, 238, 236), // 15 bright white
    ],
};

/// The palette the terminal draws with, as its index in `Palette::ALL`.
static PALETTE: AtomicU8 = AtomicU8::new(0);

/// Chooses the terminal's palette. It applies to the terminals on the next
/// frame.
pub fn set_palette(p: Palette) {
    PALETTE.store(p as u8, Ordering::Relaxed);
}

/// The palette the terminal draws with. PuTTY until `set_palette` changes it.
pub fn palette() -> Palette {
    let i = PALETTE.load(Ordering::Relaxed) as usize;
    Palette::ALL.get(i).copied().unwrap_or(Palette::PuTTY)
}

fn rgb(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// The terminal's background, in the current palette.
#[allow(non_snake_case)]
pub fn TERM_BG() -> Color32 {
    rgb(palette().colors().bg)
}
/// The colour of the text in the terminal, in the current palette.
#[allow(non_snake_case)]
pub fn TERM_FG() -> Color32 {
    rgb(palette().colors().fg)
}
/// The colour of the cursor, in the current palette.
#[allow(non_snake_case)]
pub fn CURSOR() -> Color32 {
    rgb(palette().colors().cursor)
}
/// The background of selected text, in the current palette.
#[allow(non_snake_case)]
pub fn SELECTION() -> Color32 {
    rgb(palette().colors().selection)
}
/// ANSI colour `i` (0..16) in the current palette.
pub fn ansi(i: usize) -> Color32 {
    rgb(palette().colors().ansi[i])
}

fn idx_color(i: u8) -> Color32 {
    match i {
        0..=15 => ansi(i as usize),
        16..=231 => {
            let n = i - 16;
            let lv = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(lv(n / 36), lv((n / 6) % 6), lv(n % 6))
        }
        _ => {
            let g = 8 + (i - 232) * 10;
            Color32::from_rgb(g, g, g)
        }
    }
}

/// Resolves a cell colour in the current palette. Background "default" is
/// transparent (the view's fill shows).
pub fn term_color(c: vt100::Color, fg: bool, bold: bool) -> Color32 {
    match c {
        vt100::Color::Default => {
            if fg {
                if bold {
                    Color32::WHITE
                } else {
                    TERM_FG()
                }
            } else {
                Color32::TRANSPARENT
            }
        }
        vt100::Color::Idx(i) => {
            let i = if fg && bold && i < 8 { i + 8 } else { i };
            idx_color(i)
        }
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Session,
    Star,
    Sftp,
    Sidebar,
    Gear,
    Help,
    Exit,
    Terminal,
    House,
    Plus,
    Up,
    Refresh,
    HomeFolder,
    NewFolder,
    Download,
    Upload,
    Delete,
    Rename,
    Folder,
    File,
    Ssh,
    Explorer,
    Split,
    MultiExec,
    /// A serial port session: the D-shaped plug of a serial cable.
    Serial,
}

fn arrow(p: &Painter, from: Pos2, to: Pos2, color: Color32, w: f32) {
    let st = Stroke::new(w, color);
    p.line_segment([from, to], st);
    let dir = (to - from).normalized();
    let side = vec2(-dir.y, dir.x);
    let h = w * 2.6;
    p.line_segment([to, to - dir * h + side * h], st);
    p.line_segment([to, to - dir * h - side * h], st);
}

pub fn draw_icon(p: &Painter, icon: Icon, r: Rect) {
    let c = r.center();
    let s = r.width().min(r.height());
    let u = s / 16.0;
    let at = |x: f32, y: f32| pos2(r.min.x + x * u + (r.width() - s) / 2.0, r.min.y + y * u + (r.height() - s) / 2.0);
    let rr = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    match icon {
        Icon::Session => {
            p.rect_filled(rr(1.0, 2.0, 15.0, 11.5), 1.5 * u, Color32::from_rgb(0x3a, 0x7b, 0xd5));
            p.rect_filled(rr(2.5, 3.5, 13.5, 10.0), 0.5 * u, Color32::from_rgb(0xbf, 0xe3, 0xff));
            p.circle_filled(at(10.5, 6.5), 2.2 * u, Color32::from_rgb(0xe0, 0x3a, 0x3a));
            p.circle_filled(at(6.0, 7.5), 1.8 * u, Color32::from_rgb(0x3c, 0xb0, 0x44));
            p.rect_filled(rr(6.0, 11.5, 10.0, 13.5), 0.0, Color32::from_rgb(0x70, 0x70, 0x70));
            p.rect_filled(rr(4.0, 13.5, 12.0, 14.8), 0.5 * u, Color32::from_rgb(0x90, 0x90, 0x90));
        }
        Icon::Star => {
            let mut pts = Vec::new();
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { 7.2 * u } else { 3.0 * u };
                pts.push(c + vec2(a.cos(), a.sin()) * rad);
            }
            // star = 5 triangles around a pentagon
            for i in 0..5 {
                let tip = pts[i * 2];
                let l = pts[(i * 2 + 9) % 10];
                let rgt = pts[i * 2 + 1];
                p.add(Shape::convex_polygon(vec![tip, rgt, c, l], Color32::from_rgb(0xf6, 0xc4, 0x1b), Stroke::NONE));
            }
        }
        Icon::Sftp => {
            p.circle_filled(c, 7.0 * u, ACCENT);
            p.circle_stroke(c, 7.0 * u, Stroke::new(1.0f32, Color32::from_rgb(0xff, 0xc0, 0x60)));
            arrow(p, at(5.0, 10.5), at(10.5, 5.0), Color32::WHITE, 1.4 * u);
        }
        Icon::Sidebar => {
            p.rect_filled(rr(1.0, 2.0, 15.0, 14.0), 1.0 * u, Color32::from_rgb(0x3a, 0x7b, 0xd5));
            p.rect_filled(rr(2.5, 4.5, 6.0, 12.5), 0.0, Color32::from_rgb(0xbf, 0xe3, 0xff));
            p.rect_filled(rr(7.0, 4.5, 13.5, 12.5), 0.0, Color32::from_rgb(0x20, 0x30, 0x40));
            p.circle_filled(at(11.0, 8.0), 1.8 * u, Color32::from_rgb(0xff, 0xd0, 0x80));
        }
        Icon::Gear => {
            let col = Color32::from_rgb(0x3a, 0x8b, 0xe5);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 4.0 * u, c + d * 7.2 * u], Stroke::new(2.4 * u, col));
            }
            p.circle_filled(c, 5.0 * u, col);
            p.circle_filled(c, 2.0 * u, BG());
        }
        Icon::Help => {
            p.circle_filled(c, 7.5 * u, Color32::from_rgb(0x1e, 0x88, 0xe5));
            p.text(c + vec2(0.0, 0.5 * u), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(12.0 * u), Color32::WHITE);
        }
        Icon::Exit => {
            p.circle_filled(c, 7.5 * u, Color32::from_rgb(0xe5, 0x39, 0x35));
            let w = Stroke::new(1.6 * u, Color32::WHITE);
            p.add(Shape::Path(egui::epaint::PathShape::line(
                (0..=20)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + 0.6 + i as f32 * (2.0 * std::f32::consts::PI - 1.2) / 20.0;
                        c + vec2(a.cos(), a.sin()) * 4.3 * u
                    })
                    .collect(),
                w,
            )));
            p.line_segment([at(8.0, 2.8), at(8.0, 8.0)], w);
        }
        Icon::Terminal => {
            p.rect_filled(rr(1.0, 2.5, 15.0, 13.5), 1.5 * u, Color32::from_rgb(0x20, 0x20, 0x20));
            p.rect_stroke(rr(1.0, 2.5, 15.0, 13.5), 1.5 * u, Stroke::new(1.0f32, DIM()), egui::StrokeKind::Inside);
            let g = Stroke::new(1.5 * u, Color32::from_rgb(0x50, 0xd0, 0x60));
            p.line_segment([at(3.5, 5.5), at(6.5, 8.0)], g);
            p.line_segment([at(6.5, 8.0), at(3.5, 10.5)], g);
            p.line_segment([at(8.0, 11.0), at(12.5, 11.0)], g);
        }
        Icon::House => {
            let col = Color32::from_rgb(0xe0, 0xe0, 0xe0);
            p.add(Shape::convex_polygon(vec![at(8.0, 1.5), at(15.0, 8.0), at(1.0, 8.0)], Color32::from_rgb(0xe5, 0x5a, 0x3a), Stroke::NONE));
            p.rect_filled(rr(3.0, 8.0, 13.0, 14.5), 0.0, col);
            p.rect_filled(rr(6.8, 10.0, 9.2, 14.5), 0.0, Color32::from_rgb(0x8a, 0x5a, 0x2a));
        }
        Icon::Plus => {
            let w = Stroke::new(1.8 * u, TEXT());
            p.line_segment([at(8.0, 3.0), at(8.0, 13.0)], w);
            p.line_segment([at(3.0, 8.0), at(13.0, 8.0)], w);
        }
        Icon::Up => {
            p.rect_filled(rr(1.0, 4.0, 15.0, 14.0), 1.0 * u, FOLDER);
            arrow(p, at(8.0, 12.5), at(8.0, 5.0), Color32::from_rgb(0x20, 0x60, 0xc0), 1.6 * u);
        }
        Icon::Refresh => {
            let col = Color32::from_rgb(0x4c, 0xc0, 0x4c);
            p.circle_stroke(c, 5.5 * u, Stroke::new(2.0 * u, col));
            p.add(Shape::convex_polygon(vec![at(12.0, 1.5), at(15.0, 6.0), at(10.0, 6.0)], col, Stroke::NONE));
        }
        Icon::HomeFolder => {
            p.rect_filled(rr(1.0, 4.0, 15.0, 14.0), 1.0 * u, FOLDER);
            p.add(Shape::convex_polygon(vec![at(8.0, 5.5), at(12.0, 9.0), at(4.0, 9.0)], Color32::WHITE, Stroke::NONE));
            p.rect_filled(rr(5.5, 9.0, 10.5, 12.5), 0.0, Color32::WHITE);
        }
        Icon::NewFolder => {
            folder(p, rr(1.0, 3.0, 15.0, 14.0));
            let w = Stroke::new(1.6 * u, Color32::from_rgb(0x30, 0xa0, 0x30));
            p.line_segment([at(12.0, 1.0), at(12.0, 7.0)], w);
            p.line_segment([at(9.0, 4.0), at(15.0, 4.0)], w);
        }
        Icon::Download => {
            arrow(p, at(8.0, 1.5), at(8.0, 11.0), Color32::from_rgb(0x2a, 0x8a, 0xe8), 1.8 * u);
            p.line_segment([at(2.5, 14.0), at(13.5, 14.0)], Stroke::new(1.8 * u, Color32::from_rgb(0x2a, 0x8a, 0xe8)));
        }
        Icon::Upload => {
            arrow(p, at(8.0, 12.0), at(8.0, 2.5), Color32::from_rgb(0x4c, 0xc0, 0x4c), 1.8 * u);
            p.line_segment([at(2.5, 14.0), at(13.5, 14.0)], Stroke::new(1.8 * u, Color32::from_rgb(0x4c, 0xc0, 0x4c)));
        }
        Icon::Delete => {
            p.circle_filled(c, 6.5 * u, Color32::from_rgb(0xd0, 0x30, 0x30));
            let w = Stroke::new(1.6 * u, Color32::WHITE);
            p.line_segment([at(5.5, 5.5), at(10.5, 10.5)], w);
            p.line_segment([at(10.5, 5.5), at(5.5, 10.5)], w);
        }
        Icon::Rename => {
            p.rect_filled(rr(2.0, 4.0, 14.0, 12.0), 1.0 * u, Color32::from_rgb(0x6a, 0x4a, 0xc8));
            p.text(c, egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(9.0 * u), Color32::WHITE);
        }
        Icon::Folder => folder(p, rr(1.0, 3.0, 15.0, 14.0)),
        Icon::File => {
            p.rect_filled(rr(3.0, 1.5, 13.0, 14.5), 0.5 * u, Color32::from_rgb(0xb8, 0xb8, 0xb8));
            p.rect_filled(rr(4.0, 2.5, 12.0, 13.5), 0.0, Color32::from_rgb(0x70, 0x70, 0x70));
        }
        Icon::Ssh => {
            p.rect_filled(rr(1.0, 2.5, 15.0, 13.5), 1.5 * u, Color32::from_rgb(0x20, 0x40, 0x60));
            let g = Stroke::new(1.4 * u, Color32::from_rgb(0xff, 0xc8, 0x40));
            p.circle_stroke(at(5.5, 8.0), 2.5 * u, g);
            p.line_segment([at(8.0, 8.0), at(13.5, 8.0)], g);
            p.line_segment([at(12.0, 8.0), at(12.0, 10.5)], g);
        }
        Icon::Explorer => {
            folder(p, rr(1.0, 3.0, 15.0, 14.0));
            p.circle_stroke(at(9.5, 9.0), 2.5 * u, Stroke::new(1.3 * u, Color32::WHITE));
            p.line_segment([at(11.3, 10.8), at(13.5, 13.0)], Stroke::new(1.3 * u, Color32::WHITE));
        }
        Icon::Split => {
            // A window cut in two: the original's "Split" button.
            p.rect_filled(rr(1.5, 3.0, 14.5, 13.0), 1.0 * u, Color32::from_rgb(0x1e, 0x1e, 0x1e));
            p.rect_stroke(rr(1.5, 3.0, 14.5, 13.0), 1.0 * u, Stroke::new(1.1f32, DIM()), egui::StrokeKind::Inside);
            p.line_segment([at(8.0, 3.0), at(8.0, 13.0)], Stroke::new(1.3 * u, Color32::from_rgb(0xb0, 0xb0, 0xb0)));
        }
        Icon::MultiExec => multi_exec_icon(p, r, false),
        Icon::Serial => {
            // A D-sub plug: wider at the top, with two rows of pins.
            let shell = Color32::from_rgb(0x20, 0x40, 0x60);
            let pts = vec![at(1.0, 4.0), at(15.0, 4.0), at(13.0, 12.5), at(3.0, 12.5)];
            p.add(egui::Shape::convex_polygon(pts, shell, Stroke::new(1.0 * u, Color32::from_rgb(0x9a, 0xb8, 0xd8))));
            let pin = Color32::from_rgb(0xff, 0xc8, 0x40);
            for i in 0..5 {
                p.circle_filled(at(3.6 + i as f32 * 2.2, 6.8), 0.85 * u, pin);
            }
            for i in 0..4 {
                p.circle_filled(at(4.7 + i as f32 * 2.2, 9.8), 0.85 * u, pin);
            }
        }
    }
}

/// One terminal on the left and three on the right: what is typed goes from
/// the first one to all the others. This is the original's "MultiExec" button.
///
/// `on` says the multi-execution mode is on. The icon is then drawn in the
/// accent colour, so the button shows that the mode is running.
fn multi_exec_icon(p: &Painter, r: Rect, on: bool) {
    let s = r.width().min(r.height());
    let u = s / 16.0;
    let at = |x: f32, y: f32| pos2(r.min.x + x * u + (r.width() - s) / 2.0, r.min.y + y * u + (r.height() - s) / 2.0);
    let rr = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    let tint = if on { ACCENT } else { Color32::from_rgb(0x9a, 0x9a, 0x9a) };
    p.rect_filled(rr(0.5, 5.5, 4.5, 10.5), 0.6 * u, tint);
    let link = Stroke::new(1.0 * u, tint);
    for (top, bottom) in [(1.0, 4.5), (5.5, 9.5), (10.0, 13.0)] {
        p.rect_stroke(
            rr(10.5, top, 15.0, bottom),
            0.6 * u,
            Stroke::new(1.0f32, Color32::from_rgb(0xc0, 0xc0, 0xc0)),
            egui::StrokeKind::Inside,
        );
        let mid = (top + bottom) / 2.0;
        p.line_segment([at(4.5, 8.0), at(10.5, mid)], link);
    }
}

/// Draws an icon in the accent colour, for a button that is switched on.
pub fn draw_icon_on(p: &Painter, icon: Icon, r: Rect) {
    match icon {
        Icon::MultiExec => multi_exec_icon(p, r, true),
        _ => draw_icon(p, icon, r),
    }
}

fn folder(p: &Painter, r: Rect) {
    let h = r.height();
    let tab = Rect::from_min_size(r.min, vec2(r.width() * 0.45, h * 0.3));
    p.rect_filled(tab, 1.0, Color32::from_rgb(0xb0, 0x80, 0x10));
    p.rect_filled(Rect::from_min_max(pos2(r.min.x, r.min.y + h * 0.18), r.max), 1.0, FOLDER);
}

/// Held by a test that switches the palette, and by a test that reads the
/// terminal colours while another test may switch them. The palette is one
/// value for the whole program and the tests run in parallel.
#[cfg(test)]
pub static PALETTE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn palette_lock() -> std::sync::MutexGuard<'static, ()> {
        PALETTE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The PuTTY palette must still hold the values of the old constants.
    #[test]
    fn putty_palette_equals_the_old_constants() {
        let c = Palette::PuTTY.colors();
        assert_eq!(c.bg, (0x1e, 0x1e, 0x1e));
        assert_eq!(c.fg, (0xec, 0xec, 0xec));
        assert_eq!(c.cursor, (0xb4, 0xb4, 0xc0));
        assert_eq!(c.selection, (0x26, 0x4f, 0x78));
        assert_eq!(
            c.ansi,
            [
                (30, 30, 30),
                (255, 96, 96),
                (14, 177, 108),
                (190, 190, 18),
                (18, 150, 190),
                (255, 77, 255),
                (84, 204, 239),
                (204, 204, 204),
                (128, 128, 128),
                (255, 128, 128),
                (24, 237, 147),
                (222, 220, 18),
                (27, 186, 233),
                (255, 125, 255),
                (142, 221, 244),
                (204, 204, 204),
            ]
        );
    }

    #[test]
    fn palette_keys_round_trip_and_an_unknown_key_is_putty() {
        for p in Palette::ALL {
            assert_eq!(Palette::from_key(p.key()), p);
            assert!(!p.label().is_empty());
        }
        assert_eq!(Palette::from_key("nope"), Palette::PuTTY);
        assert_eq!(Palette::from_key(""), Palette::PuTTY);
        let keys: Vec<&str> = Palette::ALL.iter().map(|p| p.key()).collect();
        assert_eq!(keys, ["putty", "solarized", "dracula", "onedark", "tango"]);
    }

    /// The only test that switches the palette. It puts PuTTY back at the end,
    /// also when an assertion fails.
    #[test]
    fn switching_the_palette_changes_what_the_terminal_draws() {
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                set_palette(Palette::PuTTY);
            }
        }
        let _lock = palette_lock();
        let _back = Back;

        assert_eq!(palette(), Palette::PuTTY);
        assert_eq!(TERM_BG(), Color32::from_rgb(0x1e, 0x1e, 0x1e));

        set_palette(Palette::Dracula);
        assert_eq!(palette(), Palette::Dracula);
        assert_eq!(TERM_BG(), Color32::from_rgb(40, 42, 54));
        assert_eq!(TERM_FG(), Color32::from_rgb(248, 248, 242));
        assert_eq!(CURSOR(), Color32::from_rgb(248, 248, 242));
        assert_eq!(SELECTION(), Color32::from_rgb(68, 71, 90));
        assert_eq!(ansi(1), Color32::from_rgb(255, 85, 85));
        assert_eq!(term_color(vt100::Color::Idx(1), true, false), ansi(1));
        assert_eq!(term_color(vt100::Color::Idx(1), true, true), ansi(9));
        assert_eq!(term_color(vt100::Color::Default, true, false), TERM_FG());
        assert_eq!(term_color(vt100::Color::Default, false, false), Color32::TRANSPARENT);

        set_palette(Palette::Solarized);
        assert_eq!(TERM_BG(), Color32::from_rgb(0, 43, 54));
        assert_eq!(ansi(4), Color32::from_rgb(38, 139, 210));

        set_palette(Palette::PuTTY);
        assert_eq!(TERM_BG(), Color32::from_rgb(0x1e, 0x1e, 0x1e));
    }
}
