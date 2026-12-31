//! Animated ASCII scenes. Each is a function of time and the theme, drawn into a
//! full-screen buffer. Scenes keep most cells still from frame to frame, because
//! every changed cell is bytes on the wire.

use crate::gfx::*;
use crate::theme::Theme;
use std::f32::consts::{PI, TAU};

pub const NAMES: &[&str] = &["vista", "aquarium", "city", "ocean", "aurora", "warp", "matrix", "donut", "ember", "life", "black-hole", "plain"];

pub fn describe(n: &str) -> &'static str {
    match n {
        "vista" => "A sun going down behind mountains and still water",
        "aquarium" => "Fish, bubbles and swaying weed",
        "city" => "Rain over a skyline that never sleeps",
        "ocean" => "Rolling waves and one small boat",
        "aurora" => "Northern lights over a treeline",
        "warp" => "Stars streaking past at speed",
        "matrix" => "Falling glyphs",
        "donut" => "The spinning torus, lit from above",
        "ember" => "A low fire",
        "life" => "Conway's game, reseeding as it settles",
        "black-hole" => "Starlight bent around a glowing disc. Closed windows fall in",
        _ => "A still gradient that costs nothing to draw",
    }
}

const RAMP: &[u8] = b" .:-=+*#%@";

pub fn ramp(v: f32) -> char {
    RAMP[(v.clamp(0.0, 0.999) * RAMP.len() as f32) as usize] as char
}

fn h3(a: i32, b: i32, c: i32) -> f32 {
    hash2(a.wrapping_add(c.wrapping_mul(7919)), b.wrapping_add(c.wrapping_mul(104_729)))
}

#[derive(Default)]
pub struct Wallpaper {
    grid: Vec<f32>,
    cells: Vec<bool>,
    dims: (i32, i32),
    step: i64,
    seed: i32,
    quiet: u32,
    hole: crate::hole::Hole,
}

impl Wallpaper {
    /// Draw `name` at time `t` seconds. `pan` is the workspace position, for parallax.
    pub fn render(&mut self, name: &str, b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
        if b.w < 2 || b.h < 2 {
            return;
        }
        match name {
            "vista" => vista(b, t, th, pan),
            "aquarium" => aquarium(b, t, th, pan),
            "city" => city(b, t, th, pan),
            "ocean" => ocean(b, t, th, pan),
            "aurora" => aurora(b, t, th, pan),
            "warp" => warp(b, t, th),
            "matrix" => matrix(b, t, th),
            "donut" => donut(b, t, th),
            "ember" => self.ember(b, t, th),
            "life" => self.life(b, t, th),
            "black-hole" => self.hole.render(b, t, th, pan),
            _ => plain(b, th),
        }
    }

    fn ember(&mut self, b: &mut Buffer, t: f32, th: &Theme) {
        let (w, h) = (b.w, b.h);
        if self.dims != (w, h) || self.grid.len() != (w * h) as usize {
            self.dims = (w, h);
            self.grid = vec![0.0; (w * h) as usize];
            self.step = 0;
        }
        let now = (t * 14.0) as i64;
        let steps = if self.step == 0 { 60 } else { (now - self.step).clamp(0, 4) };
        self.step = now.max(1);
        for s in 0..steps {
            let k = (now + s) as i32;
            for x in 0..w {
                let hump = 0.72 + 0.28 * noise(x as f32 * 0.09, t * 0.5);
                self.grid[((h - 1) * w + x) as usize] = hump * (0.75 + 0.25 * h3(x, k, 1));
            }
            let decay = 2.1 / h as f32;
            for y in 0..h - 1 {
                for x in 0..w {
                    let r = h3(x, y, k);
                    let sx = (x + (r * 3.0) as i32 - 1).clamp(0, w - 1);
                    let v = self.grid[((y + 1) * w + sx) as usize];
                    self.grid[(y * w + x) as usize] = (v - decay * h3(y, x, k) * 1.4).max(0.0);
                }
            }
        }
        let hot = if th.light { th.bad } else { th.warn.mix(Rgb(255, 255, 255), 0.4) };
        let stops = [th.bg, th.sky[2], th.sky[3], hot];
        let base = th.sky[0];
        for y in 0..h {
            for x in 0..w {
                let v = self.grid[(y * w + x) as usize];
                let st = Style::fg(gradient(&stops, (v * 12.0).round() / 12.0)).on(base);
                b.put(x, y, ramp(v * 1.05), st);
            }
        }
    }

