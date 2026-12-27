//! The theme maker. Every change applies to the whole desktop at once and is
//! written to a file in `~/.config/tui/themes`. Built-in themes are never changed:
//! the first edit makes a copy.

use super::{App, Cursor, Cx, Mouse, Saved};
use crate::cmd::Cmd;
use crate::gfx::*;
use crate::keys::{CTRL, SHIFT};
use crate::render::CursorShape;
use crate::theme::{self, Draft, KEYS};
use crate::ui::{Input, List, hints};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};

/// Rows above the colours: the name and what the theme starts from.
const HEAD: usize = 2;
const LEFT: i32 = 40;
const SLIDERS: [(&str, f32); 3] = [("Hue", 360.0), ("Colour", 1.0), ("Light", 1.0)];

pub struct Themer {
    /// The theme on screen, and what its file says when it is one of yours.
    name: String,
    draft: Draft,
    list: List,
    slider: usize,
    /// Kept apart from the colour, so a trip through grey does not lose the hue.
    hsl: [f32; 3],
    hsl_of: Option<(usize, Rgb)>,
    typing: Option<Input>,
    undo: Vec<Draft>,
    /// Where the sliders were drawn, for the mouse.
    bars: Rect,
    dragging: bool,
    cursor: Option<Cursor>,
}

impl Themer {
    pub fn new() -> Themer {
        Themer {
            name: String::new(),
            draft: Draft::default(),
            list: List { sel: HEAD, top: 0 },
            slider: 0,
            hsl: [0.0; 3],
            hsl_of: None,
            typing: None,
            undo: vec![],
            bars: Rect::default(),
            dragging: false,
            cursor: None,
        }
    }

    /// Follow the theme in use, whoever changed it.
    fn sync(&mut self, cx: &Cx) {
        let now = &cx.config.theme;
        if *now != self.name {
            self.undo.clear();
            self.typing = None;
            self.name = now.clone();
        }
        self.draft = if theme::is_user(now) { theme::load(now).unwrap_or_else(|_| self.draft.clone()) } else { Draft { base: Some(now.clone()), set: Default::default() } };
        if let Some(c) = self.color(cx)
            && self.hsl_of != Some((self.list.sel, c)) {
                let new = theme::to_hsl(c);
                // Greys have no hue of their own; stay where the slider was.
                let h = if new[1] < 0.004 && self.hsl_of.is_some_and(|x| x.0 == self.list.sel) { self.hsl[0] } else { new[0] };
                self.hsl = [h, new[1], new[2]];
                self.hsl_of = Some((self.list.sel, c));
            }
    }

    fn color(&self, cx: &Cx) -> Option<Rgb> {
        self.list.sel.checked_sub(HEAD).and_then(|i| KEYS.get(i)).map(|(k, _)| value(cx.theme, k))
    }

    /// Change the theme through `f`, on a copy if it is not yours yet.
    fn edit(&mut self, cx: &mut Cx, f: impl FnOnce(&mut Draft)) {
        let mut d = self.draft.clone();
        f(&mut d);
        if d == self.draft {
            return;
        }
        if theme::is_user(&self.name) {
            if self.undo.last() != Some(&self.draft) {
                self.undo.push(self.draft.clone());
                self.undo.drain(..self.undo.len().saturating_sub(200));
            }
            match theme::save(&self.name, &d) {
                Ok(()) => cx.cmd(Cmd::Retheme),
                Err(e) => return cx.alert("Theme not saved", &e),
            }
        } else {
            match theme::create(&format!("my-{}", self.name), &d) {
                Ok(n) => {
                    cx.toast(&format!("This is now {n}"), "Your own copy. The original stays as it was");
                    self.undo = vec![self.draft.clone()];
                    self.name = n.clone();
                    cx.cmd(Cmd::Theme(n));
                }
                Err(e) => return cx.alert("Theme not saved", &e),
            }
        }
        self.draft = d;
    }

