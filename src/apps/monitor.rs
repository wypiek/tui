//! System monitor: live graphs above, processes below.

use super::{App, Cursor, Cx, Mouse};
use crate::cmd::Cmd;
use crate::gfx::*;
use crate::render::CursorShape;
use crate::sys::{Proc, Stats, human};
use crate::theme::Theme;
use crate::ui::{Input, List, hints};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Cpu,
    Mem,
    Pid,
    Name,
}

pub struct Monitor {
    sort: Sort,
    list: List,
    filter: Option<Input>,
    typing: bool,
    rows: Vec<Proc>,
    /// Pid under the cursor, so the selection sticks to a process and not a row.
    pid: Option<i32>,
    top: i32,
    screen: Option<Cursor>,
    seen: Option<u64>,
}

impl Monitor {
    pub fn new() -> Monitor {
        Monitor { sort: Sort::Cpu, list: List::default(), filter: None, typing: false, rows: vec![], pid: None, top: 0, screen: None, seen: None }
    }

    fn refresh(&mut self, s: &Stats) {
        let f = self.filter.as_ref().map(|f| f.text.to_lowercase()).unwrap_or_default();
        self.rows = s.procs.iter().filter(|p| f.is_empty() || p.cmd.to_lowercase().contains(&f) || p.name.to_lowercase().contains(&f) || p.user == f || p.pid.to_string() == f).cloned().collect();
        self.rows.sort_by(|a, b| {
            match self.sort {
                Sort::Cpu => b.cpu.total_cmp(&a.cpu),
                Sort::Mem => b.mem.cmp(&a.mem),
                Sort::Pid => a.pid.cmp(&b.pid),
                Sort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            }
            .then(b.mem.cmp(&a.mem))
            .then(a.pid.cmp(&b.pid))
        });
        if let Some(i) = self.pid.and_then(|p| self.rows.iter().position(|r| r.pid == p)) {
            self.list.sel = i;
        }
    }

    fn remember(&mut self) {
        self.pid = self.rows.get(self.list.sel).map(|p| p.pid);
    }
}

/// Filled area graph with braille resolution: two samples per cell, four rows.
pub fn graph(b: &mut Buffer, r: Rect, h: &VecDeque<f32>, max: f32, lo: Rgb, hi: Rgb) {
    let n = (r.w * 2) as usize;
    let at = |i: usize| -> f32 {
        let back = n - i;
        if back > h.len() { 0.0 } else { (h[h.len() - back] / max.max(1e-6)).clamp(0.0, 1.0) }
    };
    const L: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
    const R: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
    for x in 0..r.w {
        let (a, z) = (at(x as usize * 2) * r.h as f32 * 4.0, at(x as usize * 2 + 1) * r.h as f32 * 4.0);
        for y in 0..r.h {
            let base = (r.h - 1 - y) * 4;
            let mut bits = 0;
            for k in 0..4 {
                let lvl = (base + k) as f32 + 0.5;
                if a > lvl {
                    bits |= L[k as usize];
                }
                if z > lvl {
                    bits |= R[k as usize];
                }
            }
            // A baseline keeps an idle graph from looking broken.
            if y == r.h - 1 {
                bits |= 0xc0;
            }
            if bits != 0 {
                let c = lo.mix(hi, (r.h - 1 - y) as f32 / (r.h - 1).max(1) as f32);
                b.put(r.x + x, r.y + y, char::from_u32(0x2800 + bits).unwrap_or(' '), Style::fg(c));
            }
        }
    }
}

fn panel(b: &mut Buffer, r: Rect, title: &str, value: &str, th: &Theme) -> Rect {
    b.frame(r, &border_style("rounded"), Style::fg(th.border));
    b.text_max(r.x + 2, r.y, r.w - 4, &format!(" {title} "), Style::fg(th.muted));
    b.text_right(r.right() - 2, r.y, &format!(" {value} "), Style::fg(th.text).bold());
    r.inset(1)
}

fn heat(v: f32, th: &Theme) -> Rgb {
    if v < 0.6 { th.good } else if v < 0.85 { th.warn } else { th.bad }
}

