//! Orbit: fall around a black hole without falling in. The arrows give a short push,
//! and gravity does the rest.

use super::{App, Cx};
use crate::gfx::*;
use crate::ui::hints;
use crossterm::event::{KeyCode, KeyEvent};
use std::collections::VecDeque;
use std::f32::consts::TAU;

/// Seconds in one step of the sums. Small enough to pass close to the hole.
const STEP: f32 = 1.0 / 120.0;
const TANK: u32 = 40;
/// How long one turn takes where the ship starts.
const TURN: f32 = 8.0;

type V2 = (f32, f32);

/// A ship or a spark. Rows, not columns: one cell is two across by one down.
#[derive(Clone, Copy)]
struct Body {
    at: V2,
    v: V2,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    Fell,
    Lost,
}

pub struct Orbit {
    dims: (i32, i32),
    ship: Body,
    sparks: Vec<Body>,
    trail: VecDeque<V2>,
    /// Pushes that are still glowing: where, and when.
    puffs: Vec<(V2, f64)>,
    /// How hard the hole pulls, and how large it is.
    pull: f32,
    hole: f32,
    fuel: u32,
    /// Part of the next bit of fuel, which the glow around the hole gives.
    charge: f32,
    score: u32,
    best: u32,
    end: Option<End>,
    paused: bool,
    /// Time already played through.
    last: f64,
    seed: i32,
}

impl Orbit {
    pub fn new() -> Orbit {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as i32).unwrap_or(1);
        let still = Body { at: (0.0, 0.0), v: (0.0, 0.0) };
        Orbit { dims: (0, 0), ship: still, sparks: vec![], trail: VecDeque::new(), puffs: vec![], pull: 0.0, hole: 0.0, fuel: 0, charge: 0.0, score: 0, best: super::best("orbit"), end: None, paused: true, last: 0.0, seed }
    }

    /// The largest circle that fits.
    fn size(&self) -> f32 {
        (self.dims.0 as f32 / 2.0).min(self.dims.1 as f32) / 2.0
    }

    fn chance(&mut self) -> f32 {
        self.seed = self.seed.wrapping_add(1);
        hash2(self.seed, 5)
    }

    /// Something on a steady circle `r` from the middle, `a` of the way round.
    fn circling(&self, r: f32, a: f32) -> Body {
        let (s, c) = (a * TAU).sin_cos();
        let v = (self.pull / r).sqrt();
        Body { at: (c * r, s * r), v: (-s * v, c * v) }
    }

    fn reset(&mut self) {
        let r = self.size() * 0.62;
        self.pull = TAU * TAU * r.powi(3) / (TURN * TURN);
        self.hole = (self.size() * 0.13).max(0.8);
        self.ship = self.circling(r, 0.5);
        (self.fuel, self.score, self.end) = (TANK, 0, None);
        self.trail.clear();
        self.puffs.clear();
        self.sparks.clear();
        for _ in 0..3 {
            self.spark();
        }
    }

    fn spark(&mut self) {
        let mut s = self.ship;
        // Not right where the ship is, which would be too easy.
        for _ in 0..9 {
            let r = self.size() * (0.34 + 0.58 * self.chance());
            let a = self.chance();
            s = self.circling(r, a);
            if (s.at.0 - self.ship.at.0).hypot(s.at.1 - self.ship.at.1) > self.size() * 0.4 {
                break;
            }
        }
        self.sparks.push(s);
    }

    fn step(&self, b: &mut Body, dt: f32) {
        let r2 = (b.at.0 * b.at.0 + b.at.1 * b.at.1).max(0.01);
        let k = self.pull / (r2 * r2.sqrt()) * dt;
        // Speed first, then place: this order keeps orbits closed.
        b.v = (b.v.0 - b.at.0 * k, b.v.1 - b.at.1 * k);
        b.at = (b.at.0 + b.v.0 * dt, b.at.1 + b.v.1 * dt);
    }

    fn fate(&self, b: &Body) -> Option<End> {
        let r = b.at.0.hypot(b.at.1);
        if r < self.hole { Some(End::Fell) } else if r > self.size() * 2.4 { Some(End::Lost) } else { None }
    }

    fn run(&mut self, secs: f32) {
        for _ in 0..(secs / STEP).round() as i32 {
            let mut s = self.ship;
            self.step(&mut s, STEP);
            self.ship = s;
            for i in 0..self.sparks.len() {
                let mut s = self.sparks[i];
                self.step(&mut s, STEP);
                self.sparks[i] = s;
            }
            let near = |b: &Body| (b.at.0 - s.at.0).hypot(b.at.1 - s.at.1) < 1.3;
            if let Some(i) = self.sparks.iter().position(near) {
                self.sparks.remove(i);
                self.score += 1;
                self.fuel = (self.fuel + 6).min(TANK);
                // It feeds the hole as well, a little each time.
                self.hole += self.size() * 0.006;
                self.pull *= 1.012;
                self.spark();
            }
            // The closer to the glow, the faster it fills the tank.
            let close = self.size() * 0.3 / s.at.0.hypot(s.at.1).max(0.1);
            self.charge += STEP * 0.6 * (close * close).min(1.5);
            if self.charge >= 1.0 {
                (self.charge, self.fuel) = (0.0, (self.fuel + 1).min(TANK));
            }
            self.end = self.fate(&self.ship);
            if self.end.is_some() {
                if self.score > self.best {
                    self.best = self.score;
                    super::save_best("orbit", self.best);
                }
                return;
            }
        }
    }

    fn push(&mut self, d: V2) {
        if self.fuel == 0 {
            return;
        }
        self.fuel -= 1;
        let k = (self.pull / (self.size() * 0.62)).sqrt() * 0.09;
        self.ship.v = (self.ship.v.0 + d.0 * k, self.ship.v.1 + d.1 * k);
        self.puffs.push(((self.ship.at.0 - d.0, self.ship.at.1 - d.1), self.last));
    }
}