    fn life(&mut self, b: &mut Buffer, t: f32, th: &Theme) {
        let (w, h) = (b.w, b.h);
        let n = (w * h) as usize;
        if self.dims != (w, h) || self.cells.len() != n || self.quiet > 40 {
            self.dims = (w, h);
            self.seed += 1;
            self.quiet = 0;
            self.cells = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| h3(x, y, self.seed) < 0.22).collect();
            self.grid = vec![0.0; n];
        }
        let now = (t * 7.0) as i64;
        if now != self.step {
            self.step = now;
            let mut next = vec![false; n];
            let mut changed = 0;
            for y in 0..h {
                for x in 0..w {
                    let mut c = 0;
                    for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                        c += self.cells[(((y + dy + h) % h) * w + (x + dx + w) % w) as usize] as i32;
                    }
                    let i = (y * w + x) as usize;
                    next[i] = c == 3 || (c == 2 && self.cells[i]);
                    changed += (next[i] != self.cells[i]) as usize;
                    self.grid[i] = if next[i] { 1.0 } else { (self.grid[i] - 0.2).max(0.0) };
                }
            }
            self.cells = next;
            if changed * 60 < n {
                self.quiet += 1;
            }
        }
        for y in 0..h {
            let bg = th.sky[0].mix(th.bg, y as f32 / h as f32);
            for x in 0..w {
                let i = (y * w + x) as usize;
                let v = self.grid[i];
                let (ch, c) = if self.cells[i] {
                    ('o', th.accent.mix(th.accent2, x as f32 / w as f32))
                } else if v > 0.55 {
                    (':', bg.mix(th.accent2, 0.5))
                } else if v > 0.0 {
                    ('.', bg.mix(th.accent2, 0.3))
                } else {
                    (' ', bg)
                };
                b.put(x, y, ch, Style::fg(c).on(bg));
            }
        }
    }
}

fn plain(b: &mut Buffer, th: &Theme) {
    for y in 0..b.h {
        let bg = th.sky[0].mix(th.sky[1], y as f32 / b.h as f32);
        for x in 0..b.w {
            let dot = x % 6 == 2 && y % 3 == 1;
            b.put(x, y, if dot { '.' } else { ' ' }, Style::fg(bg.mix(th.muted, 0.35)).on(bg));
        }
    }
}

fn stars(b: &mut Buffer, t: f32, th: &Theme, rows: i32, density: f32, pan: f32) {
    let shift = (pan * 1.0) as i32;
    let bright = if th.light { th.muted } else { Rgb(255, 250, 240) };
    for y in 0..rows {
        let thin = 1.0 - y as f32 / rows.max(1) as f32;
        for x in 0..b.w {
            let h = h3(x + shift, y, 11);
            if h > density * thin {
                continue;
            }
            let ph = h3(x + shift, y, 12);
            // Most stars hold still; a few twinkle.
            let tw = if ph > 0.6 { ((t * (0.5 + ph) + ph * 40.0).sin() * 4.0).round() / 8.0 + 0.5 } else { 0.45 };
            let ch = if tw > 0.85 { '*' } else if tw > 0.6 { '+' } else { '.' };
            if let Some(c) = b.get_mut(x, y) {
                c.ch = ch;
                c.fg = c.bg.mix(bright, 0.25 + 0.7 * tw);
            }
        }
    }
}

fn ridge(x: f32, seed: f32, scale: f32) -> f32 {
    // Folding the noise gives sharp peaks rather than rolling hills.
    let f = |k: f32, o: f32| 1.0 - (2.0 * noise(x * scale * k + seed + o, seed) - 1.0).abs();
    0.62 * f(1.0, 0.0) + 0.26 * f(2.3, 9.0) + 0.12 * f(5.1, 31.0)
}

