//! Pictures of the screen. The font comes along in the program, so they look the same
//! everywhere, and can be made on a machine that has no fonts at all.

use crate::gfx::{Buffer, Rect, Rgb, attr};
use ab_glyph::{Font, FontRef, Glyph, Point, PxScale};
use std::path::Path;

struct Image {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Image {
    fn mix(&mut self, x: i32, y: i32, c: Rgb, a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0.0 {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 3;
        let p = Rgb(self.px[i], self.px[i + 1], self.px[i + 2]).mix(c, a.min(1.0));
        self.px[i..i + 3].copy_from_slice(&[p.0, p.1, p.2]);
    }
    /// Fill part of a cell, in eighths of it.
    fn part(&mut self, cell: (i32, i32, i32, i32), (x0, y0, x1, y1): (i32, i32, i32, i32), c: Rgb, a: f32) {
        let (x, y, w, h) = cell;
        for j in y + h * y0 / 8..y + h * y1 / 8 {
            for i in x + w * x0 / 8..x + w * x1 / 8 {
                self.mix(i, j, c, a);
            }
        }
    }
}

/// Blocks and dots have to meet exactly, so they are drawn, not looked up.
fn shape(im: &mut Image, cell: (i32, i32, i32, i32), ch: char, c: Rgb) -> bool {
    let n = ch as i32;
    let mut part = |r, a| im.part(cell, r, c, a);
    match ch {
        '▀' => part((0, 0, 8, 4), 1.0),
        '▁'..='█' => part((0, 8 - (n - 0x2580), 8, 8), 1.0),
        '▉'..='▏' => part((0, 0, 8 - (n - 0x2588), 8), 1.0),
        '▐' => part((4, 0, 8, 8), 1.0),
        '░' | '▒' | '▓' => part((0, 0, 8, 8), (n - 0x2590) as f32 * 0.25),
        '▔' => part((0, 0, 8, 1), 1.0),
        '▕' => part((7, 0, 8, 8), 1.0),
        '▖'..='▟' => {
            // Quarters: upper left, upper right, lower left, lower right.
            let q = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(n - 0x2596) as usize];
            for (bit, r) in [(1, (0, 0, 4, 4)), (2, (4, 0, 8, 4)), (4, (0, 4, 4, 8)), (8, (4, 4, 8, 8))] {
                if q & bit != 0 {
                    part(r, 1.0);
                }
            }
        }
        '\u{2800}'..='\u{28ff}' => {
            let (x, y, w, h) = cell;
            let r = w as f32 * 0.11;
            for (bit, (i, j)) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)].into_iter().enumerate() {
                if n >> bit & 1 == 0 {
                    continue;
                }
                let (cx, cy) = (x as f32 + w as f32 * (0.27 + 0.46 * i as f32), y as f32 + h as f32 * (0.125 + 0.25 * j as f32));
                for py in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
                    for px in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
                        let d = ((px as f32 + 0.5 - cx).powi(2) + (py as f32 + 0.5 - cy).powi(2)).sqrt();
                        im.mix(px, py, c, r + 0.5 - d);
                    }
                }
            }
        }
        _ => return false,
    }
    true
}

