//! Geometry, colour and the cell buffer everything is painted onto.

use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, n: i32) -> Self {
        Self::new(self.x + n, self.y + n, (self.w - 2 * n).max(0), (self.h - 2 * n).max(0))
    }
    /// A `w`×`h` rectangle centred in this one, shrunk to fit if needed.
    pub fn centered(&self, w: i32, h: i32) -> Self {
        let (w, h) = (w.min(self.w), h.min(self.h));
        Self::new(self.x + (self.w - w) / 2, self.y + (self.h - h) / 2, w, h)
    }
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn lerp(&self, to: &Rect, t: f32) -> Rect {
        let l = |a: i32, b: i32| (a as f32 + (b - a) as f32 * t).round() as i32;
        Rect::new(l(self.x, to.x), l(self.y, to.y), l(self.w, to.w), l(self.h, to.h))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Self((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    /// Blend towards `o`: `t = 0` is `self`, `t = 1` is `o`.
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t + 0.5) as u8;
        Rgb(l(self.0, o.0), l(self.1, o.1), l(self.2, o.2))
    }
    pub fn luma(self) -> f32 {
        (0.299 * self.0 as f32 + 0.587 * self.1 as f32 + 0.114 * self.2 as f32) / 255.0
    }
    pub fn dist(self, o: Rgb) -> i32 {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        // Weighted for human sensitivity; cheap and good enough for palette matching.
        2 * d(self.0, o.0) + 4 * d(self.1, o.1) + 3 * d(self.2, o.2)
    }
}

/// Sample a multi-stop gradient at `t` in 0..=1.
pub fn gradient(stops: &[Rgb], t: f32) -> Rgb {
    if stops.len() < 2 {
        return stops.first().copied().unwrap_or_default();
    }
    let p = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (p as usize).min(stops.len() - 2);
    stops[i].mix(stops[i + 1], p - i as f32)
}

pub mod attr {
    pub const BOLD: u8 = 1;
    pub const DIM: u8 = 2;
    pub const ITALIC: u8 = 4;
    pub const UNDERLINE: u8 = 8;
    pub const REVERSE: u8 = 16;
    pub const STRIKE: u8 = 32;
}

/// `bg: None` keeps whatever background is already in the cell.
#[derive(Clone, Copy, Debug, Default)]
pub struct Style {
    pub fg: Rgb,
    pub bg: Option<Rgb>,
    pub attrs: u8,
}

impl Style {
    pub fn fg(fg: Rgb) -> Self {
        Self { fg, bg: None, attrs: 0 }
    }
    pub fn on(mut self, bg: Rgb) -> Self {
        self.bg = Some(bg);
        self
    }
    pub fn bold(mut self) -> Self {
        self.attrs |= attr::BOLD;
        self
    }
    pub fn italic(mut self) -> Self {
        self.attrs |= attr::ITALIC;
        self
    }
}

/// One screen cell. `ch == '\0'` marks the right half of a double-width glyph.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub bg: Rgb,
    pub attrs: u8,
}

impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', fg: Rgb::default(), bg: Rgb::default(), attrs: 0 }
    }
}

pub fn char_width(c: char) -> i32 {
    UnicodeWidthChar::width(c).unwrap_or(0) as i32
}

pub fn text_width(s: &str) -> i32 {
    s.chars().map(char_width).sum()
}