fn vista(b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
    let (w, h) = (b.w, b.h);
    let hor = (h as f32 * 0.68) as i32;
    let sky = |y: i32| gradient(&th.sky, (y as f32 / hor.max(1) as f32).powf(1.25));
    for y in 0..hor {
        let c = sky(y);
        for x in 0..w {
            b.put(x, y, ' ', Style::fg(c).on(c));
        }
    }
    stars(b, t, th, (hor as f32 * 0.7) as i32, 0.055, pan);

    // The sun, slatted like an old synth record sleeve.
    let r = (h as f32 * 0.24).max(3.0);
    let (sx, sy) = (w as f32 * 0.66 - pan * 1.5, hor as f32 - r * 0.62);
    let core = if th.light { th.sky[3] } else { th.sky[3].mix(Rgb(255, 240, 200), 0.55) };
    for y in ((sy - r * 1.8) as i32).max(0)..hor {
        for x in ((sx - r * 4.0) as i32).max(0)..((sx + r * 4.0) as i32).min(w) {
            let (dx, dy) = ((x as f32 - sx) / 2.0, y as f32 - sy);
            let d = (dx * dx + dy * dy).sqrt() / r;
            let Some(c) = b.get_mut(x, y) else { continue };
            if d < 1.0 {
                let low = (dy / r + 1.0) / 2.0;
                // Gaps start partway down and come closer together towards the horizon.
                let row = y - (sy - r * 0.55) as i32;
                let slat = row > 0 && row % if row < 5 { 3 } else { 2 } == 0;
                if !slat {
                    let v = 1.0 - d.powi(4) * 0.55;
                    c.bg = c.bg.mix(core, 0.80 - low * 0.35);
                    c.fg = c.bg.mix(Rgb(255, 255, 255), 0.18);
                    c.ch = ramp(v * 0.62);
                }
            } else if d < 1.8 {
                let g = (1.8 - d) / 0.8;
                c.bg = c.bg.mix(core, 0.22 * g * g);
            }
        }
    }

    // Thin cloud bands.
    for y in (hor / 5)..(hor * 3 / 4) {
        for x in 0..w {
            let v = noise((x as f32 + t * 0.7 + pan * 3.0) * 0.045, y as f32 * 0.55 + 40.0);
            if v > 0.70 {
                let Some(c) = b.get_mut(x, y) else { continue };
                c.ch = if v > 0.82 { '=' } else if v > 0.75 { '-' } else { '.' };
                c.fg = c.bg.mix(core, 0.28 + (v - 0.70));
            }
        }
    }

    // A shooting star every so often.
    let k = (t / 9.0) as i32;
    let p = (t % 9.0) / 0.9;
    if p < 1.0 {
        let (x0, y0) = (h3(k, 1, 5) * w as f32 * 0.7, h3(k, 2, 5) * hor as f32 * 0.25);
        for i in 0..9 {
            let q = p * 26.0 - i as f32;
            if q > 0.0
                && let Some(c) = b.get_mut((x0 + q * 2.0) as i32, (y0 + q * 0.4) as i32) {
                    c.ch = if i == 0 { '*' } else if i < 4 { '-' } else { '.' };
                    c.fg = c.bg.mix(th.text, (1.0 - i as f32 / 9.0) * (1.0 - p * 0.5));
                }
        }
    }

    // Three ranges, each nearer one darker and faster to pan.
    let dark = if th.light { th.accent.mix(th.text, 0.45) } else { th.sky[0] };
    for (i, (amp, scale, fade, speed)) in [(0.46, 0.021, 0.36, 2.0), (0.34, 0.033, 0.62, 5.0), (0.20, 0.055, 0.88, 9.0)].into_iter().enumerate() {
        let seed = 17.0 * (i as f32 + 1.0);
        let base = th.sky[2].mix(dark, fade);
        let top = |x: i32| hor as f32 - (ridge(x as f32 + pan * speed + 60.0, seed, scale) - 0.25).max(0.0) * hor as f32 * amp * 1.35;
        for x in 0..w {
            let (y0, l, rr) = (top(x), top(x - 1), top(x + 1));
            let yt = y0 as i32;
            for y in yt.max(0)..hor {
                let depth = (y - yt) as f32 / (hor as f32 * amp).max(1.0);
                let bg = base.mix(th.sky[2], (0.16 - depth * 0.3).max(0.0));
                let (ch, k) = if y == yt {
                    (if l > rr + 0.35 { '/' } else if rr > l + 0.35 { '\\' } else { '_' }, 0.55)
                } else {
                    // Snow and scree catching the last light on the sunward face.
                    let lit = rr > l;
                    let n = h3(x + (pan * speed) as i32, y, i as i32 + 20);
                    if lit && n < 0.30 - depth * 0.4 {
                        (if n < 0.1 { '\'' } else { '.' }, 0.42)
                    } else if n < 0.05 {
                        ('.', 0.12)
                    } else {
                        (' ', 0.0)
                    }
                };
                let warm = if (x as f32) < sx { th.sky[3] } else { th.sky[3].mix(th.sky[2], 0.4) };
                b.put(x, y, ch, Style::fg(bg.mix(warm, k)).on(bg));
            }
        }
    }

    // Water mirrors the sky, with a shimmering column under the sun.
    let depth = (h - hor).max(1);
    for y in hor..h {
        let d = (y - hor) as f32 / depth as f32;
        let bg = sky((hor as f32 * (1.0 - d * 0.75)) as i32 - 1).mix(dark, if th.light { 0.12 + 0.1 * d } else { 0.52 + 0.3 * d });
        for x in 0..w {
            let wave = noise(x as f32 * 0.16 + t * 0.35, y as f32 * 1.7 - t * 0.22);
            let near = 1.0 - ((x as f32 - sx).abs() / (r * (1.2 + d * 1.6))).min(1.0);
            let v = wave + near * 0.30;
            let (ch, k) = if v > 0.98 { ('=', 0.9) } else if v > 0.84 { ('~', 0.6) } else if v > 0.74 { ('-', 0.28) } else { (' ', 0.0) };
            let glint = if near > 0.0 { core } else { th.sky[2].mix(th.sky[3], 0.4) };
            b.put(x, y, ch, Style::fg(bg.mix(glint, k * (0.5 + near * 0.5))).on(bg));
        }
    }

    // Pines framing the shore.
    let ink = dark.mix(Rgb(0, 0, 0), if th.light { 0.1 } else { 0.35 });
    for i in 0..(w / 7).max(4) {
        let u = h3(i, 3, 9);
        let left = i % 3 != 0;
        let reach = w as f32 * 0.24 * u * u;
        let x = if left { reach } else { w as f32 - 1.0 - reach * 0.6 } as i32 - (pan * 2.0) as i32;
        let th_ = 3 + (h3(i, 4, 9) * h as f32 * 0.17) as i32 + if u < 0.25 { 2 } else { 0 };
        pine(b, x, hor + 1 + (h3(i, 5, 9) * 2.0) as i32, th_, ink, ink.mix(th.sky[2], 0.35));
    }
}

fn pine(b: &mut Buffer, x: i32, foot: i32, tall: i32, ink: Rgb, edge: Rgb) {
    for j in 0..tall {
        let y = foot - tall + j;
        let half = (j % 3 + j / 3 * 2 + 1) / 2;
        for dx in -half..=half {
            let ch = if j == 0 { '^' } else if dx == -half { '/' } else if dx == half { '\\' } else { '*' };
            b.put(x + dx, y, ch, Style::fg(if dx.abs() == half { edge } else { ink.mix(edge, 0.35) }).on(ink));
        }
    }
    b.put(x, foot, '|', Style::fg(edge));
}