impl App for Monitor {
    fn title(&self) -> String {
        "Monitor".into()
    }
    fn icon(&self) -> &'static str {
        "▂▆"
    }
    fn size(&self) -> (i32, i32) {
        (104, 32)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        self.screen = None;
        let s = cx.sys.stats.lock().unwrap().clone();
        self.refresh(&s);
        let gh = (b.h / 3).clamp(4, 10);
        let y0 = if b.h >= 14 { gh } else { 0 };
        if y0 > 0 {
            let w = b.w / 3;
            let temp = s.temp.map(|t| format!("{t:.0}°C  ")).unwrap_or_default();
            let c = panel(b, Rect::new(0, 0, w, gh), "Processor", &format!("{temp}{:.0}%", s.cpu * 100.0), th);
            let n = s.cores.len() as i32;
            // One bar per core along the bottom, when they fit.
            let cores = n > 0 && c.h >= 3;
            graph(b, Rect::new(c.x, c.y, c.w, c.h - cores as i32), &s.cpu_hist, 1.0, th.accent2, th.accent);
            if cores {
                for x in 0..c.w {
                    let i = (x * n / c.w) as usize;
                    let edge = x > 0 && (x - 1) * n / c.w != i as i32 && c.w >= n * 3;
                    if !edge {
                        b.put(c.x + x, c.bottom() - 1, spark(s.cores[i].max(0.08)), Style::fg(heat(s.cores[i], th)));
                    }
                }
            }
            let mf = s.mem_used as f32 / s.mem_total.max(1) as f32;
            let c = panel(b, Rect::new(w, 0, w, gh), "Memory", &format!("{} / {}", human(s.mem_used), human(s.mem_total)), th);
            let disks = (c.h - 2).clamp(0, 2).min(s.disks.len() as i32);
            graph(b, Rect::new(c.x, c.y, c.w, c.h - 1 - disks), &s.mem_hist, 1.0, th.accent2, th.accent);
            meter(b, c.x, c.bottom() - 1 - disks, c.w, mf, heat(mf, th), th.surface);
            for (i, d) in s.disks.iter().take(disks as usize).enumerate() {
                let y = c.bottom() - disks + i as i32;
                let v = 1.0 - d.free as f32 / d.total.max(1) as f32;
                let bar = c.w / 3;
                let free = format!(" {} free", human(d.free));
                let e = b.text_max(c.x, y, c.w - bar - 1 - text_width(&free), &d.mount, Style::fg(th.muted));
                b.text(e, y, &free, Style::fg(th.muted));
                meter(b, c.right() - bar, y, bar, v, heat(v, th), th.surface);
            }
            let x = w * 2;
            let c = panel(b, Rect::new(x, 0, b.w - x, gh), "Network", s.net.as_deref().unwrap_or("offline"), th);
            let (top, half) = (c.h / 2, c.h - c.h / 2);
            for (yy, hh, hist, now, name, c1) in [(c.y, half, &s.rx_hist, s.rx, "down", th.good), (c.y + half, top, &s.tx_hist, s.tx, "up", th.accent2)] {
                if hh < 1 {
                    continue;
                }
                let peak = hist.iter().rev().take(c.w as usize * 2).cloned().fold(16_384.0, f32::max);
                graph(b, Rect::new(c.x, yy, c.w - 11, hh), hist, peak, c1.mix(th.bg, 0.4), c1);
                b.text_right(c.right(), yy, &format!("{}/s", human(now as u64)), Style::fg(th.text));
                if hh > 1 {
                    b.text_right(c.right(), yy + 1, name, Style::fg(th.muted));
                }
            }
        }

        let cols = [("PID", Sort::Pid, 1), ("USER", Sort::Pid, 9), ("CPU%", Sort::Cpu, 20), ("MEM", Sort::Mem, 27), ("COMMAND", Sort::Name, 34)];
        b.fill(Rect::new(0, y0, b.w, 1), th.surface);
        for (n, k, x) in cols {
            let on = self.sort == k && n != "USER";
            b.text(x, y0, &if on { format!("{n}▾") } else { n.to_string() }, Style::fg(if on { th.accent } else { th.muted }).bold());
        }
        let info = format!("{} tasks  load {:.2} {:.2} {:.2} ", self.rows.len(), s.load[0], s.load[1], s.load[2]);
        if b.w > 48 + text_width(&info) {
            b.text_right(b.w, y0, &info, Style::fg(th.muted));
        }
        let rows = b.h - y0 - 2;
        self.top = y0 + 1;
        self.list.fit(self.rows.len(), rows);
        for (i, p) in self.rows.iter().enumerate().skip(self.list.top).take(rows.max(0) as usize) {
            let y = self.top + (i - self.list.top) as i32;
            let sel = i == self.list.sel;
            if sel {
                b.tint(Rect::new(0, y, b.w - 1, 1), th.sel);
            }
            b.text(1, y, &p.pid.to_string(), Style::fg(th.muted));
            b.text_max(9, y, 9, &p.user, Style::fg(th.muted));
            let hot = p.cpu / 100.0;
            b.text_right(24, y, &format!("{:.1}", p.cpu), Style::fg(if p.cpu < 0.05 { th.muted } else { heat(hot, th) }));
            b.text_right(32, y, &human(p.mem), Style::fg(th.text));
            // Program name bright, its path and arguments quieter.
            let (exe, args) = p.cmd.split_once(' ').unwrap_or((&p.cmd, ""));
            if p.cmd.starts_with('[') {
                // Kernel threads have no command line.
                b.text_max(34, y, b.w - 36, &p.cmd, Style::fg(th.muted));
                continue;
            }
            let (dir, base) = exe.rsplit_once('/').map(|(d, b)| (format!("{d}/"), b)).unwrap_or((String::new(), exe));
            let mut x = b.text_max(34, y, b.w - 36, &dir, Style::fg(th.muted));
            x = b.text_max(x, y, b.w - 2 - x, base, Style::fg(if p.state == 'Z' { th.bad } else { th.text }).bold());
            b.text_max(x + 1, y, b.w - 3 - x, args, Style::fg(th.muted));
        }
        b.scrollbar(b.w - 1, self.top, rows, self.list.top, rows.max(0) as usize, self.rows.len(), th.bg, th.border);
        if self.rows.is_empty() {
            let m = if s.procs.is_empty() { "Counting…" } else { "No process matches" };
            b.text_center(Rect::new(0, 0, b.w, 1), self.top + rows / 2, m, Style::fg(th.muted));
        }

        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        if let Some(f) = self.filter.as_ref().filter(|_| self.typing) {
            let x = b.text(0, y, " Filter ", Style::fg(th.on(th.accent)).on(th.accent).bold()) + 1;
            let c = f.draw(b, x, y, b.w - x - 1, Style::fg(th.text));
            self.screen = Some((c, y, CursorShape::Bar));
        } else {
            let up = format!("up {}d {:02}:{:02} ", s.uptime / 86400, s.uptime / 3600 % 24, s.uptime / 60 % 60);
            let x = b.text_right(b.w, y, &up, Style::fg(th.muted));
            hints(b, 1, y, x - 2, &[("C", "cpu"), ("M", "memory"), ("P", "pid"), ("N", "name"), ("/", "filter"), ("K", "end task"), ("Shift+K", "force")], th);
        }
    }

    fn cursor(&self) -> Option<Cursor> {
        self.screen
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        let n = self.rows.len();
        if self.list.key(&k, n, 10) {
            return self.remember();
        }
        if self.typing {
            match k.code {
                KeyCode::Enter => self.typing = false,
                KeyCode::Esc => {
                    self.typing = false;
                    self.filter = None;
                }
                _ => {
                    if let Some(f) = &mut self.filter {
                        f.key(&k);
                    }
                    self.pid = None;
                    self.list.sel = 0;
                }
            }
            return;
        }
        let sort = |me: &mut Self, s| {
            me.sort = s;
            me.pid = None;
            me.list = List::default();
        };
        match k.code {
            KeyCode::Char('c') => sort(self, Sort::Cpu),
            KeyCode::Char('m') => sort(self, Sort::Mem),
            KeyCode::Char('p') => sort(self, Sort::Pid),
            KeyCode::Char('n') => sort(self, Sort::Name),
            KeyCode::Char('/') => {
                self.typing = true;
                self.filter.get_or_insert_with(Input::default);
            }
            KeyCode::Char(c @ ('k' | 'K')) | KeyCode::Char(c) if matches!(c, 'k' | 'K') => {
                if let Some(p) = self.rows.get(self.list.sel) {
                    let (sig, q) = if c == 'K' { (libc::SIGKILL, "Force") } else { (libc::SIGTERM, "Ask") };
                    let q = if sig == libc::SIGKILL { format!("{q} {} (pid {}) to stop now? Unsaved work in it is lost.", p.name, p.pid) } else { format!("{q} {} (pid {}) to quit?", p.name, p.pid) };
                    cx.cmd(Cmd::Ask(q, Box::new(Cmd::Kill(p.pid, sig))));
                }
            }
            KeyCode::Esc => {
                self.filter = None;
                self.pid = None;
            }
            _ => {}
        }
    }

    fn mouse(&mut self, m: Mouse, _cx: &mut Cx) {
        let n = self.rows.len();
        match m.kind {
            MouseEventKind::ScrollUp => self.list.step(-3, n),
            MouseEventKind::ScrollDown => self.list.step(3, n),
            MouseEventKind::Down(MouseButton::Left) if m.y == self.top - 1 => {
                self.sort = match m.x {
                    0..=17 => Sort::Pid,
                    18..=25 => Sort::Cpu,
                    26..=33 => Sort::Mem,
                    _ => Sort::Name,
                };
                self.pid = None;
                return;
            }
            MouseEventKind::Down(_) if m.y >= self.top => {
                let i = self.list.top + (m.y - self.top) as usize;
                if i < n {
                    self.list.sel = i;
                }
            }
            _ => return,
        }
        self.remember();
    }

    fn menu(&mut self, _x: i32, _y: i32) -> Vec<(String, Cmd)> {
        let k = |c| Cmd::Key(KeyEvent::new(KeyCode::Char(c), crossterm::event::KeyModifiers::NONE));
        vec![("End task".into(), k('k')), ("Force stop".into(), k('K'))]
    }

    fn poll(&mut self, cx: &mut Cx) -> bool {
        cx.sys.want_procs.store(true, Ordering::Relaxed);
        if self.seen.is_none() {
            // Just opened: do not make anyone wait for the next sample.
            cx.sys.refresh.store(true, Ordering::Relaxed);
        }
        let now = Some(cx.sys.stats.lock().unwrap().samples);
        std::mem::replace(&mut self.seen, now) != now
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("monitor", None))
    }
}
