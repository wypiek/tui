//! What sits over the windows for a moment: the drop-down terminal, the things you
//! copied before, and picking part of the screen to keep. Then games and timers.

use super::*;
use crate::keys::{CTRL, SHIFT};
use crate::ui::{Input, List, hints};
use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};

/// How many copies to remember, and how large one may be.
const CLIPS: usize = 50;
const CLIP_MAX: usize = 1 << 20;

pub(super) struct Clip {
    pub text: String,
    pub when: String,
}

/// The list of what was copied, over everything.
#[derive(Default)]
pub(super) struct Clips {
    input: Input,
    list: List,
    r: Rect,
    rows: i32,
}

impl Clips {
    /// Which copies hold what is typed, newest first.
    fn found(&self, all: &VecDeque<Clip>) -> Vec<usize> {
        let q = self.input.text.to_lowercase();
        (0..all.len()).filter(|&i| all[i].text.to_lowercase().contains(&q)).collect()
    }

    pub fn typed(&mut self, s: &str) {
        self.input.insert(s);
        self.list = List::default();
    }

    /// Returns what to do, and whether to stay open.
    pub fn key(&mut self, k: &KeyEvent, all: &mut VecDeque<Clip>) -> (Option<Cmd>, bool) {
        let found = self.found(all);
        let sel = found.get(self.list.sel).copied();
        match k.code {
            KeyCode::Esc => return (None, false),
            KeyCode::Enter => return (sel.map(|i| Cmd::PasteThis(all[i].text.clone())), sel.is_none()),
            KeyCode::Tab => return (sel.map(|i| Cmd::Copy(all[i].text.clone())), sel.is_none()),
            KeyCode::Delete => {
                if let Some(i) = sel {
                    all.remove(i);
                }
            }
            KeyCode::Char('x') if k.modifiers.contains(CTRL) => all.clear(),
            _ if self.list.key(k, found.len(), self.rows) => {}
            _ => {
                let was = self.input.text.clone();
                self.input.key(k);
                if self.input.text != was {
                    self.list = List::default();
                }
            }
        }
        (None, true)
    }

    pub fn mouse(&mut self, m: &MouseEvent, all: &VecDeque<Clip>) -> (Option<Cmd>, bool) {
        let (x, y) = (m.column as i32, m.row as i32);
        let found = self.found(all);
        let row = y - self.r.y - 3;
        let i = self.list.top + row.max(0) as usize;
        let over = self.r.contains(x, y) && (0..self.rows).contains(&row) && i < found.len();
        match m.kind {
            MouseEventKind::ScrollUp => self.list.step(-1, found.len()),
            MouseEventKind::ScrollDown => self.list.step(1, found.len()),
            MouseEventKind::Moved if over => self.list.sel = i,
            MouseEventKind::Down(MouseButton::Left) if over => return (Some(Cmd::PasteThis(all[found[i]].text.clone())), false),
            MouseEventKind::Down(_) if !self.r.contains(x, y) => return (None, false),
            _ => {}
        }
        (None, true)
    }
}

/// Picking part of the screen, which holds still meanwhile.
#[derive(Default)]
pub(super) struct Pick {
    /// The screen as it was, once it has been drawn without us on it.
    still: Option<Buffer>,
    r: Rect,
    /// Where a drag began.
    from: Option<(i32, i32)>,
    /// Windows to step through, front first, then everything.
    places: Vec<Rect>,
    /// What is inside each of them, without the frame.
    insides: Vec<Rect>,
    at: usize,
    buttons: Vec<(Rect, char)>,
}

/// The text of part of the screen, without the empty space around it.
pub(super) fn text_of(b: &Buffer, r: Rect) -> String {
    let rows: Vec<String> = (r.y..r.bottom())
        .map(|y| {
            let l: String = (r.x..r.right()).filter_map(|x| b.get(x, y)).map(|c| c.ch).filter(|c| *c != '\0').collect();
            l.trim_end().to_string()
        })
        .collect();
    let full = |l: &String| !l.is_empty();
    let (Some(a), Some(z)) = (rows.iter().position(full), rows.iter().rposition(full)) else { return String::new() };
    rows[a..=z].join("\n")
}

