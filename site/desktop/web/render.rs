//! Output for the page: the finished cells are packed where JavaScript can read them.

use crate::gfx::{Buffer, Rgb};
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

#[derive(Default)]
pub struct Renderer {
    pub console: bool,
    pub last_bytes: usize,
    /// Per cell: character, foreground with attributes in the top byte, background.
    pub cells: Vec<u32>,
    pub cursor: Option<(i32, i32, CursorShape)>,
    pub frames: u32,
    /// Text the desktop put on the clipboard, for the page to pick up.
    pub raw: String,
    pub theme: Vec<u32>,
}

fn pack(c: Rgb, top: u8) -> u32 {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16 | (top as u32) << 24
}

impl Renderer {
    pub fn invalidate(&mut self) {}
    pub fn set_theme(&mut self, t: &Theme) {
        self.theme = [t.bg, t.surface, t.sel, t.text, t.muted, t.border, t.accent, t.accent2, t.good, t.warn, t.bad, t.sky[0]].map(|c| pack(c, t.light as u8)).to_vec();
    }
    pub fn flush(&mut self, next: &mut Buffer, cursor: Option<(i32, i32, CursorShape)>) -> std::io::Result<()> {
        self.cells.clear();
        self.cells.extend(next.cells.iter().flat_map(|c| [c.ch as u32, pack(c.fg, c.attrs), pack(c.bg, 0)]));
        self.cursor = cursor.filter(|&(x, y, _)| next.area().contains(x, y));
        self.frames = self.frames.wrapping_add(1);
        Ok(())
    }
    pub fn host(&mut self, _: &str, _: bool, t: &Theme) {
        self.set_theme(t);
    }
    pub fn record(&mut self, _: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::other("A web page has nowhere to put it. It works in the real thing"))
    }
    pub fn stop(&mut self) -> std::io::Result<()> {
        Ok(())
    }
    pub fn raw(&mut self, s: &str) {
        self.raw.push_str(s);
    }
}
