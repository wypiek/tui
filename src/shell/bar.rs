//! The bar: rounded groups on a quiet strip. Left to right they are the launcher,
//! workspaces, windows, then whatever the machine has to say, and the time.

use super::*;
use crate::icons;
use crate::ui::hints;
use chrono::Local;

/// A run of text inside a group.
struct Bit {
    text: String,
    st: Style,
    /// What a click on just this part does.
    hit: Option<Hit>,
}

/// Width of a window reduced to its badge.
const BADGE: i32 = 6;

fn bit(text: impl Into<String>, st: Style) -> Bit {
    Bit { text: text.into(), st, hit: None }
}

fn width(v: &[Bit]) -> i32 {
    v.iter().map(|b| text_width(&b.text)).sum()
}

impl Desktop {
    /// A filled group with half-cell ends, `w` cells wide in all.
    fn pill(&self, s: &mut Buffer, x: i32, y: i32, w: i32, bg: Rgb) {
        s.put(x, y, '▐', Style::fg(bg));
        s.fill(Rect::new(x + 1, y, w - 2, 1), bg);
        s.put(x + w - 1, y, '▌', Style::fg(bg));
    }

    pub(super) fn over(&self, r: Rect) -> bool {
        r.contains(self.pointer.0, self.pointer.1)
    }

    pub(super) fn draw_bar(&mut self, s: &mut Buffer) {
        let th = self.th.clone();
        let y = if self.cfg.bar == "bottom" { s.h - 1 } else { 0 };
        let strip = th.bg.mix(th.sky[0], if th.light { 0.35 } else { 0.6 });
        let group = th.surface.mix(th.sel, if th.light { 0.1 } else { 0.3 });
        let lit = group.mix(th.text, 0.12);
        let dim = Style::fg(th.muted);
        let mut hits = vec![];
        s.fill(Rect::new(0, y, s.w, 1), strip);

        let logo = Rect::new(0, y, 7, 1);
        let ink = if self.over(logo) { th.accent.mix(th.text, 0.25) } else { th.accent };
        self.pill(s, 0, y, logo.w, ink);
        s.text(2, y, "TUI", Style::fg(th.on(ink)).bold());
        hits.push((logo, Hit::Cmd(Cmd::Launcher)));
        let mut x = logo.right() + 1;
        if self.window_mode {
            hints(s, x, y, s.w - x - 1, &[("Arrows", "move"), ("Shift+Arrows", "resize"), ("HJKL", "snap"), ("M", "maximise"), ("Tab", "next"), ("1-9", "send"), ("Enter", "done")], &th);
            self.hits = hits;
            return;
        }

        // Workspaces: a number where there is something to go to, a dot where not.
        let n = self.cfg.workspaces as i32;
        self.pill(s, x, y, n * 3 + 2, group);
        x += 1;
        for i in 0..self.cfg.workspaces {
            let r = Rect::new(x, y, 3, 1);
            let used = self.windows.iter().any(|w| w.ws == i && w.mode != Mode::Drop);
            let name = (i + 1).to_string();
            if i == self.ws {
                s.fill(r, th.accent2);
                s.text(x + 1, y, &name, Style::fg(th.on(th.accent2)).bold());
            } else if self.over(r) {
                s.fill(r, lit);
                s.text(x + 1, y, &name, Style::fg(th.text));
            } else {
                s.text(x + 1, y, if used { &name } else { "·" }, if used { Style::fg(th.text) } else { dim });
            }
            hits.push((r, Hit::Cmd(Cmd::Workspace(i))));
            x += 3;
        }
        x += 2;

        // Windows come before measurements: keep room for every badge and one title.
        let n = self.windows.iter().filter(|w| w.ws == self.ws && w.mode != Mode::Drop).count() as i32;
        let keep = if n == 0 { x } else { (x + n * BADGE + 12).min(s.w * 2 / 3) };
        let left = self.draw_status(s, y, keep, (group, lit), &mut hits);
        self.draw_tasks(s, x, left - 1, y, (group, lit), &mut hits);
        self.hits = hits;
    }

