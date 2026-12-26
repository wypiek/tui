//! Painting a frame, back to front.

use super::*;
use crate::apps::BUILTIN;
use crate::apps::help::LOGO;
use crate::render::CursorShape;
use crate::ui::hints;
use chrono::Local;

const SCRAMBLE: &[u8] = b"#%&@$*+=-:;!?/\\|<>~^";

fn junk(x: i32, y: i32, t: f64) -> char {
    SCRAMBLE[(hash2(x.wrapping_add((t * 30.0) as i32 * 31), y) * SCRAMBLE.len() as f32) as usize % SCRAMBLE.len()] as char
}

/// Copy `src` onto `dst` at `at`, clipped to `clip`.
fn blit(dst: &mut Buffer, src: &Buffer, at: (i32, i32), clip: Rect) {
    for y in 0..src.h.min(clip.bottom() - at.1) {
        for x in 0..src.w.min(clip.right() - at.0) {
            if clip.contains(at.0 + x, at.1 + y)
                && let Some(d) = dst.get_mut(at.0 + x, at.1 + y) {
                    *d = src.cells[(y * src.w + x) as usize];
                }
        }
    }
}

impl Desktop {
    pub(super) fn frame(&mut self, now: f64) -> std::io::Result<()> {
        self.dirty = false;
        self.drawn = now;
        self.ghosts.retain(|g| now - g.at < wm::GLIDE);
        self.toasts.retain(|t| now < t.until);
        if self.osd.as_ref().is_some_and(|o| now >= o.2) {
            self.osd = None;
        }
        let mut s = std::mem::take(&mut self.screen);
        let pos = self.ws_pos(now);
        let sliding = now - self.ws_at < wm::GLIDE;
        let special = self.saver || self.lock.is_some();
        let fps = self.wall_fps();
        if self.wall_at < 0.0 || sliding || self.wall_visible(now) && fps > 0.0 && now >= self.wall_at + 1.0 / fps * 0.9 {
            self.wall.resize(s.w, s.h);
            let name = if special { &self.cfg.screensaver } else { &self.cfg.wallpaper };
            // Held still means still, so time stops as well.
            let t = if self.cfg.wallpaper_fps == 0 && !special { 40.0 } else { (now % 7200.0) as f32 };
            self.wallpaper.render(name, &mut self.wall, t, &self.th, if special { 0.0 } else { pos });
            self.wall_at = now;
        }
        s.cells.clone_from(&self.wall.cells);
        let mut cursor = None;
        if special {
            self.draw_away(&mut s, now, &mut cursor);
        } else {
            self.draw_desktop(&mut s, now);
            cursor = self.draw_windows(&mut s, now, pos);
            let full = self.windows.iter().any(|w| w.ws == self.ws && !w.min && w.mode == Mode::Full && Some(w.id) == self.focus) && matches!(self.overlay, Overlay::None);
            if !full {
                self.draw_bar(&mut s);
            } else {
                self.hits.clear();
            }
            if self.draw_overlay(&mut s, now, &mut cursor) {
                // The overlay owns the keyboard; the window's cursor is gone.
            }
            self.draw_toasts(&mut s, now);
            self.draw_osd(&mut s);
            if now < self.splash_until {
                self.draw_splash(&mut s, now);
                cursor = None;
            }
        }
        if self.con_mouse.is_some() {
            let (x, y) = self.pointer;
            if let Some(c) = s.get_mut(x, y) {
                (c.fg, c.bg) = (c.bg, self.th.accent);
            }
        }
        let t0 = Instant::now();
        let r = self.rend.flush(&mut s, cursor);
        // Smoothed write time per frame. A pipe that blocks is a slow link.
        self.slow = self.slow * 0.9 + t0.elapsed().as_secs_f64() * 0.1;
        self.screen = s;
        r
    }

