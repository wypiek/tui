//! Windows and where they go. Placement here is pure arithmetic; drawing and
//! input live next door.

use crate::apps::App;
use crate::cmd::Dir;
use crate::gfx::{Buffer, Rect, ease_out};

pub const GLIDE: f64 = 0.20;
pub const MIN_W: i32 = 22;
pub const MIN_H: i32 = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Float,
    Snap(Dir),
    Corner(bool, bool),
    Max,
    Full,
    /// Across the top, over everything, on whichever workspace is shown.
    Drop,
}

pub struct Window {
    pub id: u32,
    pub app: Box<dyn App>,
    pub ws: usize,
    /// Place when floating; kept while snapped or tiled.
    pub float: Rect,
    pub mode: Mode,
    pub min: bool,
    /// Bumped on focus; higher is nearer the front.
    pub seen: u64,
    pub from: Rect,
    pub target: Rect,
    /// When the current glide started.
    pub at: f64,
    pub born: f64,
    pub buf: Buffer,
    pub dirty: bool,
    pub drawn: f64,
    pub title: String,
}

/// Content area inside a window's outer rectangle.
pub fn inner(r: Rect, m: Mode) -> Rect {
    match m {
        Mode::Full => r,
        // Maximised windows keep only the title row, so nothing is wasted.
        Mode::Max => Rect::new(r.x, r.y + 1, r.w, (r.h - 1).max(0)),
        _ => r.inset(1),
    }
}

impl Window {
    /// Where the window appears now, mid-glide or at rest.
    pub fn visual(&self, now: f64) -> Rect {
        let t = ((now - self.at) / GLIDE) as f32;
        if t >= 1.0 { self.target } else { self.from.lerp(&self.target, ease_out(t)) }
    }
    pub fn gliding(&self, now: f64) -> bool {
        now - self.at < GLIDE || now - self.born < GLIDE
    }
}

/// Keep a floating window reachable: its title stays on screen.
pub fn clamp(r: Rect, area: Rect) -> Rect {
    let w = r.w.clamp(MIN_W.min(area.w), area.w);
    let h = r.h.clamp(MIN_H.min(area.h), area.h);
    Rect::new(r.x.clamp(area.x - w + 8.min(w), (area.right() - 8).max(area.x)), r.y.clamp(area.y, (area.bottom() - 1).max(area.y)), w, h)
}

pub fn place(m: Mode, float: Rect, area: Rect, screen: Rect) -> Rect {
    let (hw, hh) = (area.w / 2, area.h / 2);
    match m {
        Mode::Float => {
            // On a screen smaller than the window, show all of it at the size that
            // fits. The remembered size comes back with the space.
            let mut r = float;
            if r.w > area.w {
                (r.x, r.w) = (area.x, area.w);
            }
            if r.h > area.h {
                (r.y, r.h) = (area.y, area.h);
            }
            clamp(r, area)
        }
        Mode::Max => area,
        Mode::Full => screen,
        Mode::Drop => Rect::new(area.x, area.y, area.w, float.h.clamp(MIN_H.min(area.h), area.h)),
        Mode::Snap(Dir::Left) => Rect::new(area.x, area.y, hw, area.h),
        Mode::Snap(Dir::Right) => Rect::new(area.x + hw, area.y, area.w - hw, area.h),
        Mode::Snap(Dir::Up) => Rect::new(area.x, area.y, area.w, hh),
        Mode::Snap(Dir::Down) => Rect::new(area.x, area.y + hh, area.w, area.h - hh),
        Mode::Corner(right, low) => {
            Rect::new(area.x + if right { hw } else { 0 }, area.y + if low { hh } else { 0 }, if right { area.w - hw } else { hw }, if low { area.h - hh } else { hh })
        }
    }
}

/// What moving a snapped window one step does.
pub fn nudge(m: Mode, d: Dir) -> Mode {
    use Dir::*;
    use Mode::*;
    match (m, d) {
        (Float, Up) => Max,
        (Float | Max, Left) => Snap(Left),
        (Float | Max, Right) => Snap(Right),
        (Float, Down) => Snap(Down),
        (Max, Up) => Snap(Up),
        (Max, Down) => Float,
        (Snap(Left), Up) => Corner(false, false),
        (Snap(Left), Down) => Corner(false, true),
        (Snap(Right), Up) => Corner(true, false),
        (Snap(Right), Down) => Corner(true, true),
        (Snap(Left), Right) | (Snap(Right), Left) => Float,
        (Snap(Up), Down) | (Snap(Down), Up) => Float,
        (Snap(Up), Left) => Corner(false, false),
        (Snap(Up), Right) => Corner(true, false),
        (Snap(Down), Left) => Corner(false, true),
        (Snap(Down), Right) => Corner(true, true),
        (Snap(Up), Up) => Max,
        (Snap(x), y) if x == y => m,
        (Corner(r, l), Left) if r => Corner(false, l),
        (Corner(r, l), Right) if !r => Corner(true, l),
        (Corner(r, l), Up) if l => Snap(if r { Right } else { Left }),
        (Corner(r, l), Down) if !l => Snap(if r { Right } else { Left }),
        (Corner(r, _), _) => Snap(if r { Right } else { Left }),
        (m, _) => m,
    }
}

