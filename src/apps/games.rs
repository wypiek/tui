//! The games library: everything there is to play, with the picture on the box.

use super::viewer::{Picture, load};
use super::{App, Cursor, Cx, Mouse, Waker};
use crate::cmd::Cmd;
use crate::games::{self, Game, Stage};
use crate::gfx::*;
use crate::render::CursorShape;
use crate::sys::human;
use crate::theme::Theme;
use crate::ui::{Input, List, hints};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type Slot = Arc<Mutex<Option<(PathBuf, Option<Picture>)>>>;

pub struct Games {
    input: Input,
    list: List,
    all: Vec<Game>,
    /// Which reading of the library this is.
    seen: u64,
    /// The picture for this file, once it is there.
    cover: Option<(PathBuf, Option<Picture>)>,
    slot: Slot,
    wake: Waker,
    /// Width of the list and height of its rows, from the last draw.
    lw: i32,
    rows: i32,
    cur: i32,
}

impl Games {
    pub fn new(wake: Waker) -> Games {
        let g = Games { input: Input::default(), list: List::default(), all: games::all(), seen: games::scans(), cover: None, slot: Slot::default(), wake, lw: 0, rows: 0, cur: 0 };
        g.scan();
        g
    }

    fn scan(&self) {
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            games::scan();
            wake();
        });
    }

    fn found(&self) -> Vec<&Game> {
        let q = self.input.text.trim().to_lowercase();
        self.all.iter().filter(|g| q.is_empty() || g.name.to_lowercase().contains(&q) || g.from.to_lowercase() == q).collect()
    }

    fn play(&self, cx: &mut Cx) {
        if let Some(g) = self.found().get(self.list.sel) {
            cx.cmd(Cmd::Game(g.name.clone()));
        }
    }

    /// Get the picture for the selected game, unless it is here or on its way.
    fn fetch(&mut self, art: Option<PathBuf>) {
        let Some(p) = art else { return };
        if self.cover.as_ref().is_some_and(|c| c.0 == p) {
            return;
        }
        self.cover = Some((p.clone(), None));
        let (slot, wake) = (self.slot.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let pic = load(&p, 600).ok();
            *slot.lock().unwrap() = Some((p, pic));
            wake();
        });
    }
}

/// A box without a picture: its name over a pattern of its own.
fn plain_box(b: &mut Buffer, r: Rect, name: &str, th: &Theme) {
    let seed = name.bytes().fold(7i32, |a, c| a.wrapping_mul(31).wrapping_add(c as i32));
    let ink = [th.accent, th.accent2, th.good, th.warn, th.bad, th.ansi[4], th.ansi[6]][(hash2(seed, 1) * 7.0) as usize % 7];
    let (ox, oy) = (hash2(seed, 2) * 500.0, hash2(seed, 3) * 500.0);
    for y in 0..r.h {
        for x in 0..r.w {
            let v = noise(x as f32 * 0.11 + ox, y as f32 * 0.22 + oy) * 0.65 + noise(x as f32 * 0.3 + oy, y as f32 * 0.6 + ox) * 0.35;
            let bg = th.surface.mix(ink, 0.10 + v * 0.25);
            b.put(r.x + x, r.y + y, crate::wallpaper::ramp(v), Style::fg(bg.mix(ink, 0.45)).on(bg));
        }
    }
    let lines = super::help::wrap(name, r.w - 4);
    let top = r.y + (r.h - lines.len() as i32) / 2;
    b.fill(Rect::new(r.x, top - 1, r.w, lines.len() as i32 + 2), th.surface.mix(ink, 0.12));
    for (i, l) in lines.iter().enumerate() {
        b.text_center(Rect::new(r.x + 1, 0, r.w - 2, 1), top + i as i32, l, Style::fg(th.text).bold());
    }
}