    fn draw_desktop(&mut self, s: &mut Buffer, _now: f64) {
        let th = &self.th;
        let area = Rect::new(0, if self.cfg.bar == "bottom" { 0 } else { 1 }, s.w, s.h - 1);
        self.icon_hits.clear();
        if self.cfg.desktop_clock && s.w > 40 && s.h > 14 {
            let t = apps::calendar::clock(self.cfg.clock_24h);
            let w = big_width(&t);
            let (x, y) = ((s.w - w) / 2, area.y + (area.h / 6).max(2));
            {
                let (dx, dy) = (1, 1);
                // A soft halo of darkness keeps it legible over any scene.
                s.fade(Rect::new(x - 3 + dx, y - 2 + dy, w + 4, 6), th.sky[0], 0.28);
            }
            let ink = if th.light { th.text } else { Rgb(255, 250, 244) };
            big_text(s, x, y, &t, |_, r| ink.mix(th.accent, r as f32 * 0.22));
            let d = Local::now().format("%A, %-d %B").to_string();
            s.text_center(Rect::new(0, 0, s.w, s.h), y + 3, &d, Style::fg(ink.mix(th.sky[2], 0.15)));
        }
        if self.cfg.desktop_icons && s.w > 60 && s.h > 14 {
            let per = ((area.h - 1) / 5).max(1);
            let order = ["terminal", "files", "editor", "monitor", "calendar", "calculator", "settings", "help"];
            for (i, id) in order.iter().enumerate() {
                let Some(k) = BUILTIN.iter().position(|a| a.id == *id) else { continue };
                let (c, r) = (i as i32 / per, i as i32 % per);
                let q = Rect::new(2 + c * 13, area.y + 1 + r * 5, 11, 4);
                let hot = q.contains(self.pointer.0, self.pointer.1);
                let ink = if th.light { th.text } else { th.text.mix(Rgb(255, 255, 255), 0.3) };
                s.fade(q, if hot { th.accent } else { th.sky[0] }, if hot { 0.35 } else { 0.38 });
                for (j, l) in BUILTIN[k].art.iter().enumerate() {
                    let x = q.x + (q.w - text_width(l)) / 2;
                    for (m, ch) in l.chars().enumerate().filter(|x| x.1 != ' ') {
                        let line = "|-.'_/\\+".contains(ch);
                        let c = if line { ink.mix(th.sky[1], if hot { 0.0 } else { 0.25 }) } else { th.accent };
                        s.put(x + m as i32, q.y + j as i32, ch, Style::fg(c).bold());
                    }
                }
                s.text_center(q, q.y + 3, BUILTIN[k].name, Style::fg(ink));
                self.icon_hits.push((q, k));
            }
        }
    }

