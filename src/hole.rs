//! The black hole scene. Light bends on its way past the hole, so what each cell sees
//! is worked out once per screen size by following a ray of light backwards from it.
//! After that only the glowing disc turns, which costs next to nothing.
//!
//! Lengths are in Schwarzschild radii: the horizon is at 1, and light can circle at 1.5.

use crate::gfx::*;
use crate::theme::Theme;
use std::f32::consts::TAU;

/// Inner and outer edge of the disc. Nothing orbits steadily closer than 3.
const DISC: (f32, f32) = (2.9, 10.0);
/// How far away we watch from, how high above the disc, and how far the head is tilted.
const FAR: f32 = 24.0;
const ABOVE: f32 = 0.13;
const TILT: f32 = -0.16;
/// Rays for each cell, one above the other, to soften the edges.
const RAYS: i32 = 2;

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    a.map(|v| v / l)
}

/// Where a ray of light passed through the disc.
#[derive(Clone, Copy)]
struct Hit {
    r: f32,
    /// Part of a full turn.
    turn: f32,
    /// How bright the disc looks from here.
    gain: f32,
}

/// What one cell sees.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// The first of its hits, and how many.
    at: u32,
    hits: u8,
    /// Rays that fell in.
    lost: u8,
    /// Matter coming towards us looks bluer, from 0 to 1.
    blue: f32,
    /// Light that went round the hole before it came here, in a thin ring.
    ring: f32,
    /// Where in the sky it ends up, if it does.
    sky: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct Hole {
    dims: (i32, i32),
    cells: Vec<Cell>,
    hits: Vec<Hit>,
}

/// The middle of the hole in a scene of this size, and how many rows one radius takes.
pub fn place(w: i32, h: i32) -> (f32, f32, f32) {
    (w as f32 * 0.5, h as f32 * 0.54, (h as f32 * 0.085).min(w as f32 * 0.024).max(0.4))
}

/// Follow light backwards from a point `x`, `y` on a screen facing the hole.
fn trace(x: f32, y: f32, hits: &mut Vec<(Hit, f32)>) -> Option<(f32, f32)> {
    let (s, c) = ABOVE.sin_cos();
    let eye = [0.0, FAR * s, -FAR * c];
    let up = [0.0, c, s];
    let mut p = eye;
    let mut v = unit([x + up[0] * y - eye[0], up[1] * y - eye[1], up[2] * y - eye[2]]);
    // Light in curved space moves as if pulled this way in flat space.
    let l = cross(p, v);
    let pull = |p: V3, r2: f32| {
        let k = -1.5 * dot(l, l) / (r2 * r2 * r2.sqrt());
        p.map(|q| q * k)
    };
    let (mut through, mut times) = (1.0, 0);
    for _ in 0..600 {
        let r2 = dot(p, p);
        if r2 < 1.02 {
            return None;
        }
        if r2 > FAR * FAR + 9.0 && dot(p, v) > 0.0 {
            break;
        }
        let dt = r2.sqrt() * 0.06;
        let a = pull(p, r2);
        let mid: V3 = std::array::from_fn(|i| v[i] + a[i] * dt * 0.5);
        let q: V3 = std::array::from_fn(|i| p[i] + mid[i] * dt);
        let a = pull(q, dot(q, q).max(1.0));
        v = std::array::from_fn(|i| mid[i] + a[i] * dt * 0.5);
        if (p[1] > 0.0) != (q[1] > 0.0) {
            let k = p[1] / (p[1] - q[1]);
            let (hx, hz) = (p[0] + (q[0] - p[0]) * k, p[2] + (q[2] - p[2]) * k);
            let r = (hx * hx + hz * hz).sqrt();
            // Past the second time it is the ring, which is too thin for a ray to find.
            times += 1;
            if times < 3 && r > DISC.0 && r < DISC.1 {
                // The disc goes round at a good part of the speed of light. That beams
                // its glow forwards, so the side coming at us outshines the other.
                let speed = (0.5 / (r - 1.0)).sqrt();
                let along = dot([-hz / r, 0.0, hx / r], unit(v)) * -speed;
                let shift = ((1.0 - speed * speed) * (1.0 - 1.0 / r)).sqrt() / (1.0 - along);
                let edge = ((r - DISC.0) * 2.5).min(1.0) * ((DISC.1 - r) / 4.0).min(1.0);
                let gain = (DISC.0 / r).powf(1.6) * edge * shift.powf(1.5) * through;
                hits.push((Hit { r, turn: hz.atan2(hx) / TAU, gain }, shift));
                // What is behind shines through the disc, but not all of it.
                through *= 0.45;
            }
        }
        p = q;
    }
    let v = unit(v);
    Some((v[0].atan2(v[2]), v[1].asin()))
}

