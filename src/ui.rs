//! Small widgets shared by the shell and the built-in apps.

use crate::gfx::*;
use crate::keys::{ALT, CTRL};
use crate::theme::Theme;
use crossterm::event::{KeyCode, KeyEvent};

/// A single-line text field.
#[derive(Default, Clone)]
pub struct Input {
    pub text: String,
    /// Cursor as a byte offset on a char boundary.
    cur: usize,
}

impl Input {
    pub fn new(s: &str) -> Self {
        Self { text: s.to_string(), cur: s.len() }
    }
    pub fn clear(&mut self) {
        *self = Input::default();
    }
    /// Put the cursor before the extension, for renames.
    pub fn before_extension(mut self) -> Self {
        if let Some(i) = self.text.rfind('.').filter(|i| *i > 0) {
            self.cur = i;
        }
        self
    }
    fn left(&self) -> usize {
        self.text[..self.cur].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }
    fn word_left(&self) -> usize {
        let t = self.text[..self.cur].trim_end();
        t.rfind(|c: char| c.is_whitespace() || c == '/').map(|i| i + 1).unwrap_or(0)
    }
    /// Handle an editing key. Returns true when the key was used.
    pub fn key(&mut self, k: &KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(CTRL);
        match k.code {
            KeyCode::Char('u') if ctrl => {
                self.text.drain(..self.cur);
                self.cur = 0;
            }
            KeyCode::Char('w') if ctrl => {
                let l = self.word_left();
                self.text.drain(l..self.cur);
                self.cur = l;
            }
            KeyCode::Char('a') if ctrl => self.cur = 0,
            KeyCode::Char('e') if ctrl => self.cur = self.text.len(),
            KeyCode::Char(c) if !ctrl && !k.modifiers.contains(ALT) => {
                self.text.insert(self.cur, c);
                self.cur += c.len_utf8();
            }
            KeyCode::Backspace if ctrl => {
                let l = self.word_left();
                self.text.drain(l..self.cur);
                self.cur = l;
            }
            KeyCode::Backspace if self.cur > 0 => {
                let l = self.left();
                self.text.drain(l..self.cur);
                self.cur = l;
            }
            KeyCode::Delete if self.cur < self.text.len() => {
                self.text.remove(self.cur);
            }
            KeyCode::Left => self.cur = if ctrl { self.word_left() } else { self.left() },
            KeyCode::Right => self.cur += self.text[self.cur..].chars().next().map(char::len_utf8).unwrap_or(0),
            KeyCode::Home => self.cur = 0,
            KeyCode::End => self.cur = self.text.len(),
            _ => return false,
        }
        true
    }
    pub fn insert(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(self.cur, &s);
        self.cur += s.len();
    }
    /// Draw into `w` columns and return the cursor's column.
    pub fn draw(&self, b: &mut Buffer, x: i32, y: i32, w: i32, st: Style) -> i32 {
        let before = text_width(&self.text[..self.cur]);
        let skip = (before - w + 1).max(0);
        let mut cx = -skip;
        for c in self.text.chars() {
            let cw = char_width(c);
            if cx >= 0 && cx + cw <= w && cw > 0 {
                b.put(x + cx, y, c, st);
            }
            cx += cw;
        }
        x + before - skip
    }
}

/// Selection and scroll position of a list.
#[derive(Default, Clone, Copy)]
pub struct List {
    pub sel: usize,
    pub top: usize,
}

impl List {
    pub fn step(&mut self, by: i32, len: usize) {
        self.sel = (self.sel as i64 + by as i64).clamp(0, len.saturating_sub(1) as i64) as usize;
    }
    /// Keep the selection valid and visible in `h` rows.
    pub fn fit(&mut self, len: usize, h: i32) {
        let h = h.max(1) as usize;
        self.sel = self.sel.min(len.saturating_sub(1));
        if self.sel < self.top {
            self.top = self.sel;
        }
        if self.sel >= self.top + h {
            self.top = self.sel + 1 - h;
        }
        self.top = self.top.min(len.saturating_sub(h));
    }
    pub fn key(&mut self, k: &KeyEvent, len: usize, page: i32) -> bool {
        match k.code {
            KeyCode::Up => self.step(-1, len),
            KeyCode::Down => self.step(1, len),
            KeyCode::PageUp => self.step(-page.max(1), len),
            KeyCode::PageDown => self.step(page.max(1), len),
            KeyCode::Home => self.sel = 0,
            KeyCode::End => self.sel = len.saturating_sub(1),
            _ => return false,
        }
        true
    }
}

/// Seconds as a clock shows them: `9:41`, or `1:02:03`.
pub fn clock(s: u64) -> String {
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// A row of `key action` pairs. Stops cleanly when it runs out of room.
pub fn hints(b: &mut Buffer, x: i32, y: i32, w: i32, items: &[(&str, &str)], th: &Theme) {
    let mut cx = x;
    for (k, l) in items {
        let need = text_width(k) + text_width(l) + 1;
        if cx + need > x + w {
            break;
        }
        cx = b.text(cx, y, k, Style::fg(th.accent).bold());
        cx = b.text(cx + 1, y, l, Style::fg(th.muted)) + 2;
    }
}

/// Subsequence match, higher is better. Prefixes, word starts and runs score up.
pub fn fuzzy(needle: &str, hay: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let h: Vec<char> = hay.to_lowercase().chars().collect();
    let n: Vec<char> = needle.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let lower: String = h.iter().collect();
    let joined: String = n.iter().collect();
    if let Some(i) = lower.find(&joined) {
        let start = i == 0 || !lower[..i].chars().next_back().is_some_and(char::is_alphanumeric);
        return Some(200 + if i == 0 { 100 } else if start { 60 } else { 0 } - h.len() as i32);
    }
    let (mut score, mut at, mut last) = (0, 0, None::<usize>);
    for c in n {
        let i = (at..h.len()).find(|&i| h[i] == c)?;
        score += match last {
            Some(l) if l + 1 == i => 12,
            _ if i == 0 || !h[i - 1].is_alphanumeric() => 15,
            _ => -(i as i32 - at as i32).min(8),
        };
        last = Some(i);
        at = i + 1;
    }
    (score > 0).then_some(score - h.len() as i32 / 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    #[test]
    fn input_edits_unicode() {
        let mut i = Input::new("żółw");
        i.key(&KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        i.key(&KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(i.text, "żów");
        i.key(&KeyEvent::new(KeyCode::Char('ł'), KeyModifiers::NONE));
        assert_eq!(i.text, "żółw");
        i.key(&KeyEvent::new(KeyCode::Char('w'), CTRL));
        assert_eq!(i.text, "w");
    }

    #[test]
    fn fuzzy_ranks_prefix_first() {
        let s = |h| fuzzy("mon", h).unwrap_or(-999);
        assert!(s("Monitor") > s("System Monitor"));
        assert!(s("System Monitor") > s("Demonstration"));
        assert!(fuzzy("sm", "System Monitor").is_some());
        assert!(fuzzy("xyz", "System Monitor").is_none());
    }

    #[test]
    fn list_keeps_selection_visible() {
        let mut l = List { sel: 50, top: 0 };
        l.fit(100, 10);
        assert_eq!(l.top, 41);
        l.fit(5, 10);
        assert_eq!((l.sel, l.top), (4, 0));
        l.fit(0, 10);
        assert_eq!((l.sel, l.top), (0, 0));
    }
}