    fn draw_windows(&mut self, s: &mut Buffer, now: f64, pos: f32) -> Option<(i32, i32, CursorShape)> {
        let (ws, focus) = (self.ws, self.focus);
        // Let each visible app paint into its own buffer first.
        let ids: Vec<u32> = self.windows.iter().filter(|w| w.ws == ws || pos.fract() != 0.0).map(|w| w.id).collect();
        for id in ids {
            let Some(w) = self.win(id) else { continue };
            let fps = w.app.fps();
            if w.dirty || fps > 0 && now >= w.drawn + 0.9 / fps as f64 {
                w.dirty = false;
                w.drawn = now;
                let mut b = std::mem::take(&mut w.buf);
                self.with_app(id, |a, cx| a.render(&mut b, cx));
                if let Some(w) = self.win(id) {
                    w.buf = b;
                    w.title = w.app.title();
                }
            }
        }
        let mut order: Vec<usize> = (0..self.windows.len()).collect();
        order.sort_by_key(|&i| self.windows[i].seen);
        let shade = self.th.shade();
        let mut cursor = None;
        let zone = match &self.drag {
            Some(Drag::Move(id, _, _, true, Some(z))) => Some((*id, *z)),
            _ => None,
        };
        for i in order {
            let w = &self.windows[i];
            let dx = ((w.ws as f32 - pos) * s.w as f32).round() as i32;
            let mut r = w.visual(now);
            if dx.abs() >= s.w || w.min && !w.gliding(now) || w.ws != ws && now - self.ws_at >= wm::GLIDE {
                continue;
            }
            r.x += dx;
            if let Some((_, z)) = zone.filter(|z| z.0 == w.id) {
                let p = wm::place(z, r, self.area(), s.area());
                s.fade(p, self.th.accent, 0.30);
                s.frame(p, &self.border, Style::fg(self.th.accent).bold());
            }
            let mode = self.shown_mode(w);
            let boxed = !matches!(mode, Mode::Full | Mode::Max);
            let age = ((now - w.born) / wm::GLIDE) as f32;
            let under = (age < 1.0 || w.min).then(|| s.clone());
            if boxed && self.cfg.shadows {
                s.fade(Rect::new(r.right(), r.y + 1, 2, r.h), shade, 0.42);
                s.fade(Rect::new(r.x + 2, r.bottom(), r.w - 2, 1), shade, 0.42);
            }
            let front = Some(w.id) == focus;
            self.paint_window(s, w, r, front);
            if self.cfg.glass > 0 && mode != Mode::Full {
                self.glass(s, r);
            }
            if let Some(u) = under {
                // Opening resolves out of noise; minimising melts back into it.
                let p = if w.min { 1.0 - ((now - w.at) / wm::GLIDE) as f32 } else { age };
                for y in r.y.max(0)..r.bottom().min(s.h) {
                    for x in r.x.max(0)..r.right().min(s.w) {
                        let k = (y * s.w + x) as usize;
                        let h = hash2(x, y) * 0.9;
                        if h > p {
                            s.cells[k] = u.cells[k];
                            if h < p + 0.22 {
                                s.cells[k].ch = junk(x, y, now);
                                s.cells[k].fg = self.th.accent.mix(self.th.accent2, h);
                            }
                        }
                    }
                }
            }
            if front && !w.gliding(now) && dx == 0 && !matches!(self.overlay, Overlay::Overview) {
                let i = wm::inner(r, mode);
                cursor = w.app.cursor().filter(|c| c.0 >= 0 && c.1 >= 0 && c.0 < i.w && c.1 < i.h).map(|(x, y, sh)| (i.x + x, i.y + y, sh));
            }
        }
        for g in &self.ghosts {
            let p = ((now - g.at) / wm::GLIDE) as f32;
            let dx = ((g.ws as f32 - pos) * s.w as f32).round() as i32;
            for y in 0..g.buf.h {
                for x in 0..g.buf.w {
                    let h = hash2(x, y);
                    // Cells let go at random, and drift down as they fade.
                    let fall = (p * p * 3.0 * h) as i32;
                    let c = g.buf.cells[(y * g.buf.w + x) as usize];
                    if let Some(d) = s.get_mut(g.r.x + dx + x, g.r.y + y + fall)
                        && h > p * 1.1 {
                            d.bg = c.bg.mix(d.bg, p);
                            d.fg = c.fg.mix(d.bg, p);
                            d.ch = if h < p + 0.3 && c.ch != ' ' && c.ch != '\0' { if h < p + 0.12 { '.' } else { ':' } } else { c.ch };
                            d.attrs = c.attrs;
                        }
                }
            }
        }
        cursor
    }

    /// Blend window backgrounds with the scene behind.
    fn glass(&self, s: &mut Buffer, r: Rect) {
        let a = self.cfg.glass as f32 / 100.0;
        for y in r.y.max(0)..r.bottom().min(s.h) {
            for x in r.x.max(0)..r.right().min(s.w) {
                let k = (y * s.w + x) as usize;
                let (Some(w), c) = (self.wall.cells.get(k), &mut s.cells[k]) else { continue };
                if c.bg == self.th.bg {
                    c.bg = c.bg.mix(w.bg, a);
                    // The scene's own glyphs show faintly through empty cells.
                    if c.ch == ' ' && w.ch != ' ' && w.ch != '\0' {
                        c.ch = w.ch;
                        c.fg = c.bg.mix(w.fg, a * 0.5);
                        c.attrs = 0;
                    }
                }
            }
        }
    }

