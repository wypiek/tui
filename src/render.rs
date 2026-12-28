//! Host-terminal output: diffs frames and writes the smallest update that works
//! for the colours and glyphs the host supports.

use crate::gfx::{Buffer, Cell, Rgb, attr, char_width};
use crate::tape::Tape;
use crate::theme::Theme;
use std::io::{self, Write};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Depth {
    True,
    C256,
    C16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

pub struct Renderer {
    prev: Buffer,
    full: bool,
    pub depth: Depth,
    /// The Linux virtual console: 512 glyphs at most and a programmable palette.
    pub console: bool,
    palette: [Rgb; 16],
    out: Vec<u8>,
    /// Goes out with the next frame, but is no part of the picture.
    side: Vec<u8>,
    tape: Option<Tape>,
    cursor: Option<(i32, i32, CursorShape)>,
    /// Bytes written by the last flush.
    pub last_bytes: usize,
}

pub fn detect_depth() -> Depth {
    let get = |k: &str| std::env::var(k).unwrap_or_default();
    match get("TUI_COLORS").as_str() {
        "16" => return Depth::C16,
        "256" => return Depth::C256,
        "true" | "truecolor" => return Depth::True,
        _ => {}
    }
    let (ct, term) = (get("COLORTERM"), get("TERM"));
    if term == "linux" {
        Depth::C16
    } else if ct.contains("truecolor") || ct.contains("24bit") || ["direct", "kitty", "ghostty", "alacritty", "foot"].iter().any(|t| term.contains(t)) {
        Depth::True
    } else if term.contains("256") || term.starts_with("xterm") || term.starts_with("tmux") || term.starts_with("screen") {
        Depth::C256
    } else {
        Depth::C16
    }
}

/// Replace glyphs missing from console fonts with ones that are in CP437.
fn console_glyph(c: char) -> char {
    match c {
        '╭' => '┌',
        '╮' => '┐',
        '╰' => '└',
        '╯' => '┘',
        '┃' => '█',
        '▁' | '▂' | '▃' | '▄' => '▄',
        '▅' | '▆' | '▇' => '█',
        '▏' | '▎' | '▍' | '▌' => '▌',
        '▋' | '▊' | '▉' => '█',
        '━' => '═',
        '…' => '~',
        '×' | '✕' => 'x',
        '●' | '◆' | '◉' => '*',
        '○' | '◇' => 'o',
        '•' | '∙' => '·',
        '❯' | '›' | '▸' | '▶' => '>',
        '‹' | '◂' | '◀' => '<',
        '▾' | '▼' => 'v',
        '▴' | '▲' => '^',
        '↑' => '^',
        '↓' => 'v',
        '→' => '>',
        '←' => '<',
        '✓' => '√',
        '—' | '–' => '-',
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        '▣' | '□' => '■',
        c if (c as u32) < 0x100 => c,
        '─'..='╬' | '▀'..='▓' | '■' | '√' | '≈' | '≤' | '≥' | '∞' | 'π' | 'Σ' => c,
        // Braille and other exotica: show density rather than a hole.
        '\u{2801}'..='\u{28ff}' => {
            if (c as u32 & 0xff).count_ones() > 3 { ':' } else { '.' }
        }
        c if char_width(c) == 0 => ' ',
        // Letters outside Latin-1 may well be in the loaded font; let it decide.
        c if c.is_alphanumeric() => c,
        _ => '?',
    }
}

impl Renderer {
    pub fn new(depth: Depth, console: bool) -> Self {
        Self {
            prev: Buffer::new(0, 0),
            full: true,
            depth,
            console,
            palette: [Rgb::default(); 16],
            out: Vec::with_capacity(1 << 16),
            side: vec![],
            tape: None,
            cursor: None,
            last_bytes: 0,
        }
    }

    pub fn invalidate(&mut self) {
        self.full = true;
    }

    /// Someone else is looking now, with a terminal of their own.
    pub fn host(&mut self, colours: &str, console: bool, th: &Theme) {
        self.depth = match colours {
            "true" => Depth::True,
            "256" => Depth::C256,
            _ => Depth::C16,
        };
        self.console = console;
        self.set_theme(th);
    }

    /// Start recording to a file, from a whole picture.
    pub fn record(&mut self, p: &std::path::Path) -> io::Result<()> {
        self.tape = Some(Tape::new(p, self.prev.w, self.prev.h)?);
        self.full = true;
        Ok(())
    }

    /// Stop recording. An error means the end is missing, as on a full disk.
    pub fn stop(&mut self) -> io::Result<()> {
        self.tape.take().map_or(Ok(()), Tape::finish)
    }

    /// Adopt a theme. On 16-colour hosts its palette becomes the match target, and
    /// the Linux console is reprogrammed to show exactly those colours.
    pub fn set_theme(&mut self, t: &Theme) {
        self.palette = t.ansi;
        if self.console {
            self.palette[0] = t.bg;
            self.palette[7] = t.text;
            self.palette[8] = t.border.mix(t.muted, 0.5);
            for (i, c) in self.palette.iter().enumerate() {
                let _ = write!(self.out, "\x1b]P{i:X}{:02x}{:02x}{:02x}", c.0, c.1, c.2);
            }
        }
        self.full = true;
    }

    fn idx16(&self, c: Rgb) -> u8 {
        (0..16u8).min_by_key(|&i| self.palette[i as usize].dist(c)).unwrap_or(7)
    }

    fn idx256(c: Rgb) -> u8 {
        let q = |v: u8| if v < 48 { 0 } else if v < 115 { 1 } else { (v - 35) / 40 };
        let l = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        let (r, g, b) = (q(c.0), q(c.1), q(c.2));
        let cube = Rgb(l(r), l(g), l(b));
        let avg = ((c.0 as u32 + c.1 as u32 + c.2 as u32) / 3) as u8;
        let gi = if avg < 8 { 0 } else { ((avg - 8) / 10).min(23) };
        let gray = Rgb(8 + gi * 10, 8 + gi * 10, 8 + gi * 10);
        if gray.dist(c) < cube.dist(c) { 232 + gi } else { 16 + 36 * r + 6 * g + b }
    }

    fn sgr(&mut self, c: &Cell) {
        let o = &mut self.out;
        o.extend_from_slice(b"\x1b[0");
        for (bit, code) in [
            (attr::BOLD, ";1"),
            (attr::DIM, ";2"),
            (attr::ITALIC, ";3"),
            (attr::UNDERLINE, ";4"),
            (attr::REVERSE, ";7"),
            (attr::STRIKE, ";9"),
        ] {
            if c.attrs & bit != 0 {
                o.extend_from_slice(code.as_bytes());
            }
        }
        match self.depth {
            Depth::True => {
                let _ = write!(o, ";38;2;{};{};{};48;2;{};{};{}m", c.fg.0, c.fg.1, c.fg.2, c.bg.0, c.bg.1, c.bg.2);
            }
            Depth::C256 => {
                let _ = write!(o, ";38;5;{};48;5;{}m", Self::idx256(c.fg), Self::idx256(c.bg));
            }
            Depth::C16 => {
                let (mut f, b) = (self.idx16(c.fg), self.idx16(c.bg));
                if f == b && c.fg != c.bg && c.ch != ' ' {
                    // Two distinct colours collapsed into one; keep the text visible.
                    f = if self.palette[b as usize].luma() < 0.5 { 7 } else { 0 };
                    if f == b {
                        f = 15;
                    }
                }
                let code = |i: u8, base: u8| if i < 8 { base + i } else { base + 60 + i - 8 };
                let _ = write!(self.out, ";{};{}m", code(f, 30), code(b, 40));
            }
        }
    }

    /// Present `next`. `cursor` places the hardware cursor, or hides it.
    pub fn flush(&mut self, next: &mut Buffer, cursor: Option<(i32, i32, CursorShape)>) -> io::Result<()> {
        normalize_wide(next);
        // A window hanging off the edge can have its cursor off the screen too.
        let cursor = cursor.filter(|&(x, y, _)| next.area().contains(x, y));
        if self.full || self.prev.w != next.w || self.prev.h != next.h {
            self.prev = Buffer::new(next.w, next.h);
            // Force every cell to differ.
            self.prev.cells.iter_mut().for_each(|c| c.ch = '\u{1}');
            self.out.extend_from_slice(b"\x1b[0m\x1b[2J");
            self.full = false;
        }
        let start = self.out.len();
        self.out.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
        let head = self.out.len();
        let mut style: Option<(Rgb, Rgb, u8)> = None;
        for y in 0..next.h {
            let mut at: Option<i32> = None;
            let mut x = 0;
            while x < next.w {
                let i = (y * next.w + x) as usize;
                let c = next.cells[i];
                let wide = x + 1 < next.w && next.cells[i + 1].ch == '\0';
                let step = if wide { 2 } else { 1 };
                let same = self.prev.cells[i] == c && (!wide || self.prev.cells[i + 1] == next.cells[i + 1]);
                if same {
                    x += step;
                    continue;
                }
                match at {
                    Some(a) if a == x => {}
                    // Forward gaps on one row: relative moves are the shortest.
                    Some(a) if a < x => {
                        let _ = write!(self.out, "\x1b[{}C", x - a);
                    }
                    _ => {
                        let _ = write!(self.out, "\x1b[{};{}H", y + 1, x + 1);
                    }
                }
                // Blank cells need no foreground, so runs of space stay cheap.
                let blank = c.ch == ' ' && c.attrs & (attr::UNDERLINE | attr::REVERSE | attr::STRIKE) == 0;
                let need = match style {
                    Some((_, bg, a)) if blank => bg != c.bg || a & (attr::UNDERLINE | attr::REVERSE | attr::STRIKE) != 0,
                    Some(s) => s != (c.fg, c.bg, c.attrs),
                    None => true,
                };
                if need {
                    self.sgr(&c);
                    style = Some((c.fg, c.bg, c.attrs));
                }
                let mut ch = if c.ch < ' ' || c.ch == '\u{7f}' { ' ' } else { c.ch };
                if self.console {
                    ch = console_glyph(ch);
                }
                let mut tmp = [0; 4];
                self.out.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                // Terminals disagree about emoji widths, so re-anchor after them.
                at = if wide || (c.ch as u32) > 0x2fff { None } else { Some(x + 1) };
                x += step;
            }
        }
        let changed = self.out.len() != head;
        if !changed && cursor == self.cursor && start == 0 && self.side.is_empty() {
            self.out.clear();
            self.last_bytes = 0;
            return Ok(());
        }
        self.out.extend_from_slice(b"\x1b[0m");
        if let Some((x, y, shape)) = cursor {
            let s = match shape {
                CursorShape::Block => 2,
                CursorShape::Underline => 4,
                CursorShape::Bar => 6,
            };
            if !self.console {
                let _ = write!(self.out, "\x1b[{s} q");
            }
            let _ = write!(self.out, "\x1b[{};{}H\x1b[?25h", y + 1, x + 1);
        }
        self.cursor = cursor;
        self.out.extend_from_slice(b"\x1b[?2026l");
        std::mem::swap(&mut self.prev.cells, &mut next.cells);
        next.cells.clone_from(&self.prev.cells);
        self.last_bytes = self.out.len();
        let mut so = io::stdout().lock();
        let r = so.write_all(&self.side).and_then(|_| so.write_all(&self.out)).and_then(|_| so.flush());
        if let Some(t) = &mut self.tape {
            // A write that fails shows up when the recording is finished.
            let _ = t.add(&self.out, next.w, next.h);
        }
        self.side.clear();
        self.out.clear();
        r
    }

    /// Queue raw bytes (clipboard, title) to go out with the next frame.
    pub fn raw(&mut self, s: &str) {
        self.side.extend_from_slice(s.as_bytes());
    }
}

/// Overlapping windows can cut double-width glyphs in half; blank the orphans.
fn normalize_wide(b: &mut Buffer) {
    for y in 0..b.h {
        let row = (y * b.w) as usize;
        for x in 0..b.w as usize {
            let c = b.cells[row + x];
            if c.ch == '\0' {
                if x == 0 || char_width(b.cells[row + x - 1].ch) != 2 {
                    b.cells[row + x].ch = ' ';
                }
            } else if c.ch > '\u{ff}' && char_width(c.ch) == 2 && (x + 1 >= b.w as usize || b.cells[row + x + 1].ch != '\0') {
                b.cells[row + x].ch = ' ';
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Style;

    #[test]
    fn orphaned_wide_halves_are_blanked() {
        let mut b = Buffer::new(4, 1);
        b.text(0, 0, "日本", Style::default());
        b.put(1, 0, '|', Style::default());
        b.put(2, 0, '|', Style::default());
        normalize_wide(&mut b);
        let s: String = b.cells.iter().map(|c| c.ch).collect();
        assert_eq!(s, " || ");
    }

    #[test]
    fn a_cursor_off_the_screen_is_hidden() {
        let mut r = Renderer::new(Depth::True, false);
        for (x, y, shown) in [(-3, 1, false), (4, 0, false), (0, 2, false), (3, 1, true)] {
            r.flush(&mut Buffer::new(4, 2), Some((x, y, CursorShape::Bar))).unwrap();
            assert_eq!(r.cursor.is_some(), shown, "{x},{y}");
        }
    }

    #[test]
    fn colours_quantise_sensibly() {
        assert_eq!(Renderer::idx256(Rgb(255, 0, 0)), 196);
        assert_eq!(Renderer::idx256(Rgb(255, 255, 255)), 231);
        let mut r = Renderer::new(Depth::C16, false);
        r.set_theme(&crate::theme::get("dusk"));
        assert_eq!(r.idx16(crate::theme::get("dusk").bad), 1);
    }

    #[test]
    fn console_fallbacks_stay_single_width() {
        for c in "╭╮╰╯▁▅▏…×●❯→⣿⠁🦀é".chars() {
            assert_eq!(char_width(console_glyph(c)), 1, "{c}");
        }
    }
}
