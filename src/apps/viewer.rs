//! Pictures in cells: two pixels per cell, or shaded ASCII. Animated GIFs play.

use super::{App, Cx, Mouse, Waker};
use crate::cmd::Cmd;
use crate::gfx::*;
use crate::ui::hints;
use crossterm::event::{KeyCode, KeyEvent, MouseEventKind};
use image::AnimationDecoder;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.contains(&e.to_lowercase().as_str()))
}

pub struct Picture {
    /// Frames with the time each ends, in seconds.
    frames: Vec<(image::RgbaImage, f32)>,
    pub size: (u32, u32),
}

/// Decode a file, scaled down to something a screen of cells could use.
pub fn load(p: &Path, max: u32) -> Result<Picture, String> {
    let rd = image::ImageReader::open(p).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
    let gif = rd.format() == Some(image::ImageFormat::Gif);
    let shrink = |i: image::RgbaImage| {
        if i.width().max(i.height()) <= max {
            return i;
        }
        image::DynamicImage::ImageRgba8(i).resize(max, max, FilterType::Triangle).to_rgba8()
    };
    if gif {
        let f = std::io::BufReader::new(std::fs::File::open(p).map_err(|e| e.to_string())?);
        let d = image::codecs::gif::GifDecoder::new(f).map_err(|e| e.to_string())?;
        let (mut frames, mut t, mut size) = (vec![], 0.0, (0, 0));
        for fr in d.into_frames().take(400) {
            let fr = fr.map_err(|e| e.to_string())?;
            let (n, dn) = fr.delay().numer_denom_ms();
            t += (n as f32 / dn.max(1) as f32 / 1000.0).max(0.03);
            let b = fr.into_buffer();
            size = b.dimensions();
            frames.push((shrink(b), t));
        }
        if frames.is_empty() {
            return Err("no frames".into());
        }
        return Ok(Picture { frames, size });
    }
    let mut rd = rd;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(512 << 20);
    rd.limits(lim);
    let i = rd.decode().map_err(|e| e.to_string())?;
    let size = (i.width(), i.height());
    Ok(Picture { frames: vec![(shrink(i.to_rgba8()), 1.0)], size })
}

impl Picture {
    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// Draw centred in `r`. `zoom` 1 fits the image; larger crops around `pan`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, b: &mut Buffer, r: Rect, t: f32, ascii: bool, zoom: f32, pan: (f32, f32), bg: Rgb) {
        let total = self.frames.last().map(|f| f.1).unwrap_or(1.0);
        let at = t % total.max(0.01);
        let img = &self.frames.iter().find(|f| at < f.1).unwrap_or(&self.frames[0]).0;
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        if r.w < 1 || r.h < 1 || iw < 1.0 || ih < 1.0 {
            return;
        }
        let s = (r.w as f32 / iw).min(r.h as f32 * 2.0 / ih) * zoom;
        let (dw, dh) = (iw * s, ih * s);
        let (ox, oy) = ((r.w as f32 - dw) / 2.0 + pan.0, (r.h as f32 * 2.0 - dh) / 2.0 + pan.1);
        // Average the source pixels under one half-cell.
        let px = |x: i32, y: i32| -> Option<Rgb> {
            let (x0, y0) = ((x as f32 - ox) / s, (y as f32 - oy) / s);
            let (x1, y1) = (x0 + 1.0 / s, y0 + 1.0 / s);
            if x1 <= 0.0 || y1 <= 0.0 || x0 >= iw || y0 >= ih {
                return None;
            }
            let (a, c) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
            let (e, f) = ((x1.ceil() as u32).clamp(a + 1, iw as u32), (y1.ceil() as u32).clamp(c + 1, ih as u32));
            let (a, c) = (a.min(iw as u32 - 1), c.min(ih as u32 - 1));
            let (mut sum, mut n) = ([0u32; 4], 0u32);
            let (dx, dy) = (((e - a) / 4).max(1), ((f - c) / 4).max(1));
            for yy in (c..f).step_by(dy as usize) {
                for xx in (a..e).step_by(dx as usize) {
                    let p = img.get_pixel(xx, yy).0;
                    for k in 0..3 {
                        sum[k] += p[k] as u32 * p[3] as u32;
                    }
                    sum[3] += p[3] as u32;
                    n += 1;
                }
            }
            if n == 0 || sum[3] == 0 {
                return None;
            }
            let c = Rgb((sum[0] / sum[3]) as u8, (sum[1] / sum[3]) as u8, (sum[2] / sum[3]) as u8);
            Some(bg.mix(c, sum[3] as f32 / n as f32 / 255.0))
        };
        for y in 0..r.h {
            for x in 0..r.w {
                let (u, d) = (px(x, y * 2), px(x, y * 2 + 1));
                if u.is_none() && d.is_none() {
                    continue;
                }
                let (u, d) = (u.unwrap_or(bg), d.unwrap_or(bg));
                if ascii {
                    let c = u.mix(d, 0.5);
                    let l = c.luma();
                    let l = if bg.luma() > 0.5 { 1.0 - l } else { l };
                    let ch = b" .,:;i1tfLCG08@"[((l * 15.0) as usize).min(14)] as char;
                    let k = 255.0 / (c.0.max(c.1).max(c.2).max(1) as f32);
                    let hue = Rgb((c.0 as f32 * k) as u8, (c.1 as f32 * k) as u8, (c.2 as f32 * k) as u8);
                    b.put(r.x + x, r.y + y, ch, Style::fg(c.mix(hue, 0.45)).on(bg));
                } else {
                    b.put(r.x + x, r.y + y, '▀', Style::fg(u).on(d));
                }
            }
        }
    }
}