    pub(super) fn paint_window(&self, s: &mut Buffer, w: &Window, r: Rect, front: bool) {
        let th = &self.th;
        let mode = self.shown_mode(w);
        let i = wm::inner(r, mode);
        s.fill(r, th.bg);
        blit(s, &w.buf, (i.x, i.y), i);
        if mode == Mode::Full {
            return;
        }
        let line = if front { th.accent } else { th.border };
        if mode == Mode::Max {
            s.fill(Rect::new(r.x, r.y, r.w, 1), th.surface);
        } else {
            s.frame(r, &self.border, Style::fg(line));
            if front {
                // The border runs from one accent to the other, corner to corner.
                let n = (r.w + r.h * 2).max(1) as f32;
                let mut paint = |x: i32, y: i32| {
                    if let Some(c) = s.get_mut(x, y) {
                        c.fg = th.accent.mix(th.accent2, ((x - r.x) + (y - r.y) * 2) as f32 / n);
                    }
                };
                for x in r.x..r.right() {
                    paint(x, r.y);
                    paint(x, r.bottom() - 1);
                }
                for y in r.y..r.bottom() {
                    paint(r.x, y);
                    paint(r.right() - 1, y);
                }
            }
        }
        if r.w >= 14 {
            let bx = r.right() - 11;
            for (k, (t, c)) in [("[-]", th.warn), ("[+]", th.good), ("[x]", th.bad)].into_iter().enumerate() {
                let st = Style::fg(if front { c } else { th.muted });
                s.text(bx + k as i32 * 3, r.y, t, if front { st.bold() } else { st });
            }
            let title = if w.title.is_empty() { w.app.title() } else { w.title.clone() };
            let x = s.text(r.x + 2, r.y, " ", Style::fg(line));
            let x = s.text(x, r.y, w.app.icon(), Style::fg(if front { th.accent2 } else { th.muted }).bold());
            let st = if front { Style::fg(th.text).bold() } else { Style::fg(th.muted) };
            let x = s.text_max(x + 1, r.y, bx - x - 3, &title, st);
            s.put(x, r.y, ' ', st);
            s.put(r.x + 5, r.y, ' ', st);
        }
    }

    // ── bar ─────────────────────────────────────────────────────────────────