/// Cut `s` to at most `max` columns, ending in `…` when something was removed.
pub fn ellipsize(s: &str, max: i32) -> String {
    if max <= 0 {
        return String::new();
    }
    if text_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = char_width(c);
        if w + cw > max - 1 {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

#[derive(Clone, Default)]
pub struct Buffer {
    pub w: i32,
    pub h: i32,
    pub cells: Vec<Cell>,
}

impl Buffer {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(0), h.max(0));
        Self { w, h, cells: vec![Cell::default(); (w * h) as usize] }
    }
    pub fn resize(&mut self, w: i32, h: i32) {
        if self.w != w || self.h != h {
            *self = Buffer::new(w, h);
        }
    }
    pub fn area(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> Option<&Cell> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        self.cells.get((y * self.w + x) as usize)
    }
    #[inline]
    pub fn get_mut(&mut self, x: i32, y: i32) -> Option<&mut Cell> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        self.cells.get_mut((y * self.w + x) as usize)
    }
    pub fn put(&mut self, x: i32, y: i32, ch: char, st: Style) {
        let wide = char_width(ch) == 2;
        if wide && x + 1 >= self.w {
            return self.put(x, y, ' ', st);
        }
        if let Some(c) = self.get_mut(x, y) {
            c.ch = ch;
            c.fg = st.fg;
            c.attrs = st.attrs;
            if let Some(bg) = st.bg {
                c.bg = bg;
            }
        }
        if wide
            && let Some(c) = self.get_mut(x + 1, y) {
                c.ch = '\0';
                c.fg = st.fg;
                c.attrs = st.attrs;
                if let Some(bg) = st.bg {
                    c.bg = bg;
                }
            }
    }
    /// Draw text, returning the column after the last glyph.
    pub fn text(&mut self, x: i32, y: i32, s: &str, st: Style) -> i32 {
        let mut x = x;
        for c in s.chars() {
            let w = char_width(c);
            if w == 0 {
                continue;
            }
            self.put(x, y, c, st);
            x += w;
        }
        x
    }
    pub fn text_max(&mut self, x: i32, y: i32, max: i32, s: &str, st: Style) -> i32 {
        self.text(x, y, &ellipsize(s, max), st)
    }
    pub fn text_right(&mut self, right: i32, y: i32, s: &str, st: Style) -> i32 {
        let x = right - text_width(s);
        self.text(x, y, s, st);
        x
    }
    pub fn text_center(&mut self, r: Rect, y: i32, s: &str, st: Style) {
        let s = ellipsize(s, r.w);
        self.text(r.x + (r.w - text_width(&s)) / 2, y, &s, st);
    }
    pub fn fill(&mut self, r: Rect, bg: Rgb) {
        for y in r.y.max(0)..r.bottom().min(self.h) {
            for x in r.x.max(0)..r.right().min(self.w) {
                self.cells[(y * self.w + x) as usize] = Cell { ch: ' ', fg: bg, bg, attrs: 0 };
            }
        }
    }
    /// Recolour the background only, keeping the glyphs (selections, hovers).
    pub fn tint(&mut self, r: Rect, bg: Rgb) {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if let Some(c) = self.get_mut(x, y) {
                    c.bg = bg;
                }
            }
        }
    }
    /// Fade an area towards `to` (shadows, modal backdrops).
    pub fn fade(&mut self, r: Rect, to: Rgb, t: f32) {
        for y in r.y.max(0)..r.bottom().min(self.h) {
            for x in r.x.max(0)..r.right().min(self.w) {
                let c = &mut self.cells[(y * self.w + x) as usize];
                c.fg = c.fg.mix(to, t);
                c.bg = c.bg.mix(to, t);
            }
        }
    }
    pub fn hline(&mut self, x: i32, y: i32, w: i32, ch: char, st: Style) {
        for i in 0..w {
            self.put(x + i, y, ch, st);
        }
    }
    pub fn vline(&mut self, x: i32, y: i32, h: i32, ch: char, st: Style) {
        for i in 0..h {
            self.put(x, y + i, ch, st);
        }
    }
    pub fn frame(&mut self, r: Rect, b: &Border, st: Style) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let (x1, y1) = (r.right() - 1, r.bottom() - 1);
        self.hline(r.x + 1, r.y, r.w - 2, b.h, st);
        self.hline(r.x + 1, y1, r.w - 2, b.h, st);
        self.vline(r.x, r.y + 1, r.h - 2, b.v, st);
        self.vline(x1, r.y + 1, r.h - 2, b.v, st);
        self.put(r.x, r.y, b.tl, st);
        self.put(x1, r.y, b.tr, st);
        self.put(r.x, y1, b.bl, st);
        self.put(x1, y1, b.br, st);
    }
    /// Vertical scrollbar thumb for `pos..pos+view` out of `total`.
    #[allow(clippy::too_many_arguments)]
    pub fn scrollbar(&mut self, x: i32, y: i32, h: i32, pos: usize, view: usize, total: usize, track: Rgb, thumb: Rgb) {
        if total <= view || h < 2 {
            return;
        }
        let th = ((h as f32 * view as f32 / total as f32).round() as i32).clamp(1, h - 1);
        let range = (total - view).max(1);
        let ty = ((h - th) as f32 * pos.min(range) as f32 / range as f32).round() as i32;
        for i in 0..h {
            let on = i >= ty && i < ty + th;
            self.put(x, y + i, if on { '┃' } else { '│' }, Style::fg(if on { thumb } else { track }));
        }
    }
}

#[derive(Clone, Copy)]
pub struct Border {
    pub h: char,
    pub v: char,
    pub tl: char,
    pub tr: char,
    pub bl: char,
    pub br: char,
}

const fn border(s: [char; 6]) -> Border {
    Border { h: s[0], v: s[1], tl: s[2], tr: s[3], bl: s[4], br: s[5] }
}

pub const BORDER_STYLES: [&str; 5] = ["rounded", "sharp", "heavy", "double", "ascii"];