/// Mode for a drag released at `x, y`, if it touched an edge.
pub fn snap_zone(x: i32, y: i32, area: Rect) -> Option<Mode> {
    let (l, r) = (x <= area.x, x >= area.right() - 1);
    let (t, b) = (y <= area.y + area.h / 4, y >= area.bottom() - 1 - area.h / 4);
    match (l, r) {
        (true, _) | (_, true) if t => Some(Mode::Corner(r, false)),
        (true, _) | (_, true) if b => Some(Mode::Corner(r, true)),
        (true, _) => Some(Mode::Snap(Dir::Left)),
        (_, true) => Some(Mode::Snap(Dir::Right)),
        _ if y < area.y => Some(Mode::Max),
        _ => None,
    }
}

/// Where a new window hides least of the others, preferring the centre.
pub fn free_spot(r: Rect, area: Rect, taken: &[Rect]) -> Rect {
    let overlap = |q: Rect| -> i32 { taken.iter().map(|t| (q.right().min(t.right()) - q.x.max(t.x)).max(0) * (q.bottom().min(t.bottom()) - q.y.max(t.y)).max(0)).sum() };
    // Keep a little air at the edges when there is room for it.
    let area = if area.w > r.w + 8 && area.h > r.h + 4 { Rect::new(area.x + 2, area.y + 1, area.w - 4, area.h - 2) } else { area };
    let (dx, dy) = ((area.w - r.w).max(0), (area.h - r.h).max(0));
    let mut spots = vec![r];
    for i in 0..=8 {
        for j in 0..=6 {
            spots.push(Rect::new(area.x + dx * i / 8, area.y + dy * j / 6, r.w, r.h));
        }
    }
    let off = |q: &Rect| (q.x - r.x).abs() + (q.y - r.y).abs() * 2;
    // Never land exactly on another window: its title must stay in view.
    let same = |q: &Rect| taken.iter().any(|t| (t.x - q.x).abs() < 3 && t.y == q.y) as i32;
    spots.into_iter().min_by_key(|q| (same(q), overlap(*q) / 40, off(q))).unwrap_or(r)
}

/// Main-and-stack layout: the first window gets `ratio` of the space.
pub fn tile(n: usize, area: Rect, gap: i32, ratio: f32) -> Vec<Rect> {
    let a = area.inset(if n > 1 { gap / 2 } else { 0 });
    if n == 0 {
        return vec![];
    }
    if n == 1 {
        return vec![a];
    }
    let mut v = vec![];
    // Cells are about twice as tall as wide, so compare in square units.
    let wide = a.w >= a.h * 2;
    let total = if wide { a.w } else { a.h };
    let main = (((total - gap) as f32) * ratio) as i32;
    let rest = total - gap - main;
    v.push(if wide { Rect::new(a.x, a.y, main, a.h) } else { Rect::new(a.x, a.y, a.w, main) });
    let k = (n - 1) as i32;
    let span = if wide { a.h } else { a.w } - gap * (k - 1);
    let mut at = 0;
    for i in 0..k {
        let len = span / k + (i < span % k) as i32;
        v.push(if wide { Rect::new(a.x + main + gap, a.y + at, rest, len) } else { Rect::new(a.x + at, a.y + main + gap, len, rest) });
        at += len + gap;
    }
    v
}

/// Even grid for the overview, close to the screen's proportions.
pub fn grid(n: usize, area: Rect) -> Vec<Rect> {
    if n == 0 {
        return vec![];
    }
    let a = area.inset(1);
    let n = n as i32;
    let cols = (1..=n).min_by_key(|c| {
        let rows = (n + c - 1) / c;
        ((a.w / c) - (a.h / rows) * 3).abs()
    }).unwrap_or(1);
    let rows = (n + cols - 1) / cols;
    (0..n).map(|i| {
        let (c, r) = (i % cols, i / cols);
        // A short last row stretches to fill the width.
        let in_row = if r == rows - 1 { n - r * cols } else { cols };
        let (w, h) = (a.w / in_row, a.h / rows);
        Rect::new(a.x + c * w + 1, a.y + r * h, (w - 2).max(8), (h - 1).max(4))
    }).collect()
}