    fn draw_bar(&mut self, s: &mut Buffer) {
        let th = self.th.clone();
        let y = if self.cfg.bar == "bottom" { s.h - 1 } else { 0 };
        let mut hits = vec![];
        s.fill(Rect::new(0, y, s.w, 1), th.surface);
        let logo = " TUI ";
        s.text(0, y, logo, Style::fg(th.on(th.accent)).on(th.accent).bold());
        hits.push((Rect::new(0, y, 5, 1), Hit::Cmd(Cmd::Launcher)));
        if self.window_mode {
            hints(s, 7, y, s.w - 8, &[("Arrows", "move"), ("Shift+Arrows", "resize"), ("HJKL", "snap"), ("M", "maximise"), ("Tab", "next"), ("1-9", "send"), ("Enter", "done")], &th);
            self.hits = hits;
            return;
        }
        let mut x = 6;
        for n in 0..self.cfg.workspaces {
            let on = n == self.ws;
            let used = self.windows.iter().any(|w| w.ws == n);
            let st = if on { Style::fg(th.text).on(th.sel).bold() } else { Style::fg(if used { th.accent } else { th.muted }) };
            s.text(x, y, &format!(" {} ", n + 1), st);
            hits.push((Rect::new(x, y, 3, 1), Hit::Cmd(Cmd::Workspace(n))));
            x += 3;
        }
        x += 1;

        // Right side: the most useful first, dropped from the left when tight.
        let st = self.sys.stats.lock().unwrap().clone();
        let mut r = s.w - 1;
        let room = s.w;
        let f = if self.cfg.clock_24h { "%a %-d %b  %H:%M" } else { "%a %-d %b  %-I:%M %p" };
        let clock = Local::now().format(if room < 70 { if self.cfg.clock_24h { "%H:%M" } else { "%-I:%M" } } else { f }).to_string();
        let seg = |s: &mut Buffer, r: &mut i32, parts: &[(&str, Rgb, bool)], hit: Hit, hits: &mut Vec<(Rect, Hit)>| {
            let w: i32 = parts.iter().map(|p| text_width(p.0)).sum();
            let x0 = *r - w;
            let mut x = x0;
            for (t, c, bold) in parts {
                let st = Style::fg(*c);
                x = s.text(x, y, t, if *bold { st.bold() } else { st });
            }
            hits.push((Rect::new(x0 - 1, y, w + 2, 1), hit));
            *r = x0 - 3;
        };
        seg(s, &mut r, &[(&clock, th.text, true)], Hit::Cmd(Cmd::App("calendar".into())), &mut hits);
        if self.unread > 0 {
            seg(s, &mut r, &[(&format!("({})", self.unread), th.warn, true)], Hit::Inbox, &mut hits);
        } else if !self.notes.is_empty() && room >= 70 {
            seg(s, &mut r, &[("( )", th.muted, false)], Hit::Inbox, &mut hits);
        }
        if let Some((p, ch)) = st.battery {
            let c = if ch { th.good } else if p < 15 { th.bad } else if p < 30 { th.warn } else { th.text };
            seg(s, &mut r, &[(if ch { "bat+ " } else { "bat " }, th.muted, false), (&format!("{p}%"), c, false)], Hit::Cmd(Cmd::PowerMenu), &mut hits);
        }
        if room >= 70
            && let Some((v, m)) = st.volume {
                let t = if m { "mute".to_string() } else { format!("{v}%") };
                seg(s, &mut r, &[("vol ", th.muted, false), (&t, if m { th.muted } else { th.text }, false)], Hit::Volume, &mut hits);
            }
        if room >= 90 {
            let nm = self.installed.bins.binary_search(&"nmtui".to_string()).is_ok();
            let hit = Hit::Cmd(if nm { Cmd::Run("nmtui".into()) } else { Cmd::App("monitor".into()) });
            match &st.net {
                Some(n) => seg(s, &mut r, &[("net ", th.muted, false), (&ellipsize(n, 14), th.text, false)], hit, &mut hits),
                None => seg(s, &mut r, &[("offline", th.muted, false)], hit, &mut hits),
            }
        }
        if room >= 60 {
            let m = st.mem_used as f32 / st.mem_total.max(1) as f32;
            seg(s, &mut r, &[("mem ", th.muted, false), (&format!("{:.0}%", m * 100.0), if m > 0.9 { th.bad } else { th.text }, false)], Hit::Cmd(Cmd::App("monitor".into())), &mut hits);
            let mut g: String = st.cpu_hist.iter().rev().take(8).map(|v| spark(v.max(0.08))).collect::<Vec<_>>().into_iter().rev().collect();
            while g.chars().count() < 8 {
                g.insert(0, spark(0.08));
            }
            seg(s, &mut r, &[("cpu ", th.muted, false), (&g, th.accent2, false), (&format!(" {:>3.0}%", st.cpu * 100.0), th.text, false)], Hit::Cmd(Cmd::App("monitor".into())), &mut hits);
        }
        if self.passthrough {
            seg(s, &mut r, &[(" keys to program ", th.warn, true)], Hit::Cmd(Cmd::Passthrough), &mut hits);
        }
        if self.tiled[self.ws] {
            seg(s, &mut r, &[("tiled", th.accent2, false)], Hit::Cmd(Cmd::Tile), &mut hits);
        }

        // Tasks share what is left in the middle.
        let ids: Vec<usize> = (0..self.windows.len()).filter(|&i| self.windows[i].ws == self.ws).collect();
        let space = r - x;
        if !ids.is_empty() && space > 6 {
            let w = (space / ids.len() as i32).clamp(6, 22);
            for i in ids {
                if x + w > r + 1 {
                    s.put(x, y, '…', Style::fg(th.muted));
                    break;
                }
                let (id, min, icon, title) = (self.windows[i].id, self.windows[i].min, self.windows[i].app.icon(), &self.windows[i].title);
                let on = Some(id) == self.focus;
                let q = Rect::new(x, y, w - 1, 1);
                if on {
                    s.tint(q, th.sel);
                }
                let fg = if on { th.text } else if min { th.border.mix(th.muted, 0.6) } else { th.muted };
                s.text(x + 1, y, icon, Style::fg(if on { th.accent } else { fg }).bold());
                let t = if min { format!("({title})") } else { title.clone() };
                s.text_max(x + 4, y, w - 6, &t, Style::fg(fg));
                hits.push((q, Hit::Task(id)));
                x += w;
            }
        }
        self.hits = hits;
    }

    // ── overlays ────────────────────────────────────────────────────────────