fn ocean(b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
    let (w, h) = (b.w, b.h);
    let hor = h * 2 / 5;
    for y in 0..hor {
        let c = gradient(&th.sky[..3], y as f32 / hor.max(1) as f32);
        b.hline(0, y, w, ' ', Style::fg(c).on(c));
    }
    stars(b, t, th, hor, 0.04, pan);
    // Crescent moon: the lit part of each cell is sampled, so the rim fades
    // instead of stepping.
    let (mx, my, r) = (w as f32 * 0.80, h as f32 * 0.17, (h as f32 * 0.10).max(2.2));
    let lit = th.sky[3].mix(if th.light { th.warn } else { Rgb(255, 255, 240) }, 0.5);
    let d = |x: f32, y: f32, cx: f32, cy: f32| (((x - cx) / 2.0).powi(2) + (y - cy).powi(2)).sqrt() / r;
    for y in 0..hor {
        for x in 0..w {
            let mut n = 0;
            for s in 0..8 {
                let (sx, sy) = (x as f32 + (s % 2) as f32 * 0.5 - 0.25, y as f32 + (s / 2) as f32 * 0.25 - 0.375);
                n += (d(sx, sy, mx, my) < 1.0 && d(sx, sy, mx + r * 0.95, my - r * 0.35) > 0.92) as i32;
            }
            let cover = n as f32 / 8.0;
            let Some(c) = b.get_mut(x, y) else { continue };
            let halo = (1.0 - d(x as f32, y as f32, mx, my) / 2.6).max(0.0).powi(2) * 0.22;
            c.bg = c.bg.mix(lit, halo.max(cover * 0.85));
            if cover > 0.0 {
                c.ch = if cover > 0.9 { ' ' } else { '.' };
                c.fg = c.bg.mix(lit, 0.6);
            }
        }
    }
    let deep = if th.light { th.accent } else { th.sky[0] };
    let layers = 6;
    let boat_layer = 2;
    let lvl = |i: i32, x: f32| {
        let f = i as f32;
        let base = hor as f32 + (h - hor) as f32 * (f / layers as f32).powf(1.25);
        let a = 0.5 + f * 0.36;
        base + a * ((x * (0.115 - f * 0.012) + t * (0.35 + f * 0.13) + f * 2.1).sin() + 0.5 * (x * 0.047 - t * 0.3 + f).sin())
    };
    for i in 0..layers {
        let f = i as f32 / (layers - 1) as f32;
        let bg = th.sky[2].mix(deep, 0.25 + 0.6 * f).mix(th.accent2, 0.10 * (1.0 - f));
        for x in 0..w {
            let xf = x as f32 + pan * (2.0 + i as f32 * 2.0);
            let top = lvl(i, xf);
            let yt = top as i32;
            let slope = lvl(i, xf + 1.0) - lvl(i, xf - 1.0);
            for y in yt.max(hor)..h {
                let (ch, k) = if y == yt {
                    (if slope < -0.35 { '/' } else if slope > 0.35 { '\\' } else if top.fract() < 0.5 { '~' } else { '_' }, 0.75)
                } else if y == yt + 1 && h3(xf as i32, y, i) < 0.35 {
                    ('.', 0.4)
                } else if h3((xf + t * 0.6) as i32, y, i + 7) < 0.03 {
                    ('-', 0.25)
                } else {
                    (' ', 0.0)
                };
                b.put(x, y, ch, Style::fg(bg.mix(if th.light { th.bg } else { th.sky[3] }, k)).on(bg));
            }
        }
        if i == boat_layer {
            let span = w as f32 + 40.0;
            let bx = (t * 1.1 + w as f32 * 0.5) % span - 20.0;
            let by = lvl(i, bx + pan * 6.0 + 4.0) as i32;
            let tilt = lvl(i, bx + pan * 6.0 + 7.0) - lvl(i, bx + pan * 6.0 + 1.0);
            let art: [&str; 5] = if tilt > 0.9 {
                ["    |\\ ", "   /| \\", "  /_|__\\", "\\_______/", ""]
            } else {
                ["    /|", "   / |\\", "  /__|_\\", "\\_______/", ""]
            };
            for (j, l) in art.iter().enumerate() {
                for (k, ch) in l.chars().enumerate() {
                    if ch != ' ' {
                        let c = if j == 3 { th.accent } else { th.text };
                        b.put(bx as i32 + k as i32, by - 3 + j as i32, ch, Style::fg(c).bold());
                    }
                }
            }
        }
    }
}