    fn put(&mut self, c: Rgb, cx: &mut Cx) {
        if let Some((k, _)) = self.list.sel.checked_sub(HEAD).and_then(|i| KEYS.get(i)) {
            self.edit(cx, |d| {
                d.set.insert(k, c);
            });
        }
    }

    fn slide(&mut self, i: usize, v: f32, cx: &mut Cx) {
        if self.color(cx).is_none() {
            return;
        }
        self.slider = i;
        self.hsl[i] = if i == 0 { v.rem_euclid(360.0) } else { v.clamp(0.0, 1.0) };
        let c = theme::from_hsl(self.hsl);
        // Remember the sliders exactly, since the colour is rounded.
        self.hsl_of = Some((self.list.sel, c));
        self.put(c, cx);
    }

    /// Step what the theme starts from: each of ours, then nothing.
    fn rebase(&mut self, by: i32, cx: &mut Cx) {
        let n = theme::builtin_names();
        let at = self.draft.base.as_ref().and_then(|b| n.iter().position(|x| x == b)).unwrap_or(n.len()) as i32;
        let to = (at + by).rem_euclid(n.len() as i32 + 1) as usize;
        if !theme::is_user(&self.name) {
            // On a theme of ours this row just picks another one.
            return cx.cmd(Cmd::Theme(n[to.min(n.len() - 1)].into()));
        }
        let keep = cx.theme.clone();
        self.edit(cx, |d| {
            d.base = n.get(to).map(|s| s.to_string());
            if d.base.is_none() {
                // Three colours are what everything else is worked out from.
                for (k, c) in [("bg", keep.bg), ("text", keep.text), ("accent", keep.accent)] {
                    d.set.entry(k).or_insert(c);
                }
            }
        });
    }

    fn accept(&mut self, cx: &mut Cx) {
        let Some(i) = self.typing.take() else { return };
        if self.list.sel == 0 {
            if !theme::is_user(&self.name) {
                match theme::copy(&self.name, &i.text) {
                    Ok(n) => cx.cmd(Cmd::Theme(n)),
                    Err(e) => cx.alert("Theme not saved", &e),
                }
                return;
            }
            match theme::rename(&self.name, &i.text) {
                Ok(n) => {
                    // Keep the history: it is still the same theme.
                    self.name = n.clone();
                    cx.cmd(Cmd::Theme(n));
                }
                Err(e) => cx.alert("Name not changed", &e),
            }
        } else {
            match theme::parse_color(&i.text) {
                Some(c) => self.put(c, cx),
                None => cx.alert("That is not a colour", "Type six digits, like ffa56b"),
            }
        }
    }

    fn type_in(&mut self, s: &str) {
        self.typing = Some(Input::new(s));
    }
}

fn value(t: &theme::Theme, k: &str) -> Rgb {
    match k {
        "bg" => t.bg,
        "text" => t.text,
        "accent" => t.accent,
        "accent2" => t.accent2,
        "surface" => t.surface,
        "sel" => t.sel,
        "muted" => t.muted,
        "border" => t.border,
        k => theme::SKY.iter().position(|x| *x == k).map(|i| t.sky[i]).or_else(|| theme::ANSI.iter().position(|x| *x == k).map(|i| t.ansi[i])).unwrap_or(t.text),
    }
}