pub fn border_style(name: &str) -> Border {
    match name {
        "sharp" => border(['─', '│', '┌', '┐', '└', '┘']),
        "heavy" => border(['━', '┃', '┏', '┓', '┗', '┛']),
        "double" => border(['═', '║', '╔', '╗', '╚', '╝']),
        "ascii" => border(['-', '|', '+', '+', '+', '+']),
        _ => border(['─', '│', '╭', '╮', '╰', '╯']),
    }
}

/// Deterministic per-cell noise in 0..1.
#[inline]
pub fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xff_ffff) as f32 / 16_777_216.0
}

/// Smooth value noise in 0..1.
pub fn noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash2(xi, yi) + (hash2(xi + 1, yi) - hash2(xi, yi)) * sx;
    let b = hash2(xi, yi + 1) + (hash2(xi + 1, yi + 1) - hash2(xi, yi + 1)) * sx;
    a + (b - a) * sy
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Large block digits, three rows high. Used by clocks and the calculator.
pub fn big_glyph(c: char) -> [&'static str; 3] {
    match c {
        '0' => ["█▀█", "█ █", "▀▀▀"],
        '1' => ["▀█ ", " █ ", "▀▀▀"],
        '2' => ["▀▀█", "█▀▀", "▀▀▀"],
        '3' => ["▀▀█", " ▀█", "▀▀▀"],
        '4' => ["█ █", "▀▀█", "  ▀"],
        '5' => ["█▀▀", "▀▀█", "▀▀▀"],
        '6' => ["█▀▀", "█▀█", "▀▀▀"],
        '7' => ["▀▀█", "  █", "  ▀"],
        '8' => ["█▀█", "█▀█", "▀▀▀"],
        '9' => ["█▀█", "▀▀█", "▀▀▀"],
        ':' => ["▄", "▄", " "],
        '-' => ["   ", "▀▀▀", "   "],
        '.' => [" ", " ", "▀"],
        ',' => [" ", " ", "▄"],
        'e' | 'E' => ["█▀▀", "█▀ ", "▀▀▀"],
        _ => [" ", " ", " "],
    }
}

pub fn big_width(s: &str) -> i32 {
    s.chars().map(|c| big_glyph(c)[0].chars().count() as i32 + 1).sum::<i32>() - 1
}

pub fn big_text(b: &mut Buffer, x: i32, y: i32, s: &str, color: impl Fn(i32, i32) -> Rgb) {
    let mut cx = x;
    for c in s.chars() {
        let g = big_glyph(c);
        for (row, line) in g.iter().enumerate() {
            for (col, ch) in line.chars().enumerate() {
                if ch != ' ' {
                    let (px, py) = (cx + col as i32, y + row as i32);
                    b.put(px, py, ch, Style::fg(color(px - x, py - y)));
                }
            }
        }
        cx += g[0].chars().count() as i32 + 1;
    }
}

const SPARK: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// One-character vertical bar for `v` in 0..=1.
pub fn spark(v: f32) -> char {
    SPARK[(v.clamp(0.0, 1.0) * 8.0).round() as usize]
}

/// Horizontal meter with eighth-cell precision.
pub fn meter(b: &mut Buffer, x: i32, y: i32, w: i32, v: f32, on: Rgb, off: Rgb) {
    const PART: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let eighths = (v.clamp(0.0, 1.0) * w as f32 * 8.0).round() as i32;
    for i in 0..w {
        let e = (eighths - i * 8).clamp(0, 8);
        let ch = if e == 8 { '█' } else { PART[e as usize] };
        b.put(x + i, y, ch, Style::fg(on).on(off));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_respects_width() {
        assert_eq!(ellipsize("hello", 5), "hello");
        assert_eq!(ellipsize("hello!", 5), "hell…");
        assert_eq!(text_width(&ellipsize("日本語テキスト", 6)), 5);
        assert_eq!(ellipsize("x", 0), "");
    }

    #[test]
    fn wide_glyph_never_straddles_the_edge() {
        let mut b = Buffer::new(3, 1);
        b.text(0, 0, "a日本", Style::default());
        assert_eq!(b.get(1, 0).unwrap().ch, '日');
        assert_eq!(b.get(2, 0).unwrap().ch, '\0');
        let mut b = Buffer::new(2, 1);
        b.text(0, 0, "a日", Style::default());
        assert_eq!(b.get(1, 0).unwrap().ch, ' ');
    }

    #[test]
    fn drawing_outside_is_ignored() {
        let mut b = Buffer::new(4, 2);
        b.text(-2, 0, "abcdefgh", Style::default());
        b.fill(Rect::new(-5, -5, 100, 100), Rgb(1, 2, 3));
        b.frame(Rect::new(-1, -1, 9, 9), &border_style("rounded"), Style::default());
        assert_eq!(b.cells.len(), 8);
    }
}