fn aurora(b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
    let (w, h) = (b.w, b.h);
    for y in 0..h {
        let c = th.sky[0].mix(th.sky[1], (y as f32 / h as f32).powi(2));
        b.hline(0, y, w, ' ', Style::fg(c).on(c));
    }
    stars(b, t, th, h * 3 / 4, 0.035, pan);
    let t = t * 0.35;
    for x in 0..w {
        let xf = x as f32 + pan * 3.0;
        for (i, (c1, c2)) in [(th.good, th.accent2), (th.accent2, th.accent)].into_iter().enumerate() {
            let k = i as f32;
            let bend = noise(xf * 0.021 + t * 0.32 + k * 50.0, t * 0.12) + 0.35 * noise(xf * 0.075 - t * 0.4, 3.0 + k);
            let foot = h as f32 * (0.34 + 0.34 * bend - 0.10 * k);
            let tall = h as f32 * (0.20 + 0.34 * noise(xf * 0.05 - t * 0.5 + k * 9.0, 7.0));
            let glow = 0.30 + 0.70 * noise(xf * 0.16 + t * 1.3, t * 0.4 + k * 5.0);
            for y in ((foot - tall) as i32).max(0)..=(foot as i32).min(h - 1) {
                let u = ((foot - y as f32) / tall.max(1.0)).clamp(0.0, 1.0);
                let v = (1.0 - u).powf(1.5) * glow * if u < 0.08 { 0.6 } else { 1.0 };
                let v = (v * 9.0).round() / 9.0;
                if v < 0.12 {
                    continue;
                }
                let Some(c) = b.get_mut(x, y) else { continue };
                let col = c1.mix(c2, u);
                c.bg = c.bg.mix(col, v * 0.24);
                c.fg = c.bg.mix(col, 0.35 + v * 0.6);
                c.ch = if v > 0.8 { '|' } else if v > 0.55 { '!' } else if v > 0.32 { ':' } else { '.' };
            }
        }
    }
    let ink = if th.light { th.text.mix(th.accent, 0.3) } else { th.sky[0].mix(Rgb(0, 0, 0), 0.5) };
    let edge = ink.mix(th.good, 0.22);
    let ground = |x: f32| h as f32 - 2.0 - 2.5 * noise(x * 0.05, 1.0);
    for x in 0..w {
        for y in (ground(x as f32 + pan * 8.0) as i32)..h {
            b.put(x, y, ' ', Style::fg(ink).on(ink));
        }
    }
    let shift = (pan * 8.0) as i32;
    for gx in (shift / 5 - 2)..((shift + w) / 5 + 3) {
        let r = h3(gx, 1, 31);
        let x = gx * 5 + (r * 5.0) as i32 - shift;
        pine(b, x, ground((x + shift) as f32) as i32 + 1, 3 + (h3(gx, 2, 31).powi(2) * h as f32 * 0.22) as i32, ink, edge);
    }
}

fn warp(b: &mut Buffer, t: f32, th: &Theme) {
    let (w, h) = (b.w, b.h);
    let bg = if th.light { th.bg } else { th.sky[0].mix(Rgb(0, 0, 0), 0.3) };
    b.fill(b.area(), bg);
    let (cx, cy) = (w as f32 / 2.0 + (t * 0.21).sin() * w as f32 * 0.06, h as f32 / 2.0 + (t * 0.17).cos() * h as f32 * 0.06);
    let n = (w * h / 22).clamp(60, 900);
    for i in 0..n {
        let speed = 0.10 + 0.16 * h3(i, 0, 41);
        let ph = h3(i, 1, 41) + t * speed;
        let gen_ = ph as i32;
        let (a, r) = (h3(i, gen_, 42) * TAU, 0.06 + 0.94 * h3(i, gen_, 43));
        let col = [th.text, th.accent, th.accent2, th.text][(h3(i, 2, 41) * 4.0) as usize % 4];
        for k in 0..4 {
            let z = 1.0 - ph.fract() + k as f32 * 0.018;
            if !(0.03..1.0).contains(&z) {
                continue;
            }
            let s = r * h as f32 * 0.24 / z;
            let (x, y) = ((cx + a.cos() * s * 2.0) as i32, (cy + a.sin() * s) as i32);
            let near = (1.0 - z).powf(1.3) * (1.0 - k as f32 * 0.24);
            let ch = if k > 0 { if near > 0.45 { '-' } else { '.' } } else if near > 0.75 { '@' } else if near > 0.55 { '*' } else if near > 0.3 { '+' } else { '.' };
            let ch = if k > 0 && ch == '-' {
                let v = (a.sin() / (a.cos() * 2.0)).abs();
                if v > 1.2 { '|' } else if v < 0.25 { '-' } else if (a.sin() > 0.0) == (a.cos() > 0.0) { '\\' } else { '/' }
            } else {
                ch
            };
            if let Some(c) = b.get_mut(x, y)
                && (c.ch == ' ' || k == 0) {
                    c.ch = ch;
                    c.fg = bg.mix(col, 0.15 + near * 0.85);
                }
        }
    }
}

fn matrix(b: &mut Buffer, t: f32, th: &Theme) {
    const G: &[u8] = b"01<>[]{}/\\|=+-*:.#%&$@?!abcdefxyzTUI";
    let (w, h) = (b.w, b.h);
    let bg = if th.light { th.bg } else { th.sky[0] };
    b.fill(b.area(), bg);
    let head_col = if th.light { th.text } else { Rgb(255, 255, 255).mix(th.accent, 0.3) };
    for x in 0..w {
        for lane in 0..2 {
            let r = h3(x, lane, 51);
            if r > 0.62 {
                continue;
            }
            let speed = 3.5 + 10.0 * h3(x, lane, 52);
            let len = 6.0 + h as f32 * 0.55 * h3(x, lane, 53);
            let span = h as f32 + len + 12.0;
            let head = ((t * speed + h3(x, lane, 54) * span) % span) as i32;
            for k in 0..len as i32 {
                let y = head - k;
                if y < 0 || y >= h {
                    continue;
                }
                let flip = if h3(x, y, 55) > 0.93 { (t * 3.0) as i32 } else { 0 };
                let ch = G[(h3(x, y, 56 + flip) * G.len() as f32) as usize % G.len()] as char;
                let v = 1.0 - k as f32 / len;
                let c = if k == 0 { head_col } else { bg.mix(th.accent, (v * 6.0).round() / 6.0 * 0.85) };
                b.put(x, y, ch, Style::fg(c));
            }
        }
    }
}