impl App for Orbit {
    fn title(&self) -> String {
        "Orbit".into()
    }
    fn icon(&self) -> &'static str {
        "@."
    }
    fn size(&self) -> (i32, i32) {
        (84, 32)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        let dims = (b.w, (b.h - 1).max(4));
        if dims != self.dims {
            self.dims = dims;
            self.reset();
            self.paused = true;
        }
        self.paused |= !cx.focused;
        if self.end.is_none() && !self.paused {
            self.run((cx.t - self.last).clamp(0.0, 0.1) as f32);
            self.trail.push_front(self.ship.at);
            self.trail.truncate(26);
        }
        self.last = cx.t;

        let space = if th.light { th.bg } else { th.sky[0] };
        b.fill(b.area(), space);
        let (mx, my) = (dims.0 as f32 / 2.0, dims.1 as f32 / 2.0);
        let cell = |p: V2| ((mx + p.0 * 2.0).floor() as i32, (my + p.1).floor() as i32);
        for y in 0..dims.1 {
            for x in 0..dims.0 {
                let (dx, dy) = ((x as f32 + 0.5 - mx) / 2.0, y as f32 + 0.5 - my);
                let r = dx.hypot(dy) / self.hole;
                if r < 1.0 {
                    b.put(x, y, ' ', Style::fg(space).on(if th.light { th.text } else { Rgb(0, 0, 0) }));
                } else if r < 2.0 {
                    // The glow around it goes round as well, brighter where it comes towards us.
                    let a = dy.atan2(dx) / TAU - cx.t as f32 * 0.25;
                    let v = (2.0 - r) * (0.55 + 0.45 * (a * TAU * 2.0).sin()) * (1.0 - 0.4 * dx / (r * self.hole));
                    let c = gradient(&[space, th.sky[2], th.sky[3], th.accent], v);
                    b.put(x, y, crate::wallpaper::ramp(0.15 + v), Style::fg(c).on(space.mix(c, 0.25 * v.clamp(0.0, 1.0))));
                } else if hash2(x + 9, y * 3) < 0.02 {
                    b.put(x, y, '.', Style::fg(space.mix(th.muted, 0.2 + 0.6 * hash2(y, x))));
                }
            }
        }
        // The way ahead, if nothing is touched.
        let mut ahead = self.ship;
        for i in 1..=(TURN * 0.6 / STEP) as i32 {
            self.step(&mut ahead, STEP);
            if self.fate(&ahead) == Some(End::Fell) {
                let (x, y) = cell(ahead.at);
                b.put(x, y, 'x', Style::fg(th.bad).bold());
                break;
            }
            if i % 24 == 0 {
                let (x, y) = cell(ahead.at);
                b.put(x, y, '·', Style::fg(space.mix(th.accent2, 0.75 - i as f32 * STEP / TURN)));
            }
        }
        for (i, p) in self.trail.iter().enumerate().skip(1) {
            let (x, y) = cell(*p);
            b.put(x, y, '.', Style::fg(space.mix(th.accent, 0.7 * (1.0 - i as f32 / 26.0))));
        }
        self.puffs.retain(|p| cx.t - p.1 < 0.35);
        for (p, _) in &self.puffs {
            let (x, y) = cell(*p);
            b.put(x, y, '*', Style::fg(th.warn).bold());
        }
        for s in &self.sparks {
            let (x, y) = cell(s.at);
            b.put(x, y, if (cx.t * 4.0) as i32 % 2 == 0 { '*' } else { '+' }, Style::fg(th.good).bold());
        }
        // Out of sight, it leaves a mark at the edge.
        let (x, y) = cell(self.ship.at);
        let seen = (x.clamp(0, dims.0 - 1), y.clamp(0, dims.1 - 1));
        let (vx, vy) = (self.ship.v.0, self.ship.v.1);
        let nose = if vx.abs() > vy.abs() { if vx > 0.0 { '>' } else { '<' } } else if vy > 0.0 { 'v' } else { '^' };
        if self.end != Some(End::Fell) {
            b.put(seen.0, seen.1, if seen == (x, y) { nose } else { '!' }, Style::fg(if seen == (x, y) { th.text } else { th.bad }).bold());
        }

        let msg = match self.end {
            Some(End::Fell) => Some((format!("  Fallen in, with {}. Enter to go again  ", self.score), th.bad)),
            Some(End::Lost) => Some((format!("  Lost in space, with {}. Enter to go again  ", self.score), th.bad)),
            None if self.paused => Some(("  Catch the sparks. Press an arrow to start  ".to_string(), th.accent)),
            None => None,
        };
        if let Some((m, c)) = msg {
            let r = Rect::new(0, 0, b.w, dims.1).centered(text_width(&m), 3);
            // Clear of the hole, which is the thing to look at.
            let r = Rect { y: (dims.1 - 5).max(0), ..r };
            b.fill(r, c);
            b.text_center(r, r.y + 1, &m, Style::fg(th.on(c)).bold());
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        let x = b.text_right(b.w - 1, y, &format!("{} caught, best {}", self.score, self.best), Style::fg(th.text));
        let g = (x - 18).max(0);
        b.text(g, y, "fuel", Style::fg(th.muted));
        let v = self.fuel as f32 / TANK as f32;
        meter(b, g + 5, y, 10, v, if v > 0.25 { th.good } else { th.bad }, th.surface.mix(th.muted, 0.3));
        hints(b, 1, y, g - 2, &[("Arrows", "push"), ("Space", "pause")], th);
    }

    fn key(&mut self, k: KeyEvent, _cx: &mut Cx) {
        let d = match k.code {
            KeyCode::Left | KeyCode::Char('h' | 'a') => (-1.0, 0.0),
            KeyCode::Right | KeyCode::Char('l' | 'd') => (1.0, 0.0),
            KeyCode::Up | KeyCode::Char('k' | 'w') => (0.0, -1.0),
            KeyCode::Down | KeyCode::Char('j' | 's') => (0.0, 1.0),
            KeyCode::Char(' ') if self.end.is_none() => {
                self.paused = !self.paused;
                return;
            }
            KeyCode::Enter if self.end.is_some() => {
                self.reset();
                self.paused = false;
                return;
            }
            _ => return,
        };
        // The first press only starts things moving.
        if self.end.is_none() && !std::mem::take(&mut self.paused) {
            self.push(d);
        }
    }

    fn focus(&mut self, on: bool) {
        self.paused |= !on;
    }

    fn fps(&self) -> u32 {
        if self.end.is_some() || self.paused { 0 } else { 30 }
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("orbit", None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Orbit {
        let mut o = Orbit::new();
        (o.dims, o.best) = ((84, 31), u32::MAX);
        o.reset();
        o
    }

    #[test]
    fn left_alone_the_ship_goes_round() {
        let mut o = game();
        o.sparks.clear();
        let r = o.ship.at.0.hypot(o.ship.at.1);
        for _ in 0..200 {
            o.run(0.5);
            let now = o.ship.at.0.hypot(o.ship.at.1);
            assert!(o.end.is_none() && (now / r - 1.0).abs() < 0.03, "{now} from {r}");
        }
    }

    #[test]
    fn braking_falls_in_and_speeding_gets_lost() {
        // It starts on the left, going up.
        for (d, end) in [((0.0, 1.0), End::Fell), ((0.0, -1.0), End::Lost)] {
            let mut o = game();
            o.sparks.clear();
            for _ in 0..9 {
                o.push(d);
            }
            assert_eq!(o.fuel, TANK - 9);
            o.run(60.0);
            assert_eq!(o.end, Some(end));
        }
    }

    #[test]
    fn catching_a_spark_feeds_both() {
        let mut o = game();
        (o.fuel, o.sparks) = (3, vec![o.ship]);
        let hole = o.hole;
        o.run(STEP);
        assert_eq!((o.score, o.fuel, o.sparks.len()), (1, 9, 1));
        assert!(o.hole > hole);
    }
}