/// A name of its own in your pictures or videos folder.
fn new_file(kind: &str, usual: &str, end: &str) -> PathBuf {
    // Desktops write the folders' names down here, since they are translated.
    let dirs = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("user-dirs.dirs");
    let named = std::fs::read_to_string(dirs).ok().and_then(|s| {
        let v = s.lines().find_map(|l| l.trim().strip_prefix(kind)?.strip_prefix('=').map(|v| v.trim_matches('"').to_string()))?;
        Some(match v.strip_prefix("$HOME") {
            Some(r) => home().join(r.trim_start_matches('/')),
            None => PathBuf::from(v),
        })
    });
    let dir = named.into_iter().chain([home().join(usual)]).find(|d| d.is_dir()).unwrap_or_else(home);
    let base = chrono::Local::now().format("tui-%Y-%m-%d-%H%M%S").to_string();
    (1..).map(|n| dir.join(if n == 1 { format!("{base}.{end}") } else { format!("{base}-{n}.{end}") })).find(|p| !p.exists()).unwrap()
}

impl Desktop {
    // ── games ───────────────────────────────────────────────────────────────

    pub(super) fn play(&mut self, name: &str) {
        let Some(g) = crate::games::find(name) else {
            return self.notify("No such game", name, false);
        };
        let on = crate::games::stage(self.rend.console);
        let c = match crate::games::command(&g, on) {
            Ok(c) => c,
            Err(why) => return self.notify(&format!("{} cannot start here", g.name), why, false),
        };
        crate::games::played(&g.name, 0);
        match c {
            // Steam stays when the game is over, so it is asked what it runs instead.
            Cmd::Exec(c) if g.id().is_some() => {
                self.notify(&g.name, "Steam is starting it", false);
                self.exec(&c, None);
            }
            Cmd::Exec(c) => self.exec(&c, Some(g.name)),
            c => self.run_cmd(c),
        }
    }

    pub(super) fn play_began(&mut self, name: String, steam: Option<u32>) {
        self.playing = Some(Playing { name, steam, since: self.now() });
        self.dirty = true;
    }

    pub(super) fn play_ended(&mut self) {
        let Some(p) = self.playing.take() else { return };
        let mins = ((self.now() - p.since) / 60.0) as u32;
        if mins > 0 {
            self.notify(&p.name, &format!("You played for {}", crate::games::span(mins)), false);
        }
        crate::games::played(&p.name, mins);
        // Playing was not being away. The screen may have been someone else's meanwhile.
        self.last_input = self.now();
        self.wall_at = -1.0;
        self.rend.invalidate();
        self.dirty = true;
    }

    // ── timers ──────────────────────────────────────────────────────────────

    pub(super) fn set_timer(&mut self, t: Option<(u64, String)>) {
        match t {
            Some((secs, what)) => {
                // The clock on the wall, so that time asleep counts too.
                self.timers.push(Timer { ends: std::time::SystemTime::now() + Duration::from_secs(secs), what });
                self.timers.sort_by_key(|t| t.ends);
            }
            None => self.timers.clear(),
        }
        self.dirty = true;
    }

    /// Seconds until the next one, if there is any.
    pub(super) fn timer_left(&self) -> Option<u64> {
        let left = self.timers.first()?.ends.duration_since(std::time::SystemTime::now()).unwrap_or_default();
        Some(left.as_secs_f64().ceil() as u64)
    }

    /// Say which timers are done.
    pub(super) fn ring(&mut self) {
        while self.timers.first().is_some_and(|t| t.ends <= std::time::SystemTime::now()) {
            let t = self.timers.remove(0);
            self.notify("Time is up", &t.what, true);
            self.rend.raw("\x07");
        }
    }

    // ── the drop-down terminal ──────────────────────────────────────────────

    pub(super) fn drop_shown(&self) -> Option<u32> {
        self.windows.iter().find(|w| w.mode == Mode::Drop && !w.min).map(|w| w.id)
    }

    /// Whether the keyboard is in it.
    pub(super) fn drop_focused(&self) -> bool {
        self.focus.is_some() && self.focus == self.drop_shown()
    }

    /// Send it back up, without deciding what gets the keyboard next.
    pub(super) fn hide_drop(&mut self) -> bool {
        let Some(id) = self.drop_shown() else { return false };
        if let Some(w) = self.win(id) {
            w.min = true;
        }
        self.layout(true);
        true
    }