fn donut(b: &mut Buffer, t: f32, th: &Theme) {
    let (w, h) = (b.w, b.h);
    for y in 0..h {
        let c = th.sky[0].mix(th.sky[1], y as f32 / h as f32 * 0.7);
        b.hline(0, y, w, ' ', Style::fg(c).on(c));
    }
    stars(b, 0.0, th, h, 0.02, 0.0);
    let (a, bb) = (t * 0.55, t * 0.27);
    let (sa, ca, sb, cb) = (a.sin(), a.cos(), bb.sin(), bb.cos());
    let scale = (h as f32 * 1.05).min(w as f32 * 0.52);
    let mut z = vec![0.0f32; (w * h) as usize];
    let steps = (scale * 5.5) as i32;
    for i in 0..steps {
        let p = i as f32 / steps as f32 * TAU;
        let (sp, cp) = p.sin_cos();
        for j in 0..steps / 2 {
            let q = j as f32 / (steps / 2) as f32 * TAU;
            let (sq, cq) = q.sin_cos();
            let (cx, cy) = (2.0 + cq, sq);
            let x = cx * (cb * cp + sa * sb * sp) - cy * ca * sb;
            let y = cx * (sb * cp - sa * cb * sp) + cy * ca * cb;
            let iz = 1.0 / (5.0 + ca * cx * sp + cy * sa);
            let (px, py) = ((w as f32 / 2.0 + scale * 1.72 * iz * x) as i32, (h as f32 / 2.0 - scale * 0.86 * iz * y) as i32);
            if px < 0 || py < 0 || px >= w || py >= h {
                continue;
            }
            let k = (py * w + px) as usize;
            if iz > z[k] {
                z[k] = iz;
                let l = cp * cq * sb - ca * cq * sp - sa * sq + cb * (ca * sq - cq * sa * sp);
                let v = ((l + 0.25) / 1.65).clamp(0.02, 1.0);
                let c = gradient(&[th.sky[2], th.accent2, th.accent, th.text], (v * 14.0).round() / 14.0);
                b.put(px, py, ramp(0.12 + v * 0.88), Style::fg(c));
            }
        }
    }
}