    fn boxed(&self, s: &mut Buffer, r: Rect, title: &str) {
        let th = &self.th;
        s.fade(Rect::new(r.right(), r.y + 1, 2, r.h), th.shade(), 0.45);
        s.fade(Rect::new(r.x + 2, r.bottom(), r.w - 2, 1), th.shade(), 0.45);
        s.fill(r, th.bg);
        s.frame(r, &self.border, Style::fg(th.accent));
        if !title.is_empty() {
            s.text_max(r.x + 2, r.y, r.w - 4, &format!(" {title} "), Style::fg(th.text).bold());
        }
    }

    fn draw_overlay(&mut self, s: &mut Buffer, now: f64, cursor: &mut Option<(i32, i32, CursorShape)>) -> bool {
        let th = self.th.clone();
        let mut ov = std::mem::replace(&mut self.overlay, Overlay::None);
        let full = s.area();
        match &mut ov {
            Overlay::None => {}
            Overlay::Overview => {
                *cursor = None;
                hints(s, 2, if self.cfg.bar == "bottom" { 0 } else { s.h - 1 }, s.w - 4, &[("Arrows", "choose"), ("Enter", "open"), ("Q", "close window"), ("Esc", "back")], &th);
            }
            Overlay::Launcher(l) => {
                let k = ((now - l.opened) / 0.16).clamp(0.0, 1.0) as f32;
                s.fade(Rect::new(0, 0, s.w, s.h), th.shade(), 0.32 * k);
                let (x, y) = l.draw(s, &th, &self.border, now);
                *cursor = Some((x, y, CursorShape::Bar));
            }
            Overlay::Menu(m) => {
                *cursor = None;
                self.boxed(s, m.r, "");
                for (i, (t, _)) in m.items.iter().enumerate() {
                    let q = Rect::new(m.r.x + 1, m.r.y + 1 + i as i32, m.r.w - 2, 1);
                    if m.sel == Some(i) {
                        s.tint(q, th.sel);
                    }
                    s.text_max(q.x + 1, q.y, q.w - 2, t, Style::fg(th.text));
                }
            }
            Overlay::Confirm(c) => {
                *cursor = None;
                s.fade(full, th.shade(), 0.45);
                let w = 58.min(s.w);
                let mut lines = vec![String::new()];
                for word in c.text.split(' ') {
                    if text_width(lines.last().unwrap()) + text_width(word) + 1 > w - 6 {
                        lines.push(String::new());
                    }
                    let l = lines.last_mut().unwrap();
                    if !l.is_empty() {
                        l.push(' ');
                    }
                    l.push_str(word);
                }
                let r = full.centered(w, lines.len() as i32 + 6);
                self.boxed(s, r, "Are you sure?");
                for (i, l) in lines.iter().enumerate() {
                    s.text_max(r.x + 3, r.y + 2 + i as i32, r.w - 6, l, Style::fg(th.text));
                }
                let y = r.bottom() - 2;
                for (x, t, on, col) in [(r.right() - 24, "  Cancel  ", !c.yes, th.accent), (r.right() - 12, "   Yes   ", c.yes, th.bad)] {
                    let st = if on { Style::fg(th.on(col)).on(col).bold() } else { Style::fg(th.text).on(th.surface) };
                    s.text(x, y, t, st);
                }
                c.r = r;
            }
            Overlay::Power(sel, r) => {
                *cursor = None;
                s.fade(full, th.shade(), 0.5);
                *r = full.centered(44, 13);
                self.boxed(s, *r, "Leaving?");
                for (i, (k, t, d)) in super::input::POWER.iter().enumerate() {
                    let y = r.y + 2 + i as i32 * 2;
                    if i == *sel {
                        s.tint(Rect::new(r.x + 1, y, r.w - 2, 1), th.sel);
                        s.put(r.x + 1, y, '▌', Style::fg(th.accent));
                    }
                    s.text(r.x + 3, y, &format!("[{k}]"), Style::fg(th.accent).bold());
                    s.text(r.x + 8, y, t, Style::fg(th.text).bold());
                    s.text_right(r.right() - 3, y, d, Style::fg(th.muted));
                }
            }
            Overlay::Inbox(top) => {
                *cursor = None;
                let w = 46.min(s.w);
                let area = self.area();
                let h = (self.notes.len() as i32 * 3 + 3).clamp(5, (area.h - 1).max(5));
                let y = if self.cfg.bar == "bottom" { area.bottom() - h } else { area.y };
                let r = Rect::new(s.w - w - 1, y, w, h);
                self.boxed(s, r, "Notifications");
                let fit = ((h - 3) / 3).max(1) as usize;
                *top = (*top).min(self.notes.len().saturating_sub(fit));
                if self.notes.is_empty() {
                    s.text_center(r, r.y + h / 2, "All quiet", Style::fg(th.muted));
                }
                for (i, n) in self.notes.iter().skip(*top).take(fit).enumerate() {
                    let y = r.y + 1 + i as i32 * 3;
                    let x = s.text_right(r.right() - 2, y, &n.when, Style::fg(th.muted));
                    s.text_max(r.x + 2, y, x - r.x - 4, &n.title, Style::fg(if n.urgent { th.bad } else { th.text }).bold());
                    s.text_max(r.x + 2, y + 1, r.w - 4, &n.body, Style::fg(th.muted));
                }
                hints(s, r.x + 2, r.bottom() - 2, r.w - 4, &[("C", "clear"), ("Esc", "close")], &th);
            }
        }
        let some = !matches!(ov, Overlay::None);
        self.overlay = ov;
        some
    }