    pub(super) fn dropdown(&mut self) {
        if self.drop_focused() {
            self.hide_drop();
            return self.refocus();
        }
        self.leave_overview();
        self.overlay = Overlay::None;
        self.window_mode = false;
        let (area, ws) = (self.area(), self.ws);
        let id = match self.windows.iter().find(|w| w.mode == Mode::Drop).map(|w| w.id) {
            Some(id) => id,
            None => {
                let cwd = self.focus.and_then(|i| self.win(i)).and_then(|w| w.app.cwd());
                let n = self.next_id;
                self.terminal(String::new(), cwd);
                let Some(w) = self.win(n) else { return };
                (w.mode, w.min, w.born) = (Mode::Drop, true, -9.0);
                w.float = Rect::new(0, 0, area.w, (area.h * 45 / 100).max(wm::MIN_H));
                // Waiting above the screen, to come down from there.
                self.layout(false);
                n
            }
        };
        if let Some(w) = self.win(id) {
            (w.min, w.ws) = (false, ws);
        }
        self.set_focus(Some(id));
        self.layout(true);
    }

    // ── the clipboard ───────────────────────────────────────────────────────

    pub(super) fn remember_copy(&mut self, s: &str) {
        if s.trim().is_empty() || s.len() > CLIP_MAX {
            return;
        }
        self.clips.retain(|c| c.text != s);
        self.clips.push_front(Clip { text: s.into(), when: chrono::Local::now().format("%H:%M").to_string() });
        self.clips.truncate(CLIPS);
    }

    pub(super) fn draw_clips(&self, s: &mut Buffer, c: &mut Clips) -> (i32, i32) {
        let th = &self.th;
        let full = s.area();
        s.fade(full, th.shade(), 0.32);
        let r = full.centered(72.min(s.w), 22.min(s.h));
        self.boxed(s, r, "Clipboard");
        let x = s.text(r.x + 2, r.y + 1, "> ", Style::fg(th.accent).bold());
        let cur = c.input.draw(s, x, r.y + 1, r.w - 6, Style::fg(th.text).bold());
        if c.input.text.is_empty() {
            s.text_max(x + 1, r.y + 1, r.w - 8, "type to search what you copied", Style::fg(th.muted));
        }
        s.hline(r.x + 1, r.y + 2, r.w - 2, self.border.h, Style::fg(th.border));
        let found = c.found(&self.clips);
        let below = if r.h >= 18 { 6 } else { 0 };
        (c.r, c.rows) = (r, (r.h - 5 - below).max(1));
        c.list.fit(found.len(), c.rows);
        if found.is_empty() {
            s.text_center(r, r.y + 3 + c.rows / 2, if self.clips.is_empty() { "Nothing copied yet" } else { "Nothing like that" }, Style::fg(th.muted));
        }
        for (k, i) in found.iter().enumerate().skip(c.list.top).take(c.rows as usize) {
            let y = r.y + 3 + (k - c.list.top) as i32;
            let clip = &self.clips[*i];
            if k == c.list.sel {
                s.tint(Rect::new(r.x + 1, y, r.w - 2, 1), th.sel);
                s.put(r.x + 1, y, '▌', Style::fg(th.accent));
            }
            let n = clip.text.trim_end().lines().count();
            let note = if n > 1 { format!("{n} lines  {}", clip.when) } else { clip.when.clone() };
            let end = s.text_right(r.right() - 3, y, &note, Style::fg(th.muted));
            // Only as much as could show, since a copy can be a megabyte on one line.
            let first: String = clip.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(r.w as usize).map(|c| if c.is_control() { ' ' } else { c }).collect();
            s.text_max(r.x + 3, y, end - r.x - 5, &first, Style::fg(th.text));
        }
        s.scrollbar(r.right() - 1, r.y + 3, c.rows, c.list.top, c.rows as usize, found.len(), th.accent, th.text);
        if below > 0 {
            let y = r.y + 3 + c.rows;
            s.hline(r.x + 1, y, r.w - 2, self.border.h, Style::fg(th.border));
            if let Some(i) = found.get(c.list.sel) {
                for (k, l) in self.clips[*i].text.lines().take(below as usize - 1).enumerate() {
                    let l: String = l.chars().take(r.w as usize).map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
                    s.text_max(r.x + 3, y + 1 + k as i32, r.w - 6, &l, Style::fg(th.muted));
                }
            }
        }
        hints(s, r.x + 2, r.bottom() - 2, r.w - 4, &[("Enter", "paste"), ("Tab", "copy"), ("Del", "forget"), ("Ctrl+X", "forget all"), ("Esc", "close")], th);
        (cur, r.y + 1)
    }

    // ── part of the screen ──────────────────────────────────────────────────