fn city(b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
    let (w, h) = (b.w, b.h);
    for y in 0..h {
        let c = gradient(&[th.sky[0], th.sky[1], th.sky[2]], y as f32 / h as f32);
        b.hline(0, y, w, ' ', Style::fg(c).on(c));
    }
    let ground = h - 3;
    for (layer, (bw, tall, fade, sp)) in [(9, 0.72, 0.42, 3.0), (13, 0.52, 0.80, 7.0)].into_iter().enumerate() {
        let l = layer as i32;
        let shift = (pan * sp) as i32;
        let dark = if th.light { th.muted } else { th.sky[0] };
        for i in (shift.div_euclid(bw) - 1)..=((shift + w) / bw + 1) {
            let r = h3(i, l, 61);
            let x0 = i * bw - shift + (r * 3.0) as i32;
            let ww = bw - 1 + (h3(i, l, 62) * 3.0) as i32;
            let ht = (h as f32 * tall * (0.30 + 0.70 * h3(i, l, 63))) as i32;
            let top = ground - ht;
            let bg = th.sky[2].mix(dark, fade).mix(th.sky[1], 0.2 * r);
            let edge = bg.mix(th.accent2, 0.22);
            let rect = Rect::new(x0, top, ww, ht);
            b.fill(rect, bg);
            b.hline(x0, top - 1, ww, '_', Style::fg(edge));
            b.vline(x0, top, ht, '|', Style::fg(edge));
            b.vline(x0 + ww - 1, top, ht, '|', Style::fg(edge));
            if r > 0.55 {
                let mx = x0 + ww / 2;
                b.vline(mx, top - 3, 2, '|', Style::fg(edge));
                let on = ((t * 0.8 + r * 9.0) as i32) % 2 == 0;
                b.put(mx, top - 4, if on { '*' } else { '.' }, Style::fg(if on { th.bad } else { edge }));
            }
            for wy in (top + 1..ground - 1).step_by(2) {
                for wx in (x0 + 2..x0 + ww - 2).step_by(2) {
                    // Windows switch on and off over minutes, each on its own clock.
                    let id = h3(wx + shift, wy, 64 + l);
                    let lit = h3(wx + shift, wy, 70 + ((t / 24.0 + id * 10.0) as i32)) < 0.36;
                    let warm = if id > 0.85 { th.accent2 } else { th.warn };
                    let c = if lit { bg.mix(warm, 0.45 + 0.35 * l as f32) } else { bg.mix(th.muted, 0.12) };
                    b.put(wx, wy, if lit { '#' } else { '.' }, Style::fg(c));
                }
            }
            if l == 1 && h3(i, 5, 65) > 0.72 {
                let sign = ["HOTEL", "NOODLES", "24H", "BAR", "ARCADE", "CAFE"][(r * 977.0) as usize % 6];
                let c = [th.accent, th.accent2, th.good][(r * 311.0) as usize % 3];
                let flick = h3(i, (t * 6.0) as i32, 66) > 0.03;
                for (j, ch) in sign.chars().enumerate() {
                    let y = top + 2 + j as i32;
                    if y < ground - 1 {
                        b.put(x0 + ww, y, ch, Style::fg(if flick { c } else { bg.mix(c, 0.3) }).on(bg).bold());
                    }
                }
            }
        }
    }
    let road = if th.light { th.muted.mix(th.bg, 0.3) } else { th.sky[0].mix(Rgb(0, 0, 0), 0.35) };
    b.fill(Rect::new(0, ground, w, 3), road);
    for x in 0..w {
        // Wet tarmac picks up the colour above it.
        let up = b.get(x, ground - 4).map(|c| c.fg).unwrap_or(road);
        b.put(x, ground, if h3(x, 1, 67) < 0.4 { ':' } else { '.' }, Style::fg(road.mix(up, 0.45)));
        if (x + (pan * 10.0) as i32) % 8 < 4 {
            b.put(x, ground + 1, '-', Style::fg(road.mix(th.warn, 0.4)));
        }
    }
    for i in 0..4 {
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let span = w as f32 + 50.0;
        let p = (t * (7.0 + 4.0 * h3(i, 1, 68)) + h3(i, 2, 68) * span) % span - 20.0;
        let x = if dir > 0.0 { p } else { w as f32 - p } as i32;
        let y = if dir > 0.0 { ground + 2 } else { ground };
        let (art, lx, tx) = if dir > 0.0 { ("_/=\\_", 5, -1) } else { ("_/=\\_", -1, 5) };
        b.text(x, y, art, Style::fg([th.accent, th.accent2, th.text, th.good][i as usize]).on(road));
        b.put(x + lx, y, if dir > 0.0 { '>' } else { '<' }, Style::fg(th.warn));
        b.put(x + tx, y, '.', Style::fg(th.bad));
    }
    for i in 0..(w * h / 46) {
        let sp = 16.0 + 12.0 * h3(i, 0, 69);
        let k = t * sp / h as f32 + h3(i, 1, 69);
        let y = (k.fract() * h as f32) as i32;
        let x = (h3(i, k as i32, 71) * (w + h / 3) as f32) as i32 - y / 3;
        if let Some(c) = b.get_mut(x, y)
            && (c.ch == ' ' || c.ch == '.') {
                c.ch = if y >= ground { ',' } else { '/' };
                c.fg = c.bg.mix(th.accent2.mix(th.text, 0.5), 0.34);
            }
    }
}