/// Brightness of the disc: streaks in rings, each going round at its own pace.
fn streaks(h: &Hit, t: f32) -> f32 {
    let ring = |i: f32| {
        let r = i / 3.0;
        // Kepler's law: further out is slower.
        let n = (r * 2.2).ceil().max(3.0);
        let x = (h.turn + t * 0.1 * (DISC.0 / r).powf(1.5)).rem_euclid(1.0) * n;
        let (a, f) = (x.floor(), x.fract());
        let v = |k: f32| hash2((k % n) as i32 + 40, i as i32 + 900);
        v(a) + (v(a + 1.0) - v(a)) * f * f * (3.0 - 2.0 * f)
    };
    let u = h.r * 3.0;
    let i = u.floor();
    ring(i) + (ring(i + 1.0) - ring(i)) * (u - i)
}

impl Hole {
    fn look(&mut self, w: i32, h: i32) {
        self.dims = (w, h);
        self.cells.clear();
        self.hits.clear();
        let (cx, cy, s) = place(w, h);
        let (ts, tc) = TILT.sin_cos();
        let mut seen = vec![];
        for y in 0..h {
            for x in 0..w {
                let mut c = Cell { at: self.hits.len() as u32, ..Default::default() };
                seen.clear();
                for k in 0..RAYS {
                    let dx = (x as f32 + 0.5 - cx) / 2.0 / s;
                    let dy = (cy - y as f32 - (k as f32 + 0.5) / RAYS as f32) / s;
                    let (dx, dy) = (dx * tc - dy * ts, dx * ts + dy * tc);
                    let b = (dx * dx + dy * dy).sqrt();
                    let near = 1.0 - (b - 2.72).abs() * (s * 0.8).min(5.0);
                    c.ring += near.max(0.0) * (0.75 - 0.45 * dx / b.max(0.1)) / RAYS as f32;
                    match trace(dx, dy, &mut seen) {
                        Some(d) => c.sky = c.sky.or(Some(d)),
                        None => c.lost += 1,
                    }
                }
                let all: f32 = seen.iter().map(|h| h.0.gain).sum();
                if all > 0.02 {
                    c.hits = seen.len() as u8;
                    c.blue = (seen.iter().map(|(h, d)| h.gain * (d - 0.9)).sum::<f32>() / all * 2.2).clamp(0.0, 1.0);
                    self.hits.extend(seen.iter().map(|(h, _)| Hit { gain: h.gain / RAYS as f32, ..*h }));
                }
                self.cells.push(c);
            }
        }
    }

    pub fn render(&mut self, b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
        let (w, h) = (b.w, b.h);
        if self.dims != (w, h) || self.cells.len() != (w * h) as usize {
            self.look(w, h);
        }
        // In a light theme the scene is drawn in ink: the hole is what stays dark.
        let (space, void) = if th.light { (th.sky[0], th.text) } else { (th.sky[0], th.sky[0].mix(Rgb(0, 0, 0), 0.7)) };
        let hot = if th.light { th.bad } else { th.sky[3].mix(Rgb(255, 255, 255), 0.65) };
        let glow = [space, if th.light { th.sky[3].mix(space, 0.45) } else { th.sky[2] }, th.sky[3], hot];
        let star = if th.light { th.muted } else { Rgb(255, 250, 240) };
        // The size of a cell as an angle, so that stars far from the hole are one cell.
        let row = 1.0 / (place(w, h).2 * FAR);
        let drift = t * 0.0016 + pan * 0.05;
        for (i, c) in self.cells.iter().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let mut bg = space;
            let (mut ch, mut fg) = (' ', space);
            if let Some((az, el)) = c.sky {
                // A band of haze and the stars, both bent by the hole in front of them.
                let az = az + drift;
                let band = el - az * 0.35 - 0.25;
                let haze = (1.0 - band * band * 5.0).max(0.0) * (0.35 + 0.65 * noise(az * 9.0 + 50.0, el * 9.0 + 50.0));
                bg = space.mix(th.sky[1], (haze * 9.0).round() / 9.0);
                let (sx, sy) = ((az / row * 2.0).floor() as i32, (el / row).floor() as i32);
                let n = hash2(sx.wrapping_mul(3), sy.wrapping_mul(7) + 9001);
                if n < 0.030 + 0.03 * haze {
                    let v = hash2(sy.wrapping_mul(5) + 77, sx.wrapping_mul(11));
                    let v = if v > 0.8 { ((t * (0.4 + v) + v * 90.0).sin() * 3.0).round() / 8.0 + 0.6 } else { v * 0.7 };
                    ch = if v > 0.85 { '*' } else if v > 0.5 { '+' } else { '.' };
                    fg = bg.mix(star, 0.22 + 0.7 * v);
                }
            }
            bg = bg.mix(void, c.lost as f32 / RAYS as f32);
            if c.hits > 0 || c.ring > 0.05 {
                let hits = &self.hits[c.at as usize..][..c.hits as usize];
                let v: f32 = hits.iter().map(|h| h.gain * (0.35 + 1.5 * streaks(h, t))).sum::<f32>() + c.ring * 0.55;
                // Steps, so that a small change does not redraw the cell.
                let v = ((1.0 - (-v * 1.9).exp()) * 14.0).round() / 14.0;
                if v > 0.0 {
                    let col = gradient(&glow, v).mix(th.accent2, c.blue * 0.45 * v);
                    ch = crate::wallpaper::ramp(0.12 + v * 0.88);
                    bg = bg.mix(col, v * 0.34);
                    fg = col;
                }
            }
            b.put(x, y, ch, Style::fg(fg).on(bg));
        }
    }
}