impl App for Games {
    fn title(&self) -> String {
        "Games".into()
    }
    fn icon(&self) -> &'static str {
        "+:"
    }
    fn size(&self) -> (i32, i32) {
        (92, 28)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        let side = if b.w >= 64 { (b.w / 3).clamp(24, 34) } else { 0 };
        (self.lw, self.rows) = (b.w - side, (b.h - 4).max(0));
        let n = self.found().len();
        self.list.fit(n, self.rows);
        let found: Vec<Game> = self.found().into_iter().cloned().collect();

        let x = b.text(2, 1, "> ", Style::fg(th.accent).bold());
        self.cur = self.input.draw(b, x, 1, self.lw - x - 12, Style::fg(th.text).bold());
        if self.input.text.is_empty() {
            b.text_max(x + 1, 1, self.lw - x - 14, "type to find one", Style::fg(th.muted));
        }
        b.text_right(self.lw - 2, 1, &if n == 1 { "1 game".into() } else { format!("{n} games") }, Style::fg(th.muted));
        for (i, g) in found.iter().enumerate().skip(self.list.top).take(self.rows as usize) {
            let y = 3 + (i - self.list.top) as i32;
            if i == self.list.sel {
                b.tint(Rect::new(1, y, self.lw - 2, 1), th.sel);
                b.put(1, y, '▌', Style::fg(th.accent));
            }
            let e = b.text_right(self.lw - 2, y, &format!("{:>5}", g.from), Style::fg(th.muted)) - 2;
            let e = if self.lw >= 48 && g.last > 0 { b.text_right(e, y, &games::ago(g.last), Style::fg(th.muted)) - 2 } else { e };
            b.text_max(3, y, e - 4, &g.name, Style::fg(th.text));
        }
        b.scrollbar(self.lw - 1, 3, self.rows, self.list.top, self.rows as usize, n, th.bg, th.border);
        if n == 0 {
            let s = if self.input.text.is_empty() { "Looking…" } else { "Nothing by that name" };
            b.text_center(Rect::new(0, 0, self.lw, b.h), b.h / 2, s, Style::fg(th.muted));
        }

        let stage = games::stage(cx.console);
        if let Some(g) = found.get(self.list.sel).filter(|_| side > 0) {
            self.fetch(g.art.clone());
            // Boxes are two wide by three high, and a cell is half as wide as it is high.
            let w = (side - 3).min((b.h - 9) * 4 / 3).max(8);
            let r = Rect::new(self.lw + (side - 1 - w) / 2, 1, w, (w * 3 / 4).min(b.h - 8));
            match &self.cover {
                Some((p, Some(pic))) if Some(p) == g.art.as_ref() => pic.draw(b, r, 0.0, cx.console, 1.0, (0.0, 0.0), th.bg),
                _ => plain_box(b, r, &g.name, th),
            }
            let (x, m) = (self.lw + 1, side - 3);
            let mut y = r.bottom() + 1;
            let mut say = |s: &str, st: Style, lines: usize| {
                for l in super::help::wrap(s, m).iter().take(lines) {
                    if y < b.h - 1 {
                        b.text_max(x, y, m, l, st);
                    }
                    y += 1;
                }
            };
            say(&g.name, Style::fg(th.accent).bold(), 2);
            let mut facts = vec![];
            if g.minutes > 0 {
                facts.push(format!("{} played", games::span(g.minutes)));
            }
            if g.size > 0 {
                facts.push(human(g.size));
            }
            if facts.is_empty() {
                facts.push(match g.from { "TUI" => "Comes with TUI", "text" => "Plays in a terminal window", _ if g.last == 0 => "Not played yet", _ => "Played here before" }.into());
            }
            say(&facts.join(", "), Style::fg(th.muted), 2);
            if let Some(why) = stage.trouble().filter(|_| g.graphical()) {
                say(why, Style::fg(th.warn), 4);
            } else if stage == Stage::Alone && g.graphical() {
                say("Takes the whole screen, and gives it back at the end", Style::fg(th.muted), 3);
            }
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        hints(b, 1, y, b.w - 2, &[("Enter", "play"), ("↑↓", "choose"), ("Ctrl+R", "look again"), ("Esc", "close")], th);
    }

    fn cursor(&self) -> Option<Cursor> {
        Some((self.cur, 1, CursorShape::Bar))
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        let n = self.found().len();
        match k.code {
            KeyCode::Enter => self.play(cx),
            KeyCode::Esc if self.input.text.is_empty() => *cx.close = true,
            KeyCode::Esc => {
                self.input.clear();
                self.list = List::default();
            }
            KeyCode::Char('r') if k.modifiers.contains(KeyModifiers::CONTROL) => self.scan(),
            KeyCode::Home | KeyCode::End if !self.input.text.is_empty() => drop(self.input.key(&k)),
            _ if self.list.key(&k, n, self.rows) => {}
            _ => {
                let was = self.input.text.clone();
                self.input.key(&k);
                if self.input.text != was {
                    self.list = List::default();
                }
            }
        }
    }

    fn paste(&mut self, s: &str, _: &mut Cx) {
        self.input.insert(s);
        self.list = List::default();
    }

    fn mouse(&mut self, m: Mouse, cx: &mut Cx) {
        let n = self.found().len();
        match m.kind {
            MouseEventKind::ScrollUp => self.list.step(-1, n),
            MouseEventKind::ScrollDown => self.list.step(1, n),
            MouseEventKind::Down(MouseButton::Left) if m.x < self.lw && (3..3 + self.rows).contains(&m.y) => {
                let i = self.list.top + (m.y - 3) as usize;
                if i < n {
                    self.list.sel = i;
                    if m.clicks == 2 {
                        self.play(cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn poll(&mut self, _: &mut Cx) -> bool {
        let mut new = false;
        if let Some(c) = self.slot.lock().unwrap().take()
            && self.cover.as_ref().is_some_and(|w| w.0 == c.0) {
                self.cover = Some(c);
                new = true;
            }
        if games::scans() != self.seen {
            self.seen = games::scans();
            // Stay on the same game, wherever it is now.
            let on = self.found().get(self.list.sel).map(|g| g.name.clone());
            self.all = games::all();
            let at = self.found().iter().position(|g| Some(&g.name) == on.as_ref());
            self.list.sel = at.unwrap_or(0);
            new = true;
        }
        new
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("games", None))
    }
}