/// A small window in the theme's colours.
fn sample(b: &mut Buffer, r: Rect, cx: &Cx) {
    let th = cx.theme;
    for y in 0..r.h {
        b.fill(Rect::new(r.x, r.y + y, r.w, 1), gradient(&th.sky, y as f32 / (r.h - 1).max(1) as f32));
    }
    if r.w < 26 || r.h < 8 {
        return;
    }
    let w = Rect::new(r.x + 3, r.y + 1, r.w - 6, r.h - 2);
    b.fill(w, th.bg);
    b.frame(w, &border_style(&cx.config.border), Style::fg(th.accent));
    b.text(w.x + 2, w.y, " a window ", Style::fg(th.text).bold());
    let (x, m) = (w.x + 2, w.w - 4);
    b.text_max(x, w.y + 1, m, "Text you read", Style::fg(th.text));
    b.text_max(x, w.y + 2, m, "Quiet text", Style::fg(th.muted));
    b.fill(Rect::new(w.x + 1, w.y + 3, w.w - 2, 1), th.sel);
    b.text_max(x, w.y + 3, m, "The selected row", Style::fg(th.text));
    let e = b.text(x, w.y + 4, " Yes ", Style::fg(th.on(th.accent)).on(th.accent).bold());
    b.text_max(e + 1, w.y + 4, m - 6, " No ", Style::fg(th.text).on(th.surface));
    if w.h > 7 {
        for i in 0..16 {
            let (cx, cy) = (x + (i % 8) * 3, w.y + 5 + i / 8);
            if cx + 3 < w.right() {
                b.text(cx, cy, "███", Style::fg(th.ansi[i as usize]));
            }
        }
    }
}