/// Draw what was at `at` on its way into the hole, with `p` going from 0 to 1.
pub fn swallow(dst: &mut Buffer, src: &Buffer, at: (i32, i32), p: f32, th: &Theme) {
    let (cx, cy, s) = place(dst.w, dst.h);
    let from = |x: i32, y: i32| ((x as f32 + 0.5 - cx) / 2.0, y as f32 + 0.5 - cy);
    let (r, b) = (at.0 + src.w, at.1 + src.h);
    let far = [(at.0, at.1), (r, at.1), (at.0, b), (r, b)].map(|(x, y)| from(x, y)).iter().map(|(x, y)| x.hypot(*y)).fold(1.0, f32::max);
    let hot = th.sky[3].mix(th.accent, 0.3);
    for (i, c) in src.cells.iter().enumerate() {
        let (x, y) = (at.0 + i as i32 % src.w, at.1 + i as i32 / src.w);
        let (dx, dy) = from(x, y);
        let d = dx.hypot(dy);
        // The near side is pulled harder and goes first, so things come apart in strings.
        let u = (p * 1.8 - d / far * 0.8).clamp(0.0, 1.0);
        if u <= 0.0 {
            if let Some(o) = dst.get_mut(x, y) {
                *o = *c;
            }
            continue;
        }
        let u = u * u;
        let r = d * (1.0 - u);
        if c.ch == ' ' || c.ch == '\0' || r < s * 1.2 {
            continue;
        }
        let turn = u * 2.6 * (s * 4.0 / (r + s)).min(1.0);
        let (sn, cs) = turn.sin_cos();
        let (x, y) = (cx + (dx * cs - dy * sn) * (1.0 - u) * 2.0, cy + (dx * sn + dy * cs) * (1.0 - u));
        if let Some(o) = dst.get_mut(x.floor() as i32, y.floor() as i32) {
            // A wide letter's other half stays behind.
            (o.ch, o.attrs) = (if char_width(c.ch) == 1 { c.ch } else { '*' }, c.attrs);
            o.fg = c.fg.mix(hot, (u * 2.0).min(1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_bends_as_it_should() {
        let mut hits = vec![];
        // Aimed inside 2.6 radii light falls in, and outside it gets away.
        assert!(trace(0.0, 0.0, &mut hits).is_none());
        for a in 0..12 {
            let (s, c) = (a as f32 / 12.0 * TAU).sin_cos();
            assert!(trace(c * 2.45, s * 2.45, &mut hits).is_none(), "{a}");
            assert!(trace(c * 2.85, s * 2.85, &mut hits).is_some(), "{a}");
        }
        // Far out it turns by about 2/b.
        let (az, _) = trace(-14.0, 0.0, &mut hits).unwrap();
        let straight = (-14.0f32 / FAR).atan();
        let turned = (az + straight.abs()).abs();
        assert!((0.09..0.2).contains(&turned), "{turned}");
    }

    #[test]
    fn a_closed_window_is_whole_at_first_and_gone_at_last() {
        let th = crate::theme::get("black-hole");
        let (mut w, mut empty) = (Buffer::new(40, 12), Buffer::new(120, 34));
        w.cells.iter_mut().for_each(|c| c.ch = 'x');
        empty.cells.iter_mut().for_each(|c| c.ch = '.');
        let left = |p: f32| {
            let mut b = empty.clone();
            swallow(&mut b, &w, (5, 3), p, &th);
            b.cells.iter().filter(|c| c.ch == 'x').count()
        };
        assert_eq!((left(0.0), left(1.0)), (40 * 12, 0));
        assert!((1..480).contains(&left(0.6)));
        // Partly off the screen is fine too.
        swallow(&mut empty.clone(), &w, (-20, 30), 0.5, &th);
    }

    #[test]
    fn the_middle_is_dark_and_the_disc_is_not() {
        let (w, h) = (150, 40);
        let mut b = Buffer::new(w, h);
        let mut hole = Hole::default();
        hole.render(&mut b, 3.0, &crate::theme::get("dusk"), 0.0);
        let (cx, cy, s) = place(w, h);
        let c = b.get(cx as i32, (cy - s * 1.2) as i32).unwrap();
        assert!(c.ch == ' ' && c.bg.luma() < 0.03, "{c:?}");
        let lit = b.cells.iter().filter(|c| "=+*#%@".contains(c.ch)).count();
        assert!((200..2600).contains(&lit), "{lit}");
    }
}