/// Draw part of the screen.
fn draw(b: &Buffer, r: Rect) -> Image {
    // Big enough to read when shared, without a wall of screens becoming enormous.
    let em = if r.w * r.h > 30_000 { 20.0 } else { 30.0 };
    let (cw, ch) = ((em * 0.6) as i32, (em * 1.32) as i32);
    let mut im = Image { w: (r.w * cw) as usize, h: (r.h * ch) as usize, px: vec![] };
    im.px = vec![0; im.w * im.h * 3];
    let font = |b: &'static [u8]| FontRef::try_from_slice(b).expect("the built-in font");
    let fonts = [font(include_bytes!("fonts/mono-regular.ttf")), font(include_bytes!("fonts/mono-bold.ttf"))];
    // ab_glyph scales by the font's full height, not by its em.
    let scale = |f: &FontRef| PxScale::from(em * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0));
    let cells: Vec<_> = (0..r.h).flat_map(|y| (0..r.w).map(move |x| (x, y))).filter_map(|(x, y)| Some((x, y, *b.get(r.x + x, r.y + y)?))).collect();
    let colours = |c: &crate::gfx::Cell| {
        let (f, g) = if c.attrs & attr::REVERSE != 0 { (c.bg, c.fg) } else { (c.fg, c.bg) };
        (if c.attrs & attr::DIM != 0 { f.mix(g, 0.4) } else { f }, g)
    };
    for (x, y, c) in &cells {
        im.part((x * cw, y * ch, cw, ch), (0, 0, 8, 8), colours(c).1, 1.0);
    }
    for (x, y, c) in &cells {
        let (px, py) = (x * cw, y * ch);
        let ink = colours(c).0;
        if !matches!(c.ch, '\0'..=' ') && !shape(&mut im, (px, py, cw, ch), c.ch, ink) {
            let f = &fonts[(c.attrs & attr::BOLD != 0) as usize];
            let id = f.glyph_id(c.ch);
            let at = Point { x: px as f32, y: py as f32 + em * 1.02 };
            if id.0 == 0 {
                // Something the font lacks still took up room.
                for i in cw / 5..cw - cw / 5 {
                    im.mix(px + i, py + ch * 3 / 4, ink, 0.6);
                }
            } else if let Some(o) = f.outline_glyph(Glyph { id, scale: scale(f), position: at }) {
                let q = o.px_bounds();
                // Lines have to join the ones next to them, so they stop at the edge.
                let cut = matches!(c.ch, '─'..='╿');
                let slant = c.attrs & attr::ITALIC != 0;
                o.draw(|gx, gy, a| {
                    let gy = q.min.y as i32 + gy as i32;
                    let lean = if slant { ((at.y - gy as f32) * 0.18).round() as i32 } else { 0 };
                    let gx = q.min.x as i32 + gx as i32 + lean;
                    if !cut || (px..px + cw).contains(&gx) && (py..py + ch).contains(&gy) {
                        im.mix(gx, gy, ink, a);
                    }
                });
            }
        }
        for (bit, at) in [(attr::UNDERLINE, 0.88), (attr::STRIKE, 0.52)] {
            if c.attrs & bit != 0 {
                for i in 0..cw {
                    for k in 0..(ch / 20).max(1) {
                        im.mix(px + i, py + (ch as f32 * at) as i32 + k, ink, 1.0);
                    }
                }
            }
        }
    }
    im
}

/// Save part of the screen as a PNG.
pub fn save(b: &Buffer, r: Rect, p: &Path) -> Result<(), String> {
    let im = draw(b, r);
    let mut out = vec![];
    let e = image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Default, image::codecs::png::FilterType::Adaptive);
    image::ImageEncoder::write_image(e, &im.px, im.w as u32, im.h as u32, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    std::fs::File::create_new(p).and_then(|mut f| std::io::Write::write_all(&mut f, &out)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Style;

    #[test]
    fn letters_and_blocks_land_in_their_cells() {
        let (ink, bg) = (Rgb(255, 255, 255), Rgb(0, 0, 0));
        let st = Style::fg(ink).on(bg);
        let mut b = Buffer::new(6, 1);
        b.text(0, 0, "H█ ▄⣿日", st);
        let im = draw(&b, b.area());
        let (cw, ch) = (im.w / 6, im.h);
        let lit = |c: usize, top: usize, end: usize| (top..end).flat_map(|y| (c * cw..(c + 1) * cw).map(move |x| (x, y))).filter(|(x, y)| im.px[(y * im.w + x) * 3] > 128).count() as f32 / (cw * (end - top)) as f32;
        assert!((0.1..0.5).contains(&lit(0, 0, ch)), "{}", lit(0, 0, ch));
        assert_eq!(lit(1, 0, ch), 1.0);
        assert_eq!(lit(2, 0, ch), 0.0);
        assert_eq!((lit(3, 0, ch / 2), lit(3, ch / 2 + 1, ch)), (0.0, 1.0));
        assert!((0.1..0.5).contains(&lit(4, 0, ch)));
    }

    #[test]
    fn the_font_has_what_the_desktop_draws_with() {
        let f = FontRef::try_from_slice(include_bytes!("fonts/mono-regular.ttf")).unwrap();
        for c in "╭╮╰╯─│┃━═║┌┐└┘┏┓┗┛╔╗╚╝●○›‹▶◀·…≡╧╤↑↓←→×✓❯żółąęЖΩ".chars() {
            assert_ne!(f.glyph_id(c).0, 0, "{c}");
        }
    }
}