    fn draw_toasts(&self, s: &mut Buffer, now: f64) {
        let th = &self.th;
        let w = 42.min(s.w - 2);
        let mut y = if self.cfg.bar == "bottom" { 1 } else { 2 };
        if matches!(self.overlay, Overlay::Inbox(_)) {
            return;
        }
        for t in self.toasts.iter().rev() {
            let mut lines: Vec<String> = vec![];
            for word in t.body.split(' ').filter(|w| !w.is_empty()) {
                match lines.last_mut() {
                    Some(l) if text_width(l) + 1 + text_width(word) <= w - 4 => {
                        l.push(' ');
                        l.push_str(word);
                    }
                    _ => lines.push(word.into()),
                }
            }
            lines.truncate(4);
            let h = lines.len() as i32 + 3;
            if y + h > s.h {
                break;
            }
            let k = if self.cfg.animations { ease_out(((now - t.at) / 0.28) as f32).min(ease_out(((t.until - now) / 0.22) as f32)) } else { 1.0 };
            let r = Rect::new(s.w - ((w + 1) as f32 * k) as i32, y, w, h);
            let c = if t.urgent { th.bad } else { th.accent };
            s.fade(Rect::new(r.x + 2, r.bottom(), r.w - 2, 1), th.shade(), 0.4);
            s.fill(r, th.bg);
            s.frame(r, &self.border, Style::fg(c));
            s.text_max(r.x + 2, y + 1, w - 4, &t.title, Style::fg(th.text).bold());
            for (i, l) in lines.iter().enumerate() {
                s.text_max(r.x + 2, y + 2 + i as i32, w - 4, l, Style::fg(th.muted));
            }
            y += h + 1;
        }
    }

    fn draw_osd(&self, s: &mut Buffer) {
        let Some((t, v, _)) = &self.osd else { return };
        let th = &self.th;
        let r = Rect::new((s.w - 36) / 2, s.h - 7, 36, 4);
        self.boxed(s, r, t);
        meter(s, r.x + 2, r.y + 2, r.w - 9, *v as f32 / 100.0, th.accent, th.surface);
        s.text_right(r.right() - 2, r.y + 2, &format!("{v}%"), Style::fg(th.text).bold());
    }