fn aquarium(b: &mut Buffer, t: f32, th: &Theme, pan: f32) {
    let (w, h) = (b.w, b.h);
    let deep = if th.light { th.accent2.mix(th.bg, 0.55) } else { th.sky[0].mix(th.ansi[4], 0.10) };
    let shallow = if th.light { th.bg.mix(th.ansi[6], 0.25) } else { th.sky[1].mix(th.ansi[6], 0.32) };
    for y in 0..h {
        let c = shallow.mix(deep, (y as f32 / h as f32).powf(0.7));
        b.hline(0, y, w, ' ', Style::fg(c).on(c));
    }
    // Light shafts from the surface.
    for y in 0..h * 3 / 5 {
        let fade = 1.0 - y as f32 / (h as f32 * 0.6);
        for x in 0..w {
            let v = noise((x as f32 - y as f32 * 0.9 + pan * 2.0) * 0.07, t * 0.10);
            if v > 0.62 {
                let Some(c) = b.get_mut(x, y) else { continue };
                c.bg = c.bg.mix(th.ansi[14], ((v - 0.62) * fade * 0.55 * 14.0).round() / 14.0);
            }
        }
    }
    for x in 0..w {
        let s = (x as f32 * 0.22 + t * 0.9).sin() + 0.6 * (x as f32 * 0.09 - t * 0.5).sin();
        let c = shallow.mix(th.text, 0.55);
        b.put(x, 1, if s > 0.7 { '^' } else if s < -0.5 { '_' } else { '~' }, Style::fg(c));
    }
    let sand = if th.light { th.warn.mix(th.bg, 0.5) } else { th.warn.mix(deep, 0.66) };
    let floor = |x: f32| h as f32 - 2.4 - 1.6 * noise(x * 0.06, 9.0);
    for x in 0..w {
        let xf = x as f32 + pan * 6.0;
        let f = floor(xf) as i32;
        for y in f..h {
            let n = h3(xf as i32, y, 81);
            let ch = if y == f { '.' } else if n < 0.12 { ',' } else if n < 0.2 { '.' } else if n < 0.215 { 'o' } else { ' ' };
            b.put(x, y, ch, Style::fg(sand.mix(th.warn, 0.4)).on(sand));
        }
    }
    // Weed swaying in the current.
    let shift = (pan * 6.0) as i32;
    for i in (shift / 7 - 1)..((shift + w) / 7 + 2) {
        let r = h3(i, 0, 82);
        if r > 0.62 {
            continue;
        }
        let x = i * 7 + (r * 9.0) as i32 - shift;
        let foot = floor((x + shift) as f32) as i32;
        let tall = 3 + (h3(i, 1, 82) * h as f32 * 0.34) as i32;
        let c = th.good.mix(deep, 0.25 + 0.4 * h3(i, 2, 82));
        for k in 0..tall {
            let s = (t * 1.1 + k as f32 * 0.55 + r * 20.0).sin();
            let dx = (s * k as f32 * 0.16).round() as i32;
            b.put(x + dx, foot - k, if s > 0.0 { ')' } else { '(' }, Style::fg(c.mix(th.good, k as f32 / tall as f32 * 0.4)));
        }
    }
    // Castle.
    if w > 60 {
        let art = ["            |>", "  _ _ _    _|_    _ _ _", " |_|_|_|  |_|_|  |_|_|_|", "  |   |____|_|____|   |", "  | # |  _     _  | # |", "  |   | |_|/^\\|_| |   |", "  |___|____|_|____|___|"];
        let x = (w as f32 * 0.68 - pan * 6.0) as i32;
        let foot = floor(x as f32 + pan * 6.0 + 10.0) as i32;
        for (j, l) in art.iter().enumerate() {
            for (k, ch) in l.chars().enumerate() {
                if ch != ' ' {
                    b.put(x + k as i32, foot - 6 + j as i32, ch, Style::fg(if ch == '#' { th.warn } else { deep.mix(th.muted, 0.75) }));
                }
            }
        }
    }
    // Bubbles in columns.
    for i in 0..(w / 9).max(3) {
        let k = t * (0.10 + 0.08 * h3(i, 0, 83)) + h3(i, 1, 83);
        let col = h3(i, k as i32, 84) * w as f32;
        for j in 0..3 {
            let p = k.fract() - j as f32 * 0.05;
            if p <= 0.0 {
                continue;
            }
            let y = h as f32 - 4.0 - p * (h as f32 - 6.0);
            let x = col + ((y * 0.5 + i as f32) + t).sin() * 1.3;
            let ch = if y < h as f32 * 0.35 { 'O' } else if y < h as f32 * 0.65 { 'o' } else { '.' };
            b.put(x as i32, y as i32, ch, Style::fg(shallow.mix(th.text, 0.6)));
        }
    }
    const FISH: [(&str, &str); 7] = [
        ("><>", "<><"),
        ("><((°>", "<°))><"),
        ("}><((o>", "<o))><{"),
        (">=^->", "<-^=<"),
        ("><{{{*>", "<*}}}><"),
        ("·°><>", "<><°·"),
        ("|\\_/ o\\", "/o \\_/|"),
    ];
    let n = (w * h / 330).clamp(5, 26);
    let cols = [th.accent, th.accent2, th.warn, th.good, th.bad, th.ansi[14], th.ansi[13]];
    for i in 0..n {
        let r = h3(i, 0, 85);
        let k = (r * 977.0) as usize % 7;
        let span = w as f32 + 24.0;
        let p = t * (1.2 + 3.2 * h3(i, 1, 85)) + h3(i, 2, 85) * span;
        let lap = (p / span) as i32;
        let right = h3(i, lap, 86) > 0.5;
        let x = if right { p % span - 12.0 } else { w as f32 + 12.0 - p % span };
        let y = 4.0 + h3(i, lap, 87) * (h as f32 - 11.0) + (t * 0.5 + r * TAU).sin() * 0.9;
        let s = if right { FISH[k].0 } else { FISH[k].1 };
        b.text(x as i32, y as i32, s, Style::fg(cols[(r * 313.0) as usize % cols.len()]).bold());
    }
    // A jellyfish drifting through.
    let jy = h as f32 * 0.35 + (t * 0.16).sin() * h as f32 * 0.16;
    let jx = (w as f32 * 0.24 + (t * 0.07).cos() * w as f32 * 0.12) as i32;
    let c = th.accent2.mix(shallow, 0.2);
    for (j, l) in [" .-\"\"-. ", "( o  o )", " `-..-' "].iter().enumerate() {
        for (k, ch) in l.chars().enumerate() {
            if ch != ' ' {
                b.put(jx + k as i32, jy as i32 + j as i32, ch, Style::fg(c));
            }
        }
    }
    for k in 0..4 {
        for j in 0..3 {
            let s = (t * 1.6 + k as f32 + j as f32 * 0.9 + PI).sin();
            b.put(jx + 2 + k + (s * 0.6).round() as i32, jy as i32 + 3 + j, if s > 0.0 { ')' } else { '(' }, Style::fg(c.mix(deep, 0.2 + j as f32 * 0.2)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_survives_every_size_and_theme() {
        for n in NAMES {
            let mut wp = Wallpaper::default();
            for (w, h) in [(0, 0), (1, 1), (2, 2), (9, 5), (80, 24), (237, 66)] {
                for t in [0.0, 3.3, 7100.0] {
                    let mut b = Buffer::new(w, h);
                    wp.render(n, &mut b, t, &crate::theme::get("dusk"), 2.4);
                    assert_eq!(b.cells.len(), (w * h) as usize);
                }
            }
            for th in crate::theme::names() {
                let mut b = Buffer::new(60, 20);
                wp.render(n, &mut b, 1.0, &crate::theme::get(&th), 0.0);
            }
        }
    }
}