impl App for Themer {
    fn title(&self) -> String {
        "Theme maker".into()
    }
    fn icon(&self) -> &'static str {
        "%%"
    }
    fn size(&self) -> (i32, i32) {
        (84, 25)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        self.sync(cx);
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        self.cursor = None;
        let mine = theme::is_user(&self.name);
        let n = HEAD + KEYS.len();
        let vh = b.h - 3;
        self.list.fit(n, vh);
        let wide = b.w >= LEFT + 28;
        let lw = if wide { LEFT } else { b.w };
        for i in self.list.top..n.min(self.list.top + vh.max(0) as usize) {
            let y = 1 + (i - self.list.top) as i32;
            let on = i == self.list.sel;
            if on {
                b.tint(Rect::new(1, y, lw - 2, 1), th.sel);
            }
            let right = lw - 3;
            let field = self.typing.as_ref().filter(|_| on);
            match i.checked_sub(HEAD) {
                None => {
                    b.text(2, y, ["Name", "Starts from"][i], Style::fg(th.text));
                    let s = if i == 0 { self.name.clone() } else { format!("‹ {} ›", self.draft.base.as_deref().unwrap_or("your colours")) };
                    if let Some(f) = field {
                        b.fill(Rect::new(15, y, right - 15, 1), th.surface);
                        let x = f.draw(b, 15, y, right - 15, Style::fg(th.text).on(th.surface));
                        self.cursor = Some((x, y, CursorShape::Bar));
                    } else {
                        b.text_right(right, y, &s, Style::fg(th.accent));
                    }
                }
                Some(k) => {
                    let (key, label) = KEYS[k];
                    let c = value(th, key);
                    b.text(2, y, "███", Style::fg(c));
                    let e = b.text(6, y, label, Style::fg(th.text));
                    if let Some(f) = field {
                        b.fill(Rect::new(right - 9, y, 9, 1), th.surface);
                        let x = f.draw(b, right - 9, y, 9, Style::fg(th.text).on(th.surface));
                        self.cursor = Some((x, y, CursorShape::Bar));
                    } else {
                        let own = self.draft.set.contains_key(key);
                        b.text_right(right, y, &theme::hex(c), Style::fg(if own { th.text } else { th.muted }));
                        if !own && right - 9 - e > 5 {
                            b.text_right(right - 9, y, "auto", Style::fg(th.muted.mix(th.bg, 0.3)));
                        }
                    }
                }
            }
        }
        self.bars = Rect::default();
        if wide {
            let (x, w) = (LEFT + 1, b.w - LEFT - 3);
            let mut y = 1;
            if let Some(c) = self.color(cx) {
                let bw = w - 13;
                self.bars = Rect::new(x + 8, y, bw, 5);
                for (i, (name, max)) in SLIDERS.iter().enumerate() {
                    let on = i == self.slider;
                    let row = y + i as i32 * 2;
                    b.text(x, row, name, if on { Style::fg(th.accent).bold() } else { Style::fg(th.muted) });
                    let at = ((self.hsl[i] / max) * (bw - 1) as f32).round() as i32;
                    for j in 0..bw {
                        let mut h = self.hsl;
                        h[i] = j as f32 / (bw - 1).max(1) as f32 * max;
                        let c = theme::from_hsl(h);
                        let st = Style::fg(th.on(c)).on(c).bold();
                        b.text(x + 8 + j, row, if j == at { if on { "█" } else { "│" } } else { " " }, st);
                    }
                    let v = if i == 0 { format!("{:.0}°", self.hsl[0]) } else { format!("{:.0}%", self.hsl[i] * 100.0) };
                    b.text_right(x + w, row, &v, Style::fg(th.text));
                }
                y += 6;
                let key = KEYS[self.list.sel - HEAD].0;
                let against = match key {
                    "bg" | "surface" | "sel" => Some((th.text, "Text on it")),
                    "border" | "black" | "bright_black" | "sky_top" | "sky_mid" | "sky_low" | "horizon" => None,
                    _ => Some((th.bg, "On the background")),
                };
                if let Some((o, what)) = against {
                    let r = theme::contrast(c, o);
                    let (s, col) = if r >= 7.0 { ("easy to read", th.good) } else if r >= 4.5 { ("fine to read", th.good) } else if r >= 3.0 { ("a little faint", th.warn) } else { ("hard to read", th.bad) };
                    let e = b.text(x, y, &format!("{what}: "), Style::fg(th.muted));
                    b.text_max(e, y, x + w - e, s, Style::fg(col));
                }
            } else {
                let s = if self.list.sel == 0 { "Enter types a new name." } else if mine { "What colours you leave on auto come from." } else { "Arrows try the others." };
                b.text_max(x, y, w, s, Style::fg(th.muted));
                y += 6;
            }
            let r = Rect::new(x, y + 2, w, (b.h - y - 4).min(11));
            if r.h > 2 {
                sample(b, r, cx);
            }
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        let h: &[(&str, &str)] = if self.typing.is_some() {
            &[("Enter", "accept"), ("Esc", "cancel")]
        } else if self.list.sel < HEAD {
            &[("Enter", if self.list.sel == 0 { "rename" } else { "next" }), ("N", "new copy"), ("X", "delete"), ("E", "edit the file")]
        } else {
            &[("←→", "adjust"), ("Tab", "slider"), ("Enter", "type it"), ("Del", "auto"), ("^Z", "undo"), ("N", "new copy"), ("X", "delete")]
        };
        hints(b, 1, y, b.w - 2, h, th);
    }

    fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        self.sync(cx);
        if let Some(i) = &mut self.typing {
            match k.code {
                KeyCode::Enter => self.accept(cx),
                KeyCode::Esc => self.typing = None,
                _ => drop(i.key(&k)),
            }
            return;
        }
        let row = self.list.sel;
        let (step, big) = ([2.0, 0.01, 0.01][self.slider], if k.modifiers.contains(SHIFT) { 8.0 } else { 1.0 });
        match k.code {
            KeyCode::Char('z') if k.modifiers.contains(CTRL) => {
                if let Some(d) = self.undo.pop().filter(|_| theme::is_user(&self.name)) {
                    match theme::save(&self.name, &d) {
                        Ok(()) => cx.cmd(Cmd::Retheme),
                        Err(e) => cx.alert("Theme not saved", &e),
                    }
                }
            }
            KeyCode::Left | KeyCode::Right => {
                let by = if k.code == KeyCode::Left { -1.0 } else { 1.0 };
                match row {
                    0 => {}
                    1 => self.rebase(by as i32, cx),
                    _ => self.slide(self.slider, self.hsl[self.slider] + by * step * big, cx),
                }
            }
            KeyCode::Tab => self.slider = (self.slider + 1) % 3,
            KeyCode::BackTab => self.slider = (self.slider + 2) % 3,
            KeyCode::Enter if row == 1 => self.rebase(1, cx),
            KeyCode::Enter if row == 0 => {
                let n = if theme::is_user(&self.name) { self.name.clone() } else { format!("my-{}", self.name) };
                self.type_in(&n)
            }
            KeyCode::Enter => {
                let c = self.color(cx).map(theme::hex).unwrap_or_default();
                self.type_in(&c)
            }
            KeyCode::Char('#') if row >= HEAD => self.type_in("#"),
            KeyCode::Delete | KeyCode::Backspace if row >= HEAD => self.edit(cx, |d| {
                d.set.remove(KEYS[row - HEAD].0);
            }),
            KeyCode::Char('n') => match theme::copy(&self.name, &format!("my-{}", self.name.trim_start_matches("my-"))) {
                Ok(n) => cx.cmd(Cmd::Theme(n)),
                Err(e) => cx.alert("Theme not saved", &e),
            },
            KeyCode::Char('x') if theme::is_user(&self.name) => {
                cx.cmd(Cmd::Ask(format!("Delete the theme {}? This cannot be undone.", self.name), Box::new(Cmd::DropTheme(self.name.clone()))))
            }
            KeyCode::Char('x') => cx.toast("Nothing to delete", "This theme comes with TUI"),
            KeyCode::Char('e') if theme::is_user(&self.name) => cx.cmd(Cmd::Edit(theme::file(&self.name))),
            KeyCode::Char('e') => cx.toast("There is no file yet", "Change a colour, or press N for a copy"),
            KeyCode::Esc => *cx.close = true,
            _ => drop(self.list.key(&k, HEAD + KEYS.len(), 10)),
        }
    }

    fn mouse(&mut self, m: Mouse, cx: &mut Cx) {
        self.sync(cx);
        let n = HEAD + KEYS.len();
        let r = self.bars;
        match m.kind {
            MouseEventKind::ScrollUp => self.list.step(-1, n),
            MouseEventKind::ScrollDown => self.list.step(1, n),
            MouseEventKind::Down(MouseButton::Left) if r.contains(m.x, m.y) && (m.y - r.y) % 2 == 0 => {
                self.dragging = true;
                self.slider = ((m.y - r.y) / 2) as usize;
                self.mouse(Mouse { kind: MouseEventKind::Drag(MouseButton::Left), ..m }, cx);
            }
            MouseEventKind::Drag(MouseButton::Left) if self.dragging && r.w > 1 => {
                // The far right of the hue is the same red as the left, so stop short of it.
                let max = if self.slider == 0 { 359.0 } else { 1.0 };
                self.slide(self.slider, ((m.x - r.x) as f32 / (r.w - 1) as f32).clamp(0.0, 1.0) * max, cx);
            }
            MouseEventKind::Up(_) => self.dragging = false,
            MouseEventKind::Down(MouseButton::Left) if m.y >= 1 && (m.x < LEFT || r.w == 0) => {
                let i = self.list.top + (m.y - 1) as usize;
                if i < n {
                    let again = i == self.list.sel;
                    (self.list.sel, self.typing) = (i, None);
                    if i == 1 {
                        self.rebase(if m.x < LEFT - 10 { -1 } else { 1 }, cx);
                    } else if again && m.clicks == 2 {
                        self.key(KeyEvent::from(KeyCode::Enter), cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn paste(&mut self, s: &str, cx: &mut Cx) {
        match &mut self.typing {
            Some(i) => i.insert(s),
            // A copied colour goes straight in.
            None => {
                if let Some(c) = theme::parse_color(s) {
                    self.put(c, cx);
                }
            }
        }
    }

    fn saved(&self) -> Option<Saved> {
        Some(Saved::new("themes", None))
    }
}