    /// Screensaver, and the lock screen on top of it.
    fn draw_away(&mut self, s: &mut Buffer, now: f64, cursor: &mut Option<(i32, i32, CursorShape)>) {
        let th = &self.th;
        let t = apps::calendar::clock(self.cfg.clock_24h);
        let w = big_width(&t);
        let ink = if th.light { th.text } else { Rgb(255, 250, 244) };
        let Some(l) = &self.lock else {
            // Wander, so nothing burns in.
            let k = now * 0.05;
            let x = ((s.w - w) as f64 * (0.5 + 0.42 * (k * 1.3).sin())) as i32;
            let y = ((s.h - 4) as f64 * (0.5 + 0.40 * (k * 1.9).cos())) as i32;
            s.fade(Rect::new(x - 2, y - 1, w + 4, 5), th.sky[0], 0.5);
            return big_text(s, x, y, &t, |_, _| ink);
        };
        s.fade(s.area(), th.sky[0], 0.45);
        let cy = s.h / 2;
        big_text(s, (s.w - w) / 2, cy - 7, &t, |_, r| ink.mix(th.accent, r as f32 * 0.25));
        let full = s.area();
        s.text_center(full, cy - 3, &Local::now().format("%A, %-d %B").to_string(), Style::fg(ink.mix(th.muted, 0.4)));
        // A wrong password shakes its head.
        let shake = l.failed.map(|f| now - f).filter(|d| *d < 0.5).map(|d| ((d * 45.0).sin() * 3.0 * (1.0 - d * 2.0)) as i32).unwrap_or(0);
        let mut r = Rect::new(0, cy - 1, s.w, 5).centered(40, 5);
        r.x += shake;
        self.boxed(s, r, &crate::auth::user());
        let n = l.input.chars().count() as i32;
        let msg = if l.checking { Some(("Checking…".to_string(), th.muted)) } else if n == 0 && l.fails > 0 { Some((if l.fails == 1 { "Not quite. Try again".to_string() } else { format!("Not quite. {} tries so far", l.fails) }, th.bad)) } else if n == 0 { Some(("Type your password".into(), th.muted)) } else { None };
        match msg {
            Some((m, c)) => s.text_center(r, r.y + 2, &m, Style::fg(c)),
            None => {
                let show = n.min((r.w - 6) / 2);
                let x0 = r.x + (r.w - show * 2 + 1) / 2;
                for i in 0..show {
                    s.put(x0 + i * 2, r.y + 2, '*', Style::fg(th.accent.mix(th.accent2, i as f32 / show.max(1) as f32)).bold());
                }
                *cursor = Some((x0 + show * 2, r.y + 2, CursorShape::Bar));
            }
        }
        s.text_center(full, r.bottom() + 1, "Enter to unlock", Style::fg(ink.mix(th.muted, 0.6)));
    }

    fn draw_splash(&self, s: &mut Buffer, now: f64) {
        let th = &self.th;
        let left = (self.splash_until - now) as f32;
        let age = 1.7 - left;
        // The scene comes up from black as the logo burns off.
        let out = (left / 0.45).min(1.0);
        s.fade(s.area(), if th.light { th.bg } else { Rgb(0, 0, 0) }, 0.94 * out);
        let w = text_width(LOGO[0]);
        let (x0, y0) = ((s.w - w) / 2, s.h / 2 - 4);
        for (j, l) in LOGO.iter().enumerate() {
            for (i, c) in l.chars().enumerate().filter(|x| x.1 != ' ') {
                let (x, y) = (i as i32, j as i32);
                let h = hash2(x, y + 77);
                // Glyphs settle left to right, each a little early or late.
                let when = 0.10 + x as f32 / w as f32 * 0.55 + h * 0.25;
                let go = h > out;
                if age < when - 0.22 || go {
                    continue;
                }
                let col = th.accent.mix(th.accent2, x as f32 / w as f32);
                let set = age > when;
                let flash = (1.0 - (age - when) / 0.25).clamp(0.0, 1.0) * 0.8;
                let col = if set { col.mix(Rgb(255, 255, 255), flash) } else { th.muted };
                let col = if c == '█' || !set { col } else { col.mix(Rgb(0, 0, 0), 0.45) };
                s.put(x0 + x, y0 + y, if set { c } else { junk(x, y, now) }, Style::fg(col));
            }
        }
        let bar = (age / 1.2).clamp(0.0, 1.0);
        if out >= 1.0 {
            let n = (w as f32 * bar) as i32;
            for i in 0..w {
                s.put(x0 + i, y0 + 6, if i < n { '=' } else { '.' }, Style::fg(if i < n { th.accent } else { th.border }));
            }
        }
    }
}