type Slot = Arc<Mutex<Option<(PathBuf, Result<Picture, String>)>>>;

pub struct Viewer {
    path: PathBuf,
    siblings: Vec<PathBuf>,
    pic: Option<Result<Picture, String>>,
    slot: Slot,
    wake: Waker,
    ascii: bool,
    zoom: f32,
    pan: (f32, f32),
    drag: Option<(i32, i32)>,
}

impl Viewer {
    pub fn new(p: PathBuf, wake: Waker) -> Viewer {
        let mut siblings: Vec<PathBuf> = p.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_image(p)).collect();
        siblings.sort();
        let mut v = Viewer { path: p.clone(), siblings, pic: None, slot: Default::default(), wake, ascii: false, zoom: 1.0, pan: (0.0, 0.0), drag: None };
        v.open(p);
        v
    }

    fn open(&mut self, p: PathBuf) {
        self.path = p.clone();
        self.pic = None;
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        let (slot, wake) = (self.slot.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let r = load(&p, 1600);
            *slot.lock().unwrap() = Some((p, r));
            wake();
        });
    }

    fn step(&mut self, by: i64) {
        let n = self.siblings.len() as i64;
        if n > 1 {
            let i = self.siblings.iter().position(|p| *p == self.path).unwrap_or(0) as i64;
            self.open(self.siblings[(i + by).rem_euclid(n) as usize].clone());
        }
    }

    fn zoom_by(&mut self, k: f32) {
        let z = (self.zoom * k).clamp(1.0, 16.0);
        let r = z / self.zoom;
        self.pan = if z == 1.0 { (0.0, 0.0) } else { (self.pan.0 * r, self.pan.1 * r) };
        self.zoom = z;
    }
}

impl App for Viewer {
    fn title(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
    fn icon(&self) -> &'static str {
        "##"
    }
    fn size(&self) -> (i32, i32) {
        (84, 30)
    }
    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        let r = Rect::new(0, 0, b.w, b.h - 1);
        let mut info = String::new();
        match &self.pic {
            None => b.text_center(r, r.h / 2, "Loading…", Style::fg(th.muted)),
            Some(Err(e)) => b.text_center(r, r.h / 2, &format!("Cannot show this picture: {e}"), Style::fg(th.bad)),
            Some(Ok(p)) => {
                p.draw(b, r, cx.t as f32, self.ascii, self.zoom, self.pan, th.bg);
                info = format!("{}×{}  {:.0}% ", p.size.0, p.size.1, self.zoom * 100.0);
            }
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        let x = b.text_right(b.w, y, &info, Style::fg(th.muted));
        hints(b, 1, y, x - 2, &[("←→", "browse"), ("+-", "zoom"), ("A", if self.ascii { "pixels" } else { "ascii" }), ("0", "fit")], th);
    }
    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        let zoomed = self.zoom > 1.0;
        match k.code {
            KeyCode::Left if zoomed => self.pan.0 += 6.0,
            KeyCode::Right if zoomed => self.pan.0 -= 6.0,
            KeyCode::Up if zoomed => self.pan.1 += 6.0,
            KeyCode::Down if zoomed => self.pan.1 -= 6.0,
            KeyCode::Left | KeyCode::Up | KeyCode::Char('p') => self.step(-1),
            KeyCode::Right | KeyCode::Down | KeyCode::Char('n' | ' ') => self.step(1),
            KeyCode::Char('+' | '=') => self.zoom_by(1.4),
            KeyCode::Char('-') => self.zoom_by(1.0 / 1.4),
            KeyCode::Char('0') => self.zoom_by(0.0),
            KeyCode::Char('a') => self.ascii = !self.ascii,
            KeyCode::Char('q') | KeyCode::Esc => *cx.close = true,
            _ => {}
        }
    }
    fn mouse(&mut self, m: Mouse, _cx: &mut Cx) {
        match m.kind {
            MouseEventKind::ScrollUp => self.zoom_by(1.2),
            MouseEventKind::ScrollDown => self.zoom_by(1.0 / 1.2),
            MouseEventKind::Down(_) => self.drag = Some((m.x, m.y)),
            MouseEventKind::Drag(_) => {
                if let Some((x, y)) = self.drag.replace((m.x, m.y))
                    && self.zoom > 1.0 {
                        self.pan.0 += (m.x - x) as f32;
                        self.pan.1 += (m.y - y) as f32 * 2.0;
                    }
            }
            MouseEventKind::Up(_) => self.drag = None,
            _ => {}
        }
    }
    fn poll(&mut self, _cx: &mut Cx) -> bool {
        match self.slot.lock().unwrap().take() {
            Some((p, r)) if p == self.path => {
                self.pic = Some(r);
                true
            }
            _ => false,
        }
    }
    fn file(&self) -> Option<&Path> {
        Some(&self.path)
    }
    fn fps(&self) -> u32 {
        if matches!(&self.pic, Some(Ok(p)) if p.animated()) { 20 } else { 0 }
    }
    fn menu(&mut self, _x: i32, _y: i32) -> Vec<(String, Cmd)> {
        self.path.parent().map(|d| vec![("Show folder in Files".into(), Cmd::OpenPath(d.to_path_buf()))]).unwrap_or_default()
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("viewer", Some(self.path.clone())))
    }
}