    /// The right side, from the clock inwards, staying clear of the columns before
    /// `keep`. Returns the first column used.
    fn draw_status(&self, s: &mut Buffer, y: i32, keep: i32, (group, lit): (Rgb, Rgb), hits: &mut Vec<(Rect, Hit)>) -> i32 {
        let th = &self.th;
        let (dim, plain) = (Style::fg(th.muted), Style::fg(th.text));
        let room = s.w;
        let mut right = s.w;

        // One group per item here; the measurements below share theirs.
        let single = |s: &mut Buffer, right: &mut i32, bits: &[Bit], bg: Rgb, hit: Hit, hits: &mut Vec<(Rect, Hit)>| {
            let r = Rect::new(*right - width(bits) - 4, y, width(bits) + 4, 1);
            self.pill(s, r.x, y, r.w, if self.over(r) { bg.mix(th.text, 0.12) } else { bg });
            let mut x = r.x + 2;
            for b in bits {
                x = s.text(x, y, &b.text, b.st);
            }
            hits.push((r, hit));
            *right = r.x - 1;
        };

        let now = Local::now();
        let time = now.format(if self.cfg.clock_24h { "%H:%M" } else { "%-I:%M %p" }).to_string();
        let mut clock = vec![bit(time, Style::fg(th.accent).bold())];
        if room >= 70 {
            clock.insert(0, bit(now.format("%a %-d %b  ").to_string(), plain));
        }
        single(s, &mut right, &clock, group, Hit::Cmd(Cmd::App("calendar".into())), hits);
        if self.unread > 0 {
            let n = if self.unread > 9 { "9+".into() } else { self.unread.to_string() };
            single(s, &mut right, &[bit(n, Style::fg(th.on(th.warn)).bold())], th.warn, Hit::Inbox, hits);
        } else if !self.notes.is_empty() && room >= 70 {
            single(s, &mut right, &[bit("○", dim)], group, Hit::Inbox, hits);
        }

        if let Some((at, _)) = &self.recording {
            let t = (self.now() - at) as u64;
            single(s, &mut right, &[bit(format!("● {}:{:02}", t / 60, t % 60), Style::fg(th.on(th.bad)).bold())], th.bad, Hit::Cmd(Cmd::Record), hits);
        }
        if let Some(t) = self.timers.first() {
            let what = if t.what.is_empty() { "timer".into() } else { ellipsize(&t.what, 14) };
            let stop = Cmd::Ask(if self.timers.len() > 1 { "Stop all timers?".into() } else { "Stop the timer?".into() }, Box::new(Cmd::Timer(None)));
            let left = crate::ui::clock(self.timer_left().unwrap_or(0));
            single(s, &mut right, &[bit(format!("{what} "), dim), bit(left, Style::fg(th.text).bold())], group, Hit::Cmd(stop), hits);
        }
        if let Some(p) = &self.playing {
            let t = (self.now() - p.since) as u64 / 60;
            let ink = Style::fg(th.on(th.accent2));
            single(s, &mut right, &[bit(ellipsize(&p.name, if room >= 100 { 22 } else { 10 }), ink.bold()), bit(format!("  {}:{:02}", t / 60, t % 60), ink)], th.accent2, Hit::Cmd(Cmd::App("games".into())), hits);
        }
        let st = self.sys.stats.lock().unwrap().clone();
        let heat = |v: f32| if v > 0.85 { th.bad } else if v > 0.6 { th.warn } else { th.good };
        // Each has a rank; when space runs out the lowest goes first.
        let mut items: Vec<(u8, Vec<Bit>, Hit)> = vec![];
        let monitor = || Hit::Cmd(Cmd::App("monitor".into()));
        // Meters are drawn over these blanks afterwards.
        let faint = group.mix(th.muted, 0.45);
        const GRAPH: usize = 8;
        const GAUGE: usize = 6;
        for (i, n) in self.cfg.widgets.iter().enumerate() {
            let Some(w) = crate::widget::get(n) else { continue };
            if w.native {
                let m = crate::music::now();
                if !m.title.is_empty() {
                    // Solid shapes that nearly every font has, unlike the media symbols proper.
                    let button = |t: &str, on: bool, col, c: &str| Bit { text: t.into(), st: Style::fg(if on { col } else { faint }), hit: on.then(|| Hit::Cmd(Cmd::Music(c.into()))) };
                    let title = Bit { text: format!(" {}", ellipsize(&m.title, w.width)), st: if m.playing { plain } else { dim }, hit: None };
                    items.push((99 - i.min(90) as u8, vec![button(" ◀◀ ", m.prev, th.text, "prev"), button(if m.playing { " ▌▌" } else { " ▶ " }, true, th.accent, "play"), button(" ▶▶ ", m.next, th.text, "next"), title], Hit::Widget(n.clone())));
                }
                continue;
            }
            let bits: Vec<Bit> = crate::widget::state(n).map(|s| crate::widget::pieces(&s.line, w.width, th)).unwrap_or_default().into_iter().map(|(t, st)| bit(t, st)).collect();
            if !bits.is_empty() {
                // You chose these, so they outlast the measurements, the first one longest.
                items.push((99 - i.min(90) as u8, bits, Hit::Widget(n.clone())));
            }
        }
        items.push((2, vec![bit("cpu ", dim), bit(" ".repeat(GRAPH), plain), bit(format!("{:>4.0}%", st.cpu * 100.0), plain)], monitor()));
        let mem = st.mem_used as f32 / st.mem_total.max(1) as f32;
        items.push((1, vec![bit("mem ", dim), bit(" ".repeat(GAUGE), plain), bit(format!("{:>4.0}%", mem * 100.0), plain)], monitor()));
        let nm = self.installed.bins.binary_search(&"nmtui".to_string()).is_ok();
        let hit = Hit::Cmd(if nm { Cmd::Run("nmtui".into()) } else { Cmd::App("monitor".into()) });
        items.push((
            0,
            match &st.net {
                Some(n) => vec![bit("● ", Style::fg(th.good)), bit(ellipsize(n, 14), plain)],
                None => vec![bit("○ offline", dim)],
            },
            hit,
        ));
        if let Some((v, m)) = st.volume {
            let t = if m { "vol off".into() } else { format!("{v}%") };
            items.push((100, if m { vec![bit(t, dim)] } else { vec![bit("vol ", dim), bit(t, plain)] }, Hit::Volume));
        }
        if let Some((p, ch)) = st.battery {
            let c = if ch { th.good } else if p < 15 { th.bad } else if p < 30 { th.warn } else { th.text };
            items.push((101, vec![bit(if ch { "bat+ " } else { "bat " }, dim), bit(format!("{p}%"), Style::fg(c))], Hit::Cmd(Cmd::PowerMenu)));
        }
        const GAP: i32 = 3;
        let size = |v: &[(u8, Vec<Bit>, Hit)]| v.iter().map(|i| width(&i.1) + GAP).sum::<i32>() - GAP + 4;
        let song = |v: &[(u8, Vec<Bit>, Hit)]| v.iter().position(|i| i.1.len() == 4 && i.1[3].hit.is_none() && i.1[1].hit.is_some());
        let title = song(&items).map(|k| items[k].1[3].text.clone());
        while !items.is_empty() && right - size(&items) < keep {
            let over = keep - (right - size(&items));
            let low = items.iter().map(|i| i.0).min();
            // A song's name gives way before anything else goes, down to a few words,
            // and all of it before the buttons do.
            if let Some(k) = song(&items) {
                let (rank, bits, _) = &mut items[k];
                let least = if Some(*rank) == low { 0 } else { 15 };
                let w = text_width(&bits[3].text);
                if w > least {
                    let to = (w - over).max(least);
                    bits[3].text = if to < 6 { String::new() } else { ellipsize(&bits[3].text, to) };
                    continue;
                }
            }
            items.retain(|i| Some(i.0) != low);
        }
        // What went may have left more room than was needed.
        if let (Some(k), Some(full)) = (song(&items), title) {
            let spare = right - size(&items) - keep;
            let t = &mut items[k].1[3].text;
            let to = text_width(t) + spare;
            if to >= 6 {
                *t = ellipsize(&full, to);
            }
        }
        if !items.is_empty() {
            let w = size(&items);
            let x0 = right - w;
            self.pill(s, x0, y, w, group);
            let mut x = x0 + 2;
            for (k, (_, bits, hit)) in items.into_iter().enumerate() {
                if k > 0 {
                    s.put(x - 2, y, '│', Style::fg(group.mix(th.muted, 0.3)));
                }
                let r = Rect::new(x - 1, y, width(&bits) + 2, 1);
                if self.over(r) {
                    s.fill(r, lit);
                }
                let label = if matches!(hit, Hit::Widget(_)) { String::new() } else { bits[0].text.clone() };
                for b in bits {
                    let part = Rect::new(x, y, text_width(&b.text), 1);
                    if let Some(h) = b.hit {
                        if self.over(part) {
                            s.fill(part, lit.mix(th.accent, 0.25));
                        }
                        // Found before the widget around it.
                        hits.push((part, h));
                    }
                    x = s.text(x, y, &b.text, b.st);
                }
                if label == "cpu " {
                    let x = r.x + 5;
                    for i in 0..GRAPH {
                        let v = st.cpu_hist.iter().rev().nth(GRAPH - 1 - i).copied().unwrap_or(0.0);
                        // Square root, so that light loads show as more than a flat line,
                        // over a quiet baseline for the moments with none.
                        let idle = v < 0.02;
                        s.put(x + i as i32, y, spark(v.sqrt().max(0.125)), Style::fg(if idle { faint } else { heat(v) }));
                    }
                } else if label == "mem " {
                    let full = ((mem * GAUGE as f32).round() as i32).max(1);
                    for i in 0..GAUGE as i32 {
                        s.put(r.x + 5 + i, y, '━', Style::fg(if i < full { heat(mem) } else { faint }));
                    }
                }
                hits.push((r, hit));
                x += GAP;
            }
            right = x0 - 1;
        }
        if self.tiled[self.ws] && room >= 80 {
            single(s, &mut right, &[bit("tiled", Style::fg(th.accent2))], group, Hit::Cmd(Cmd::Tile), hits);
        }
        if self.passthrough {
            single(s, &mut right, &[bit("keys to program", Style::fg(th.on(th.warn)).bold())], th.warn, Hit::Cmd(Cmd::Passthrough), hits);
        }
        right + 1
    }