    pub(super) fn start_pick(&mut self) {
        self.leave_overview();
        let (ws, screen) = (self.ws, self.screen.area());
        let mut v: Vec<&Window> = self.windows.iter().filter(|w| w.ws == ws && !w.min).collect();
        v.sort_by_key(|w| (Some(w.id) != self.focus, std::cmp::Reverse(w.seen)));
        let cut = |r: Rect| {
            let (x, y) = (r.x.max(0), r.y.max(0));
            Rect::new(x, y, r.right().min(screen.w) - x, r.bottom().min(screen.h) - y)
        };
        let (mut places, mut insides): (Vec<Rect>, Vec<Rect>) = v.iter().map(|w| (cut(w.target), cut(wm::inner(w.target, self.shown_mode(w))))).filter(|(r, _)| r.w > 0 && r.h > 0).unzip();
        places.push(screen);
        insides.push(screen);
        self.overlay = Overlay::Pick(Pick { r: places[0], places, insides, ..Default::default() });
    }

    /// Returns whether to stay open.
    pub(super) fn pick_key(&mut self, p: &mut Pick, k: &KeyEvent) -> bool {
        let full = self.screen.area();
        let by = match k.code {
            KeyCode::Left => (-1, 0),
            KeyCode::Right => (1, 0),
            KeyCode::Up => (0, -1),
            KeyCode::Down => (0, 1),
            KeyCode::Tab => {
                p.at = (p.at + 1) % p.places.len();
                p.r = p.places[p.at];
                return true;
            }
            KeyCode::Enter => return self.pick_do(p, 'c'),
            KeyCode::Char(c) => return self.pick_do(p, c.to_ascii_lowercase()),
            _ => return false,
        };
        if k.modifiers.contains(SHIFT) {
            p.r.w = (p.r.w + by.0).clamp(1, full.w - p.r.x);
            p.r.h = (p.r.h + by.1).clamp(1, full.h - p.r.y);
        } else {
            p.r.x = (p.r.x + by.0).clamp(0, full.w - p.r.w);
            p.r.y = (p.r.y + by.1).clamp(0, full.h - p.r.h);
        }
        true
    }

    /// One of the buttons. Returns whether to stay open.
    fn pick_do(&mut self, p: &mut Pick, what: char) -> bool {
        match (what, &p.still) {
            ('a', _) => {
                p.r = self.screen.area();
                return true;
            }
            ('r', _) => self.record(),
            ('c', Some(b)) => {
                let r = p.places.iter().position(|r| *r == p.r).map_or(p.r, |i| p.insides[i]);
                let t = text_of(b, r);
                if t.is_empty() {
                    self.notify("Nothing to copy", "There is no text in that part", false);
                    return true;
                }
                let n = t.lines().count();
                self.run_cmd(Cmd::Copy(t));
                self.notify("Copied", &if n == 1 { "One line of text".into() } else { format!("{n} lines of text") }, false);
            }
            ('s', Some(_)) => {
                let Some(b) = p.still.take() else { return false };
                let (r, tx, to) = (p.r, self.tx.clone(), new_file("XDG_PICTURES_DIR", "Pictures", "png"));
                std::thread::spawn(move || {
                    let _ = tx.send(Msg::Do(match crate::picture::save(&b, r, &to) {
                        Ok(()) => Cmd::Tell { title: "Picture saved".into(), body: format!("{}. Click to see it", tilde(&to)), then: Box::new(Cmd::OpenPath(to)) },
                        Err(e) => Cmd::Notify { title: "Picture not saved".into(), body: e, urgent: true },
                    }));
                });
            }
            ('q', _) => {}
            _ => return true,
        }
        false
    }

