//! Keyboard and mouse routing.

use super::*;
use crate::apps::{BUILTIN, Mouse};
use crate::keys::{ALT, CTRL, SHIFT};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind};

pub(super) const POWER: [(char, &str, &str); 5] =
    [('L', "Lock", "stay signed in"), ('O', "Log out", "end this session"), ('S', "Suspend", "sleep, keep everything"), ('R', "Restart", "reboot the machine"), ('P', "Shut down", "power off")];

fn power_cmd(i: usize) -> Cmd {
    [Cmd::Lock, Cmd::Power(Power::Logout), Cmd::Power(Power::Suspend), Cmd::Power(Power::Reboot), Cmd::Power(Power::Shutdown)][i.min(4)].clone()
}

/// Which part of a window the pointer is over.
#[derive(Debug, PartialEq)]
enum Part {
    Title,
    Min,
    Max,
    Close,
    Edge(i32, i32),
    Content(i32, i32),
}

impl Desktop {
    pub(super) fn event(&mut self, e: Event) {
        let was_away = self.saver && self.lock.is_none();
        match e {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                self.last_input = self.now();
                self.dirty = true;
                if was_away {
                    self.saver = false;
                    self.wall_at = -1.0;
                    return;
                }
                self.key(k);
            }
            Event::Mouse(m) => {
                self.last_input = self.now();
                if was_away {
                    self.saver = false;
                    self.wall_at = -1.0;
                    self.dirty = true;
                    return;
                }
                self.mouse(m);
            }
            Event::Paste(s) => {
                self.last_input = self.now();
                self.dirty = true;
                if self.lock.is_some() {
                    return;
                }
                match &mut self.overlay {
                    Overlay::Launcher(l) => {
                        l.input.insert(&s);
                        l.search();
                    }
                    Overlay::Clips(c) => c.typed(&s),
                    Overlay::None => {
                        if let Some(id) = self.focus {
                            self.with_app(id, |a, cx| a.paste(&s, cx));
                            self.touch(id);
                        }
                    }
                    _ => {}
                }
            }
            Event::Resize(w, h) => {
                self.screen = Buffer::new(w as i32, h as i32);
                self.wall_at = -1.0;
                self.rend.invalidate();
                self.layout(false);
            }
            Event::FocusGained => {
                // The host may have drawn over us; start clean.
                self.rend.invalidate();
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn key(&mut self, k: KeyEvent) {
        if self.lock.is_some() {
            return self.lock_key(k);
        }
        self.splash_until = self.splash_until.min(self.now());
        let chord = Chord::of(&k);
        let bound = self.bound(&chord);
        if self.passthrough && bound != Some(Cmd::Passthrough) && matches!(self.overlay, Overlay::None) {
            return self.send_key_to_app(k);
        }
        if !matches!(self.overlay, Overlay::None) {
            return self.overlay_key(k, bound);
        }
        if self.window_mode && self.mode_key(k) {
            return;
        }
        match bound {
            Some(c) => self.run_cmd(c),
            None => self.send_key_to_app(k),
        }
    }

    fn send_key_to_app(&mut self, k: KeyEvent) {
        match self.focus {
            Some(id) => {
                self.with_app(id, |a, cx| a.key(k, cx));
                self.touch(id);
            }
            None => {
                // On an empty desktop, typing starts a search.
                if let KeyCode::Char(c) = k.code
                    && !k.modifiers.intersects(CTRL | ALT) && c != ' ' {
                        self.run_cmd(Cmd::Launcher);
                        self.overlay_key(k, None);
                    }
            }
        }
    }

    fn lock_key(&mut self, k: KeyEvent) {
        let Some(l) = &mut self.lock else { return };
        if l.checking {
            return;
        }
        match k.code {
            KeyCode::Enter if !l.input.is_empty() => {
                l.checking = true;
                let (tx, p) = (self.tx.clone(), std::mem::take(&mut l.input));
                std::thread::spawn(move || tx.send(Msg::Unlock(crate::auth::check(p))));
            }
            KeyCode::Char('u') if k.modifiers.contains(CTRL) => l.input.clear(),
            KeyCode::Char(c) if !k.modifiers.intersects(CTRL | ALT) && l.input.len() < 512 => l.input.push(c),
            KeyCode::Backspace => {
                l.input.pop();
            }
            KeyCode::Esc => l.input.clear(),
            _ => {}
        }
    }

    /// Keyboard-only window handling. Returns true when the key was used.
    fn mode_key(&mut self, k: KeyEvent) -> bool {
        let shift = k.modifiers.contains(SHIFT);
        let dir = match k.code {
            KeyCode::Left => Some(Dir::Left),
            KeyCode::Right => Some(Dir::Right),
            KeyCode::Up => Some(Dir::Up),
            KeyCode::Down => Some(Dir::Down),
            _ => None,
        };
        if k.modifiers.contains(ALT) && dir.is_some() {
            return false;
        }
        if let Some(d) = dir {
            if shift || self.tiled[self.ws] && k.modifiers.contains(CTRL) {
                self.resize_window(d);
            } else if self.tiled[self.ws] {
                self.move_window(d);
            } else {
                let (dx, dy) = d.delta();
                if let Some(w) = self.focus.and_then(|i| self.win(i)) {
                    w.float = Rect { x: w.target.x + dx * 4, y: w.target.y + dy * 2, ..if w.mode == Mode::Float { w.float } else { w.target } };
                    w.mode = Mode::Float;
                }
                self.layout(true);
            }
            return true;
        }
        let c = match k.code {
            KeyCode::Char(c) => c.to_ascii_lowercase(),
            KeyCode::Enter | KeyCode::Esc => {
                self.window_mode = false;
                return true;
            }
            KeyCode::Tab => {
                self.run_cmd(Cmd::Next);
                return true;
            }
            _ => return true,
        };
        if k.modifiers.intersects(ALT | CTRL) {
            return false;
        }
        let snap = |m: Mode, me: &mut Self| {
            if let Some(w) = me.focus.and_then(|i| me.win(i)) {
                w.mode = m;
            }
            me.layout(true);
        };
        match c {
            'h' => snap(Mode::Snap(Dir::Left), self),
            'l' => snap(Mode::Snap(Dir::Right), self),
            'k' => snap(Mode::Snap(Dir::Up), self),
            'j' => snap(Mode::Snap(Dir::Down), self),
            'm' => self.run_cmd(Cmd::Maximize),
            'n' => self.run_cmd(Cmd::Minimize),
            't' => self.run_cmd(Cmd::Tile),
            'q' => self.run_cmd(Cmd::Close),
            '1'..='9' => self.run_cmd(Cmd::Send(c as usize - '1' as usize)),
            _ => {}
        }
        if self.focus.is_none() {
            self.window_mode = false;
        }
        true
    }

    fn overlay_key(&mut self, k: KeyEvent, bound: Option<Cmd>) {
        let mut ov = std::mem::replace(&mut self.overlay, Overlay::None);
        let mut run = None;
        let mut keep = true;
        match &mut ov {
            Overlay::Launcher(l) => match k.code {
                _ if bound == Some(Cmd::Launcher) => keep = false,
                KeyCode::Esc => keep = false,
                KeyCode::Enter => {
                    run = l.accept();
                    keep = run.is_none();
                }
                KeyCode::Tab => l.complete(),
                KeyCode::Char('n' | 'j') if k.modifiers.contains(CTRL) => l.list.step(1, l.results.len()),
                KeyCode::Char('p' | 'k') if k.modifiers.contains(CTRL) => l.list.step(-1, l.results.len()),
                KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                    let n = l.results.len();
                    l.list.key(&k, n, 8);
                }
                _ => {
                    let before = l.input.text.clone();
                    l.input.key(&k);
                    if l.input.text != before {
                        l.search();
                    }
                }
            },
            Overlay::Menu(m) => {
                let n = m.items.len();
                match k.code {
                    KeyCode::Down | KeyCode::Tab => m.sel = Some(m.sel.map(|i| (i + 1) % n).unwrap_or(0)),
                    KeyCode::Up => m.sel = Some(m.sel.map(|i| (i + n - 1) % n).unwrap_or(n - 1)),
                    KeyCode::Enter => {
                        run = m.sel.map(|i| m.items[i].1.clone());
                        keep = false;
                    }
                    _ => keep = false,
                }
            }
            Overlay::Confirm(c) => match k.code {
                KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => c.yes ^= true,
                KeyCode::Char('y' | 'Y') => {
                    run = Some(c.then.clone());
                    keep = false;
                }
                KeyCode::Enter => {
                    run = c.yes.then(|| c.then.clone());
                    keep = false;
                }
                KeyCode::Esc | KeyCode::Char('n' | 'N') => keep = false,
                _ => {}
            },
            Overlay::Power(sel, _) => match k.code {
                KeyCode::Up => *sel = (*sel + 4) % 5,
                KeyCode::Down | KeyCode::Tab => *sel = (*sel + 1) % 5,
                KeyCode::Enter => {
                    run = Some(power_cmd(*sel));
                    keep = false;
                }
                KeyCode::Char(c) => {
                    if let Some(i) = POWER.iter().position(|p| p.0 == c.to_ascii_uppercase()) {
                        run = Some(power_cmd(i));
                        keep = false;
                    }
                }
                KeyCode::Esc => keep = false,
                _ => {}
            },
            Overlay::Clips(_) if bound == Some(Cmd::Clipboard) => keep = false,
            Overlay::Clips(c) => (run, keep) = c.key(&k, &mut self.clips),
            Overlay::Pick(p) => keep = self.pick_key(p, &k) && matches!(self.overlay, Overlay::None),
            Overlay::Inbox(top, _) => match k.code {
                KeyCode::Up => *top = top.saturating_sub(1),
                KeyCode::Down => *top += 1,
                KeyCode::Char('c' | 'C') => {
                    run = Some(Cmd::ClearNotifications);
                    keep = false;
                }
                _ => keep = false,
            },
            Overlay::Overview => {
                self.overlay = Overlay::Overview;
                let d = match k.code {
                    KeyCode::Left => Some(Dir::Left),
                    KeyCode::Right => Some(Dir::Right),
                    KeyCode::Up => Some(Dir::Up),
                    KeyCode::Down => Some(Dir::Down),
                    _ => None,
                };
                if let (Some(d), Some(id)) = (d, self.focus) {
                    let v: Vec<(u32, Rect)> = self.windows.iter().filter(|w| w.ws == self.ws && !w.min && w.id != id).map(|w| (w.id, w.target)).collect();
                    let from = self.win(id).map(|w| w.target).unwrap_or_default();
                    if let Some(o) = wm::toward(from, d, &v) {
                        self.set_focus(Some(o));
                    }
                    return;
                }
                match k.code {
                    KeyCode::Tab => self.run_cmd(Cmd::Next),
                    KeyCode::Char('q') => {
                        self.leave_overview();
                        self.run_cmd(Cmd::Close);
                        if matches!(self.overlay, Overlay::None) {
                            self.run_cmd(Cmd::Overview);
                        }
                    }
                    KeyCode::Enter | KeyCode::Esc => self.leave_overview(),
                    _ => {
                        self.leave_overview();
                        if let Some(c) = bound.filter(|c| *c != Cmd::Overview) {
                            self.run_cmd(c);
                        }
                    }
                }
                return;
            }
            Overlay::None => {}
        }
        if keep {
            self.overlay = ov;
        }
        if let Some(c) = run {
            self.run_cmd(c);
        }
        self.dirty = true;
    }

    // ── mouse ───────────────────────────────────────────────────────────────

    pub(super) fn con_mouse(&mut self, dx: i32, dy: i32, buttons: u8, wheel: i32) {
        let Some((x, y, was)) = self.con_mouse else { return };
        let nx = (x + dx as f32 / 9.0).clamp(0.0, self.screen.w as f32 - 0.01);
        let ny = (y + dy as f32 / 18.0).clamp(0.0, self.screen.h as f32 - 0.01);
        self.con_mouse = Some((nx, ny, buttons));
        let mk = |kind| Event::Mouse(MouseEvent { kind, column: nx as u16, row: ny as u16, modifiers: KeyModifiers::NONE });
        const B: [(u8, MouseButton); 3] = [(1, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)];
        if (nx as i32, ny as i32) != (x as i32, y as i32) {
            let held = B.iter().find(|b| buttons & was & b.0 != 0);
            self.event(mk(held.map(|b| MouseEventKind::Drag(b.1)).unwrap_or(MouseEventKind::Moved)));
        }
        for (bit, b) in B {
            if buttons & bit != 0 && was & bit == 0 {
                self.event(mk(MouseEventKind::Down(b)));
            } else if buttons & bit == 0 && was & bit != 0 {
                self.event(mk(MouseEventKind::Up(b)));
            }
        }
        if wheel != 0 {
            self.event(mk(if wheel < 0 { MouseEventKind::ScrollUp } else { MouseEventKind::ScrollDown }));
        }
        self.dirty = true;
    }

    /// Topmost window under the pointer, and the part of it.
    fn hit(&self, x: i32, y: i32) -> Option<(u32, Part)> {
        let mut v: Vec<&Window> = self.windows.iter().filter(|w| w.ws == self.ws && !w.min && w.target.contains(x, y)).collect();
        v.sort_by_key(|w| w.seen);
        let w = v.last()?;
        let r = w.target;
        let m = self.shown_mode(w);
        let i = wm::inner(r, m);
        if i.contains(x, y) {
            return Some((w.id, Part::Content(x - i.x, y - i.y)));
        }
        if y == r.y {
            let b = x - (r.right() - 11);
            let p = match b {
                0..=2 => Part::Min,
                3..=5 => Part::Max,
                6..=8 => Part::Close,
                _ if x == r.x && m == Mode::Float => Part::Edge(-1, -1),
                _ if x == r.right() - 1 && m == Mode::Float => Part::Edge(1, -1),
                _ => Part::Title,
            };
            return Some((w.id, p));
        }
        // Corners are generous: two cells along the bottom.
        let ex = if x <= r.x + 1 { -1 } else if x >= r.right() - 2 { 1 } else { 0 };
        let ey = if y == r.bottom() - 1 { 1 } else { 0 };
        Some((w.id, Part::Edge(ex, ey)))
    }

    fn send_mouse(&mut self, id: u32, m: MouseEvent, clicks: u8) {
        let Some(w) = self.win(id) else { return };
        let (t, id) = (w.target, w.id);
        let mode = self.windows.iter().find(|w| w.id == id).map(|w| self.shown_mode(w)).unwrap_or(Mode::Float);
        let i = wm::inner(t, mode);
        let ev = Mouse { kind: m.kind, x: m.column as i32 - i.x, y: m.row as i32 - i.y, mods: m.modifiers, clicks };
        self.with_app(id, |a, cx| a.mouse(ev, cx));
        self.touch(id);
    }

    fn popup(&mut self, x: i32, y: i32, items: Vec<(String, Cmd)>) {
        if items.is_empty() {
            return;
        }
        let w = items.iter().map(|i| text_width(&i.0)).max().unwrap_or(0) + 4;
        let h = items.len() as i32 + 2;
        let r = Rect::new(x.min(self.screen.w - w).max(0), y.min(self.screen.h - h).max(0), w, h);
        self.overlay = Overlay::Menu(Menu { items, r, sel: None });
        self.dirty = true;
    }

    fn mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column as i32, m.row as i32);
        let moved = self.pointer != (x, y);
        // The bar lights up under the pointer, and goes out behind it.
        let bar = if self.cfg.bar == "bottom" { self.screen.h - 1 } else { 0 };
        if (y == bar || self.pointer.1 == bar) && self.pointer != (x, y) {
            self.dirty = true;
        }
        self.pointer = (x, y);
        if self.lock.is_some() {
            return;
        }
        let now = self.now();
        let mut clicks = 1;
        if let MouseEventKind::Down(b) = m.kind {
            self.splash_until = self.splash_until.min(now);
            clicks = match &self.click {
                Some(c) if c.x == x && c.y == y && c.btn == b && now - c.at < 0.4 => c.n % 3 + 1,
                _ => 1,
            };
            self.click = Some(Click { x, y, at: now, btn: b, n: clicks });
        }
        // A click on a notification does what it offers, and puts it away.
        if let (MouseEventKind::Down(MouseButton::Left), Some(i)) = (m.kind, self.toast_hits.iter().position(|r| r.contains(x, y))) {
            self.toast_hits.clear();
            self.dirty = true;
            if i < self.toasts.len() {
                let t = self.toasts.remove(self.toasts.len() - 1 - i);
                self.unread = self.unread.saturating_sub(1);
                if let Some(c) = t.then {
                    self.overlay = Overlay::None;
                    self.run_cmd(c);
                }
            }
            return;
        }
        if !matches!(self.overlay, Overlay::None) {
            return self.overlay_mouse(m);
        }
        if self.drag.is_some() {
            return self.drag_mouse(m, moved);
        }
        // Bar.
        if let Some(h) = self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|h| h.1.clone()) {
            return self.bar_mouse(h, m);
        }
        let hit = self.hit(x, y);
        let alt = m.modifiers.contains(ALT);
        match (m.kind, hit) {
            (MouseEventKind::Moved, h) => {
                // Icons light up under the pointer.
                if self.icon_hits.iter().any(|(r, _)| r.contains(x, y)) || self.con_mouse.is_some() || self.icon_hits.iter().any(|(r, _)| Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2).contains(x, y)) {
                    self.dirty = true;
                }
                if let Some((id, Part::Content(..))) = h
                    && self.win(id).is_some_and(|w| w.app.grabs_mouse()) {
                        self.send_mouse(id, m, 1);
                    }
            }
            (MouseEventKind::ScrollUp | MouseEventKind::ScrollDown | MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight, Some((id, Part::Content(..)))) => self.send_mouse(id, m, 1),
            (MouseEventKind::ScrollUp, None) => self.run_cmd(Cmd::WorkspaceRel(-1)),
            (MouseEventKind::ScrollDown, None) => self.run_cmd(Cmd::WorkspaceRel(1)),
            (MouseEventKind::Down(b), Some((id, part))) => {
                self.set_focus(Some(id));
                let r = self.win(id).map(|w| w.target).unwrap_or_default();
                let dropped = self.drop_focused();
                match (b, part) {
                    // It hangs from the top, so only its lower edge moves.
                    (MouseButton::Left, Part::Edge(_, 1)) if dropped => self.drag = Some(Drag::Resize(id, (0, 1), r, (x, y))),
                    (MouseButton::Left, Part::Title) if dropped && clicks != 2 => {}
                    (_, Part::Edge(..)) | (MouseButton::Right, Part::Title) if dropped => {}
                    (MouseButton::Left, Part::Title) if clicks == 2 => self.run_cmd(Cmd::Maximize),
                    (MouseButton::Left, Part::Title) => self.drag = Some(Drag::Move(id, x - r.x, y - r.y, false, None)),
                    (MouseButton::Left, Part::Content(..)) if alt && !dropped => self.drag = Some(Drag::Move(id, x - r.x, y - r.y, false, None)),
                    (MouseButton::Right, Part::Content(..)) if alt && !dropped => {
                        let (cx, cy) = r.center();
                        self.drag = Some(Drag::Resize(id, (if x < cx { -1 } else { 1 }, if y < cy { -1 } else { 1 }), r, (x, y)));
                    }
                    (MouseButton::Left, Part::Edge(ex, ey)) => self.drag = Some(Drag::Resize(id, (ex, ey), r, (x, y))),
                    (MouseButton::Left, Part::Min) => self.run_cmd(Cmd::Minimize),
                    (MouseButton::Left, Part::Max) => self.run_cmd(Cmd::Maximize),
                    (MouseButton::Left, Part::Close) => self.run_cmd(Cmd::Close),
                    (MouseButton::Right, Part::Content(cx, cy)) if !self.win(id).is_some_and(|w| w.app.grabs_mouse()) || m.modifiers.contains(SHIFT) => {
                        let v = self.win(id).map(|w| w.app.menu(cx, cy)).unwrap_or_default();
                        self.touch(id);
                        self.popup(x, y, v);
                    }
                    (MouseButton::Right, Part::Title | Part::Edge(..)) => {
                        let mut v = vec![("Minimise".to_string(), Cmd::Minimize), ("Maximise".into(), Cmd::Maximize), ("Full screen".into(), Cmd::Fullscreen), ("Left half".into(), Cmd::Move(Dir::Left)), ("Right half".into(), Cmd::Move(Dir::Right))];
                        v.extend((0..self.cfg.workspaces).filter(|n| *n != self.ws).map(|n| (format!("Send to workspace {}", n + 1), Cmd::Send(n))));
                        v.push(("Close".into(), Cmd::Close));
                        self.popup(x, y, v);
                    }
                    (_, Part::Content(..)) => {
                        self.drag = Some(Drag::Content(id));
                        self.send_mouse(id, m, clicks);
                    }
                    _ => {}
                }
            }
            (MouseEventKind::Down(MouseButton::Left), None) => {
                if clicks == 1 && let Some(k) = self.icon_hits.iter().find(|(r, _)| r.contains(x, y)).map(|h| h.1) {
                    self.run_cmd(Cmd::App(BUILTIN[k].id.into()));
                }
            }
            (MouseEventKind::Down(MouseButton::Right), None) => {
                let tile = if self.tiled[self.ws] { "Stop tiling" } else { "Tile windows" };
                self.popup(
                    x,
                    y,
                    vec![
                        ("Open…".into(), Cmd::Launcher),
                        ("Terminal".into(), Cmd::App("terminal".into())),
                        ("Files".into(), Cmd::App("files".into())),
                        (tile.into(), Cmd::Tile),
                        ("Next wallpaper".into(), Cmd::Wallpaper("next".into())),
                        ("Next theme".into(), Cmd::Theme("next".into())),
                        ("Screenshot…".into(), Cmd::Capture),
                        ("Settings".into(), Cmd::App("settings".into())),
                        ("Leave…".into(), Cmd::PowerMenu),
                    ],
                );
            }
            _ => {}
        }
    }

    fn bar_mouse(&mut self, h: Hit, m: MouseEvent) {
        let scroll = match m.kind {
            MouseEventKind::ScrollUp => 1,
            MouseEventKind::ScrollDown => -1,
            _ => 0,
        };
        let left = m.kind == MouseEventKind::Down(MouseButton::Left);
        match h {
            Hit::Volume if scroll != 0 => self.run_cmd(Cmd::Volume(if scroll > 0 { "+5" } else { "-5" }.into())),
            Hit::Volume if left => self.run_cmd(Cmd::Volume("mute".into())),
            Hit::Cmd(Cmd::Workspace(_)) if scroll != 0 => self.run_cmd(Cmd::WorkspaceRel(-scroll)),
            Hit::Inbox if left => {
                self.overlay = Overlay::Inbox(0, Rect::default());
                self.unread = 0;
                self.toasts.clear();
                self.dirty = true;
            }
            // The buttons act on a left click. Elsewhere they are part of their widget.
            Hit::Cmd(Cmd::Music(_)) if !left => self.bar_mouse(Hit::Widget(crate::widget::MUSIC.into()), m),
            Hit::Cmd(c) if left => self.run_cmd(c),
            Hit::Widget(n) => {
                let Some(w) = crate::widget::get(&n) else { return };
                if w.native && scroll != 0 {
                    return self.bar_mouse(Hit::Volume, m);
                }
                let act = match scroll {
                    1 => w.up.clone(),
                    -1 => w.down.clone(),
                    _ if left => match w.click.clone() {
                        Some(crate::widget::Click::Cmd(c)) => Some(c),
                        Some(crate::widget::Click::Copy) => {
                            let s = crate::widget::state(&n).map(|s| s.line).unwrap_or_default();
                            let s: String = crate::widget::pieces(&s, 999, &self.th).into_iter().map(|p| p.0).collect();
                            self.notify("Copied", &s, false);
                            Some(Cmd::Copy(s))
                        }
                        None if w.native => Some(Cmd::Music("play".into())),
                        None => Some(Cmd::WidgetRefresh(n.clone())),
                    },
                    _ => None,
                };
                if let Some(c) = act {
                    self.run_cmd(c);
                    // What it did may change what there is to show.
                    crate::widget::refresh(&n, std::time::Duration::from_millis(400));
                } else if m.kind == MouseEventKind::Down(MouseButton::Right) {
                    let y = if self.cfg.bar == "bottom" { self.screen.h - if w.native { 5 } else { 7 } } else { 1 };
                    let mut v: Vec<(String, Cmd)> = if w.native { vec![] } else { vec![("Refresh".into(), Cmd::WidgetRefresh(n.clone())), ("Edit".into(), Cmd::WidgetEdit(n.clone()))] };
                    v.extend([("Take out of the bar".into(), Cmd::Widget(n, false)), ("All widgets".into(), Cmd::App("widgets".into()))]);
                    self.popup(m.column as i32, y, v);
                }
            }
            Hit::Task(id) if left => {
                if self.focus == Some(id) {
                    self.run_cmd(Cmd::Minimize);
                } else {
                    self.activate(id);
                }
            }
            Hit::Task(id) if m.kind == MouseEventKind::Down(MouseButton::Middle) => {
                self.activate(id);
                self.run_cmd(Cmd::Close);
            }
            _ => {}
        }
    }

    fn drag_mouse(&mut self, m: MouseEvent, moved: bool) {
        let (x, y) = (m.column as i32, m.row as i32);
        let up = matches!(m.kind, MouseEventKind::Up(_));
        let area = self.area();
        // A button press during a drag means we missed the release.
        if matches!(m.kind, MouseEventKind::Down(_) | MouseEventKind::Moved) && !matches!(self.drag, Some(Drag::Content(_))) {
            self.drag = None;
            return;
        }
        let tiled = self.tiled[self.ws];
        match self.drag.take() {
            Some(Drag::Content(id)) => {
                let n = self.click.as_ref().map(|c| c.n).unwrap_or(1);
                self.send_mouse(id, m, n);
                if !up {
                    self.drag = Some(Drag::Content(id));
                }
            }
            Some(Drag::Move(id, mut gx, gy, mut went, mut zone)) => {
                if up {
                    if went && tiled {
                        // Dropped on another tile: trade places.
                        let o = self.windows.iter().find(|w| w.ws == self.ws && !w.min && w.id != id && w.target.contains(x, y)).map(|w| w.id);
                        let p = |i| self.windows.iter().position(|w| w.id == i);
                        if let (Some(a), Some(b)) = (p(id), o.and_then(p)) {
                            self.windows.swap(a, b);
                        }
                        self.layout(true);
                    } else if let (Some(z), Some(w)) = (zone, self.win(id)) {
                        w.mode = z;
                        self.layout(true);
                    }
                    self.dirty = true;
                    return;
                }
                if moved {
                    if !tiled {
                        let tw = self.win(id).map(|w| (w.mode, w.target, w.float));
                        if let Some((mode, t, f)) = tw {
                            if mode != Mode::Float && !went {
                                // Pull free, keeping the pointer over the title.
                                gx = (gx * f.w / t.w.max(1)).clamp(1, f.w - 2);
                            }
                            if let Some(w) = self.win(id) {
                                w.mode = Mode::Float;
                                w.float = Rect::new(x - gx, (y - gy).max(area.y), f.w, f.h);
                            }
                        }
                        zone = wm::snap_zone(x, y, area);
                        self.layout(false);
                    }
                    went = true;
                }
                self.drag = Some(Drag::Move(id, gx, gy, went, zone));
            }
            Some(Drag::Resize(id, e, r, at)) => {
                if up {
                    return;
                }
                if moved {
                    let (dx, dy) = (x - at.0, y - at.1);
                    if let Some(w) = self.win(id).filter(|w| w.mode == Mode::Drop) {
                        w.float.h = (r.h + dy).clamp(wm::MIN_H, area.h);
                    } else if tiled {
                        let a = area.w >= area.h * 2;
                        let t = if a { (x - area.x) as f32 / area.w as f32 } else { (y - area.y) as f32 / area.h as f32 };
                        self.ratio[self.ws] = t.clamp(0.2, 0.8);
                    } else if let Some(w) = self.win(id) {
                        let mut q = r;
                        if e.0 > 0 {
                            q.w = (r.w + dx).max(wm::MIN_W);
                        } else if e.0 < 0 {
                            q.w = (r.w - dx).max(wm::MIN_W);
                            q.x = r.right() - q.w;
                        }
                        if e.1 > 0 {
                            q.h = (r.h + dy).max(wm::MIN_H);
                        } else if e.1 < 0 {
                            q.h = (r.h - dy).clamp(wm::MIN_H, (r.bottom() - area.y).max(wm::MIN_H));
                            q.y = r.bottom() - q.h;
                        }
                        w.mode = Mode::Float;
                        w.float = q;
                    }
                    self.layout(false);
                }
                self.drag = Some(Drag::Resize(id, e, r, at));
            }
            None => {}
        }
        self.dirty = true;
    }

    fn overlay_mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column as i32, m.row as i32);
        let left = m.kind == MouseEventKind::Down(MouseButton::Left);
        let press = matches!(m.kind, MouseEventKind::Down(_));
        let mut ov = std::mem::replace(&mut self.overlay, Overlay::None);
        let mut run = None;
        let mut keep = true;
        match &mut ov {
            Overlay::Launcher(l) => {
                let row = y - l.rect.y - 3;
                let i = l.list.top + row.max(0) as usize;
                let over = l.rect.contains(x, y) && row >= 0 && row < l.rect.h - 5 && i < l.results.len();
                match m.kind {
                    MouseEventKind::ScrollUp => l.list.step(-1, l.results.len()),
                    MouseEventKind::ScrollDown => l.list.step(1, l.results.len()),
                    MouseEventKind::Moved if over => l.list.sel = i,
                    MouseEventKind::Down(MouseButton::Left) if over => {
                        l.list.sel = i;
                        run = l.accept();
                        keep = false;
                    }
                    MouseEventKind::Down(_) if !l.rect.contains(x, y) => keep = false,
                    _ => {}
                }
            }
            Overlay::Menu(k) => {
                let i = y - k.r.y - 1;
                let over = k.r.contains(x, y) && i >= 0 && (i as usize) < k.items.len();
                if over {
                    k.sel = Some(i as usize);
                }
                // Releasing over an entry counts too, for press-drag-release users.
                if over && (left || matches!(m.kind, MouseEventKind::Up(MouseButton::Right)) && i > 0) {
                    run = Some(k.items[i as usize].1.clone());
                    keep = false;
                } else if press && !over {
                    keep = false;
                }
            }
            Overlay::Confirm(c) if left && y == c.r.bottom() - 2 => {
                if (c.r.right() - 24..c.r.right() - 14).contains(&x) {
                    keep = false;
                } else if (c.r.right() - 12..c.r.right() - 3).contains(&x) {
                    run = Some(c.then.clone());
                    keep = false;
                }
            }
            Overlay::Power(sel, r) => {
                let i = (y - r.y - 2).div_euclid(2);
                let over = r.contains(x, y) && (y - r.y) % 2 == 0 && (0..5).contains(&i);
                if over {
                    *sel = i as usize;
                }
                if left && over {
                    run = Some(power_cmd(i as usize));
                    keep = false;
                } else if press && !r.contains(x, y) {
                    keep = false;
                }
            }
            Overlay::Clips(c) => (run, keep) = c.mouse(&m, &self.clips),
            Overlay::Pick(p) => keep = self.pick_mouse(p, &m) && matches!(self.overlay, Overlay::None),
            Overlay::Inbox(top, r) => match m.kind {
                MouseEventKind::ScrollUp => *top = top.saturating_sub(1),
                MouseEventKind::ScrollDown => *top += 1,
                MouseEventKind::Down(MouseButton::Left) if r.contains(x, y) && y > r.y && y < r.bottom() - 2 => {
                    run = self.notes.get(*top + ((y - r.y - 1) / 3) as usize).and_then(|n| n.then.clone());
                    keep = false;
                }
                MouseEventKind::Down(_) => keep = false,
                _ => {}
            },
            Overlay::Overview => {
                self.overlay = Overlay::Overview;
                if press {
                    if let Some((id, p)) = self.hit(x, y) {
                        self.set_focus(Some(id));
                        self.leave_overview();
                        if p == Part::Close {
                            self.run_cmd(Cmd::Close);
                        }
                    } else {
                        self.leave_overview();
                    }
                }
                return;
            }
            _ => {}
        }
        if keep {
            self.overlay = ov;
        }
        if let Some(c) = run {
            self.run_cmd(c);
        }
        self.dirty = true;
    }
}