    /// Windows of this workspace, sharing the columns from `x` up to `end`.
    fn draw_tasks(&self, s: &mut Buffer, mut x: i32, end: i32, y: i32, (group, lit): (Rgb, Rgb), hits: &mut Vec<(Rect, Hit)>) {
        let th = &self.th;
        let ids: Vec<&Window> = self.windows.iter().filter(|w| w.ws == self.ws && w.mode != Mode::Drop).collect();
        if ids.is_empty() || end - x < 6 {
            return;
        }
        // When titles do not all fit, the others shrink to their badges first.
        let n = ids.len() as i32;
        let share = (end - x + 1) / n - 1;
        let tight = share < 14;
        let spare = (end - x - (n - 1) * BADGE).min(26);
        // Too many even for badges: show the ones up to and including the focused one.
        let fit = ((end - x - 4) / BADGE).max(1);
        let at = ids.iter().position(|w| Some(w.id) == self.focus).unwrap_or(0) as i32;
        let skip = if n * BADGE > end - x { (at + 1 - fit).max(0) as usize } else { 0 };
        for (k, w) in ids.iter().enumerate().skip(skip) {
            let title = if w.title.is_empty() { w.app.title() } else { w.title.clone() };
            let on = Some(w.id) == self.focus && !w.min;
            let most = if !tight { share.min(26) } else if on && spare >= 11 { spare } else { BADGE };
            let want = if most == BADGE { BADGE } else { (text_width(&title) + 7).min(most) };
            if x + want > end {
                let more = format!("+{}", ids.len() - k + skip);
                if x + text_width(&more) <= end {
                    s.text(x, y, &more, Style::fg(th.muted));
                }
                break;
            }
            let r = Rect::new(x, y, want, 1);
            let hue = icons::hue(w.app.icon(), th);
            if on || self.over(r) {
                self.pill(s, x, y, want, if on { group.mix(hue, 0.22) } else { lit });
            }
            let c = if w.min { hue.mix(group, 0.6) } else { hue };
            s.text(x + 2, y, w.app.icon(), Style::fg(c).bold());
            if want > BADGE {
                let st = if on {
                    Style::fg(th.text).bold()
                } else if w.min {
                    Style::fg(th.muted.mix(group, 0.35)).italic()
                } else {
                    Style::fg(th.muted.mix(th.text, 0.35))
                };
                s.text_max(x + 5, y, want - 7, &title, st);
            }
            hits.push((r, Hit::Task(w.id)));
            x += want + !tight as i32;
        }
    }
}