/// Nearest rectangle from `from` in a direction, preferring ones straight ahead.
pub fn toward(from: Rect, d: Dir, others: &[(u32, Rect)]) -> Option<u32> {
    let (dx, dy) = d.delta();
    let c = |r: &Rect| (r.x * 2 + r.w, (r.y * 2 + r.h) * 2);
    let (fx, fy) = c(&from);
    others
        .iter()
        .filter_map(|(id, r)| {
            let (x, y) = c(r);
            let along = (x - fx) * dx + (y - fy) * dy;
            let across = ((x - fx) * dy).abs() + ((y - fy) * dx).abs();
            (along > 0).then_some((along + across * 2, *id))
        })
        .min()
        .map(|x| x.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect::new(0, 1, 120, 39);

    #[test]
    fn oversized_windows_fit_a_shrunken_screen() {
        let area = Rect::new(0, 1, 70, 19);
        assert_eq!(place(Mode::Float, Rect::new(5, 4, 100, 30), area, area), area);
        let small = Rect::new(5, 4, 30, 10);
        assert_eq!(place(Mode::Float, small, area, area), small);
    }

    #[test]
    fn tiles_cover_without_overlap() {
        for n in 1..9 {
            for gap in 0..4 {
                let v = tile(n, A, gap, 0.55);
                assert_eq!(v.len(), n);
                for (i, a) in v.iter().enumerate() {
                    assert!(a.w > 0 && a.h > 0 && a.x >= A.x && a.right() <= A.right() && a.y >= A.y && a.bottom() <= A.bottom(), "{n} {gap} {a:?}");
                    for b in &v[i + 1..] {
                        assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y, "{a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn new_windows_avoid_old_ones() {
        let r = A.centered(50, 15);
        assert_eq!(free_spot(r, A, &[]), r);
        let s = free_spot(r, A, &[r]);
        let t = free_spot(r, A, &[r, s]);
        for (a, b) in [(r, s), (r, t), (s, t)] {
            assert_ne!((a.x, a.y), (b.x, b.y));
        }
        for q in [s, t] {
            assert!(q.x >= A.x && q.right() <= A.right() && q.y >= A.y && q.bottom() <= A.bottom());
        }
    }

    #[test]
    fn halves_meet_exactly() {
        for w in [80, 81, 120] {
            let a = Rect::new(0, 1, w, 23);
            let l = place(Mode::Snap(Dir::Left), a, a, a);
            let r = place(Mode::Snap(Dir::Right), a, a, a);
            assert_eq!((l.right(), r.right()), (r.x, a.right()));
        }
    }

    #[test]
    fn windows_stay_reachable() {
        for r in [Rect::new(-500, -500, 40, 10), Rect::new(999, 999, 40, 10), Rect::new(0, 0, 999, 999)] {
            let c = clamp(r, A);
            assert!(c.x < A.right() && c.right() > A.x && c.y >= A.y && c.y < A.bottom() && c.w <= A.w && c.h <= A.h, "{c:?}");
        }
        // A screen too small for anything must not panic.
        clamp(Rect::new(0, 0, 80, 24), Rect::new(0, 1, 3, 1));
    }

    #[test]
    fn directional_focus() {
        let v = [(1, Rect::new(0, 0, 10, 10)), (2, Rect::new(20, 0, 10, 10)), (3, Rect::new(0, 20, 10, 10))];
        assert_eq!(toward(v[0].1, Dir::Right, &v[1..]), Some(2));
        assert_eq!(toward(v[0].1, Dir::Down, &v[1..]), Some(3));
        assert_eq!(toward(v[0].1, Dir::Left, &v[1..]), None);
    }

    #[test]
    fn nudging_reaches_every_half_and_returns() {
        let left = nudge(Mode::Float, Dir::Left);
        assert_eq!(left, Mode::Snap(Dir::Left));
        assert_eq!(nudge(left, Dir::Right), Mode::Float);
        assert_eq!(nudge(nudge(left, Dir::Up), Dir::Right), Mode::Corner(true, false));
        assert_eq!(nudge(Mode::Float, Dir::Up), Mode::Max);
        assert_eq!(nudge(Mode::Max, Dir::Down), Mode::Float);
    }

    #[test]
    fn overview_grid_fits() {
        for n in 1..13 {
            let g = grid(n, A);
            assert_eq!(g.len(), n);
            assert!(g.iter().all(|r| r.right() <= A.right() && r.bottom() <= A.bottom() + 4), "{n} {g:?}");
        }
    }
}
