//! Snake, for the length of a compile.

use super::{App, Cx};
use crate::gfx::*;
use crate::ui::hints;
use crossterm::event::{KeyCode, KeyEvent};
use std::collections::VecDeque;

pub struct Snake {
    body: VecDeque<(i32, i32)>,
    dir: (i32, i32),
    /// Turns waiting for their step, so quick double taps both count.
    turns: VecDeque<(i32, i32)>,
    food: (i32, i32),
    dims: (i32, i32),
    next: f64,
    grow: u32,
    score: u32,
    best: u32,
    dead: bool,
    paused: bool,
    seed: i32,
}

impl Snake {
    pub fn new() -> Snake {
        let best = std::fs::read_to_string(crate::config::state_dir().join("snake")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let mut s = Snake { body: VecDeque::new(), dir: (1, 0), turns: VecDeque::new(), food: (0, 0), dims: (0, 0), next: 0.0, grow: 0, score: 0, best, dead: false, paused: true, seed: 0 };
        s.seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as i32).unwrap_or(1);
        s
    }
    fn reset(&mut self) {
        let (w, h) = self.dims;
        self.body = (0..4).map(|i| (w / 2 - i, h / 2)).collect();
        self.dir = (1, 0);
        self.turns.clear();
        (self.grow, self.score, self.dead) = (0, 0, false);
        self.place();
    }
    fn place(&mut self) {
        let (w, h) = self.dims;
        for i in 0..4000 {
            self.seed = self.seed.wrapping_add(1);
            let f = ((hash2(self.seed, 1) * w as f32) as i32, (hash2(self.seed, 2) * h as f32) as i32);
            if i == 3999 || !self.body.contains(&f) {
                self.food = f;
                return;
            }
        }
    }
    fn step(&mut self) {
        if let Some(d) = self.turns.pop_front() {
            self.dir = d;
        }
        let (w, h) = self.dims;
        let &(x, y) = self.body.front().unwrap();
        let n = (x + self.dir.0, y + self.dir.1);
        let tail = self.body.len() - (self.grow == 0) as usize;
        if n.0 < 0 || n.1 < 0 || n.0 >= w || n.1 >= h || self.body.iter().take(tail).any(|p| *p == n) {
            self.dead = true;
            if self.score > self.best {
                self.best = self.score;
                let d = crate::config::state_dir();
                let _ = std::fs::create_dir_all(&d);
                let _ = std::fs::write(d.join("snake"), self.best.to_string());
            }
            return;
        }
        self.body.push_front(n);
        if n == self.food {
            self.score += 1;
            self.grow += 3;
            self.place();
        }
        if self.grow > 0 {
            self.grow -= 1;
        } else {
            self.body.pop_back();
        }
    }
}

impl App for Snake {
    fn title(&self) -> String {
        "Snake".into()
    }
    fn icon(&self) -> &'static str {
        "~o"
    }
    fn size(&self) -> (i32, i32) {
        (60, 22)
    }
    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        // Two columns per step keeps the playfield square.
        let dims = ((b.w / 2).max(6), (b.h - 1).max(4));
        if dims != self.dims {
            self.dims = dims;
            self.reset();
            self.paused = true;
        }
        if !cx.focused {
            self.paused = true;
        }
        if !self.dead && !self.paused && cx.t >= self.next {
            self.next = cx.t + (0.13 - self.score as f64 * 0.002).max(0.055);
            self.step();
        }
        for y in 0..dims.1 {
            for x in 0..dims.0 {
                if (x + y) % 2 == 0 {
                    b.put(x * 2, y, '.', Style::fg(th.surface));
                }
            }
        }
        let n = self.body.len() as f32;
        for (i, (x, y)) in self.body.iter().enumerate().rev() {
            let c = if self.dead { th.muted } else { th.accent.mix(th.accent2, i as f32 / n) };
            let s = if i == 0 {
                match self.dir {
                    (1, 0) => ":>",
                    (-1, 0) => "<:",
                    (0, -1) => "/\\",
                    _ => "\\/",
                }
            } else {
                "@@"
            };
            b.text(x * 2, *y, s, Style::fg(c).bold());
        }
        let pulse = (cx.t * 4.0) as i32 % 2 == 0;
        b.text(self.food.0 * 2, self.food.1, if pulse { "<>" } else { "()" }, Style::fg(th.good).bold());
        let msg = if self.dead { Some((format!("  {} eaten. Enter to go again  ", self.score), th.bad)) } else if self.paused { Some(("  Press an arrow to start  ".to_string(), th.accent)) } else { None };
        if let Some((m, c)) = msg {
            let r = b.area().centered(text_width(&m), 3);
            b.fill(r, c);
            b.text_center(r, r.y + 1, &m, Style::fg(th.on(c)).bold());
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        let x = b.text_right(b.w - 1, y, &format!("{} eaten, best {}", self.score, self.best), Style::fg(th.text));
        hints(b, 1, y, x - 2, &[("Arrows", "steer"), ("Space", "pause")], th);
    }
    fn key(&mut self, k: KeyEvent, _cx: &mut Cx) {
        let d = match k.code {
            KeyCode::Left | KeyCode::Char('h' | 'a') => (-1, 0),
            KeyCode::Right | KeyCode::Char('l' | 'd') => (1, 0),
            KeyCode::Up | KeyCode::Char('k' | 'w') => (0, -1),
            KeyCode::Down | KeyCode::Char('j' | 's') => (0, 1),
            KeyCode::Char(' ') => {
                self.paused = !self.paused;
                return;
            }
            KeyCode::Enter if self.dead => {
                self.reset();
                self.paused = false;
                return;
            }
            _ => return,
        };
        if self.dead {
            return;
        }
        let last = *self.turns.back().unwrap_or(&self.dir);
        if d != last && (d.0 + last.0, d.1 + last.1) != (0, 0) && self.turns.len() < 3 {
            self.turns.push_back(d);
        }
        self.paused = false;
    }
    fn focus(&mut self, on: bool) {
        self.paused |= !on;
    }
    fn fps(&self) -> u32 {
        if self.dead || self.paused { 0 } else { 30 }
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("snake", None))
    }
}