    pub(super) fn pick_mouse(&mut self, p: &mut Pick, m: &MouseEvent) -> bool {
        let (x, y) = (m.column as i32, m.row as i32);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(b) = p.buttons.iter().find(|b| b.0.contains(x, y)).map(|b| b.1) {
                    return self.pick_do(p, b);
                }
                p.from = Some((x, y));
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some((a, b)) = p.from {
                    p.r = Rect::new(a.min(x), b.min(y), (a - x).abs() + 1, (b - y).abs() + 1);
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                // A click without a drag takes the window that is there.
                if p.from.take() == Some((x, y))
                    && let Some(r) = p.places.iter().find(|r| r.contains(x, y)) {
                        p.r = *r;
                    }
            }
            MouseEventKind::Down(_) => return false,
            _ => {}
        }
        true
    }

    pub(super) fn draw_pick(&self, s: &mut Buffer, p: &mut Pick) {
        let th = &self.th;
        let full = s.area();
        let still = p.still.get_or_insert_with(|| s.clone());
        if (still.w, still.h) != (s.w, s.h) {
            // The terminal changed size, so what was there is gone.
            (*still, p.r) = (s.clone(), full);
            (p.places, p.insides) = (vec![full], vec![full]);
            p.at = 0;
        }
        s.cells.clone_from(&still.cells);
        let r = p.r;
        for q in [Rect::new(0, 0, s.w, r.y), Rect::new(0, r.bottom(), s.w, s.h - r.bottom()), Rect::new(0, r.y, r.x, r.h), Rect::new(r.right(), r.y, s.w - r.right(), r.h)] {
            s.fade(q, th.shade(), 0.62);
        }
        // Out of the way of what is picked, when there is somewhere to go.
        let y = if r.bottom() < s.h - 1 || r.y < 2 { s.h - 1 } else { 0 };
        let rec = if self.recording.is_some() { " R Stop recording " } else { " R Record screen " };
        let all = [(" C Copy text ", 'c'), (" S Save picture ", 's'), (rec, 'r'), (" A All ", 'a'), (" Q Cancel ", 'q')];
        let size = format!(" {}x{} ", r.w, r.h);
        let w = all.iter().map(|b| text_width(b.0) + 1).sum::<i32>() + text_width(&size);
        let mut x = ((s.w - w) / 2).max(0);
        p.buttons.clear();
        s.fill(Rect::new(x - 1, y, w + 2, 1), th.bg);
        for (t, c) in all {
            let q = Rect::new(x, y, text_width(t), 1);
            let bg = if self.over(q) { th.sel } else { th.surface };
            s.fill(q, bg);
            s.text(x, y, t, Style::fg(th.text));
            s.text(x + 1, y, &t[1..2], Style::fg(th.accent).bold());
            p.buttons.push((q, c));
            x = q.right() + 1;
        }
        s.text(x, y, &size, Style::fg(th.muted));
    }

    // ── recording ───────────────────────────────────────────────────────────

    pub(super) fn record(&mut self) {
        if let Some((_, p)) = self.recording.take() {
            return match self.rend.stop() {
                Ok(()) => {
                    // Made to be pasted: a shell leaves a quoted ~ alone.
                    let shown = Some(tilde(&p)).filter(|s| quote(s) == *s || s.starts_with("~/") && quote(&s[1..]) == s[1..]).unwrap_or_else(|| quote(&p.to_string_lossy()));
                    let dir = p.parent().map(PathBuf::from).unwrap_or_else(home);
                    self.run_cmd(Cmd::Tell { title: "Recording saved".into(), body: format!("Watch it with: tui play {shown}"), then: Box::new(Cmd::OpenPath(dir)) })
                }
                Err(e) => self.notify("The recording is not complete", &e.to_string(), true),
            };
        }
        let p = new_file("XDG_VIDEOS_DIR", "Videos", "cast");
        match self.rend.record(&p) {
            Ok(()) => self.recording = Some((self.now(), p)),
            Err(e) => self.notify("Could not record", &e.to_string(), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_text_comes_out_clean() {
        let mut b = Buffer::new(12, 4);
        b.text(2, 1, "日本 ok", Style::default());
        b.text(2, 2, "  two", Style::default());
        assert_eq!(text_of(&b, Rect::new(2, 0, 9, 4)), "日本 ok\n  two");
        assert_eq!(text_of(&b, Rect::new(0, 3, 12, 1)), "");
        assert_eq!(text_of(&b, Rect::new(-5, -5, 40, 40)), "  日本 ok\n    two");
    }

    #[test]
    fn copies_can_be_found_and_forgotten() {
        let mut all: VecDeque<Clip> = ["cargo test", "Hello", "cargo run"].map(|t| Clip { text: t.into(), when: String::new() }).into();
        let mut c = Clips::default();
        let key = |c: KeyCode| KeyEvent::new(c, crossterm::event::KeyModifiers::NONE);
        c.typed("CARGO");
        assert_eq!(c.found(&all), [0, 2]);
        c.key(&key(KeyCode::Down), &mut all);
        assert_eq!(c.key(&key(KeyCode::Enter), &mut all), (Some(Cmd::PasteThis("cargo run".into())), false));
        c.key(&key(KeyCode::Delete), &mut all);
        assert_eq!(all.len(), 2);
        c.typed("zzz");
        // Nothing found: Enter does nothing, and the list stays.
        assert_eq!(c.key(&key(KeyCode::Enter), &mut all), (None, true));
    }
}
