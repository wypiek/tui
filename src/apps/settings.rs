//! Settings. Every change applies at once and is written to config.toml.

use super::{App, Cx, Mouse};
use crate::cmd::Cmd;
use crate::config::Config;
use crate::gfx::*;
use crate::ui::{List, hints};
use crate::{theme, update, wallpaper, widget};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};

enum Kind {
    Pick(Vec<String>),
    Flag,
    Num(u32, u32, u32),
    Do(Cmd),
}

struct Row {
    key: &'static str,
    label: &'static str,
    help: &'static str,
    kind: Kind,
}

const TABS: [&str; 6] = ["Look", "Wallpaper", "Bar", "Desktop", "Session", "Updates"];
const BAR: usize = 2;
const UPDATES: usize = 5;

pub struct Settings {
    /// Just opened or switched: start on the one in use.
    fresh: bool,
    /// Every widget, those in the bar first, and one to keep selected as they move.
    widgets: Vec<widget::Widget>,
    follow: Option<String>,
    tab: usize,
    list: List,
    preview: wallpaper::Wallpaper,
    /// Clickable areas from the last draw: tab strip ends and the first row.
    tab_x: Vec<(i32, i32)>,
    first: i32,
    width: i32,
}

fn rows(tab: usize) -> Vec<Row> {
    let strs = |v: &[&str]| Kind::Pick(v.iter().map(|s| s.to_string()).collect());
    let r = |key, label, help, kind| Row { key, label, help, kind };
    match tab {
        0 => vec![
            r("", "Make your own", "Open the theme maker on the theme in use", Kind::Do(Cmd::App("themes".into()))),
            r("border", "Window border", "The line drawn around windows", strs(&BORDER_STYLES)),
            r("shadows", "Shadows", "Shade what lies beneath a window", Kind::Flag),
            r("glass", "Glass", "Let the wallpaper tint through windows, in percent", Kind::Num(0, 60, 10)),
            r("animations", "Animations", "Windows open, close and glide. Off for a still desktop", Kind::Flag),
            r("clock_24h", "24-hour clock", "Otherwise the clock shows am and pm", Kind::Flag),
        ],
        1 => vec![],
        BAR => vec![
            r("", "Make your own", "Opens a small file to fill in. The bar follows as you save", Kind::Do(Cmd::WidgetNew)),
            r("bar", "Bar position", "Where the bar sits", strs(&["top", "bottom"])),
        ],
        3 => vec![
            r("workspaces", "Workspaces", "How many to keep", Kind::Num(1, 9, 1)),
            r("tiling", "Tile by default", "New workspaces arrange windows for you", Kind::Flag),
            r("gap", "Tile gap", "Cells between tiled windows", Kind::Num(0, 4, 1)),
            r("desktop_icons", "Desktop apps", "A short list of apps on the desktop", Kind::Flag),
            r("desktop_clock", "Desktop clock", "The large clock on an empty desktop", Kind::Flag),
            r("wallpaper_fps", "Wallpaper speed", "Frames per second. 0 holds it still, which suits slow links", Kind::Num(0, 30, 2)),
        ],
        UPDATES => {
            let mut v = vec![
                r("update_check", "Look for updates", "Ask GitHub once a day whether there is a new version, and tell you", Kind::Flag),
                r("", "Look now", "Ask GitHub for the newest version", Kind::Do(Cmd::CheckUpdate)),
            ];
            if update::known().is_some() {
                v.insert(0, r("", "Update now", "Runs tui update in a terminal, then offers to restart with your windows", Kind::Do(Cmd::Update)));
            }
            v
        }
        _ => vec![
            r("restore", "Reopen windows", "Start with what was open last time, where it was", Kind::Flag),
            r("keep_running", "Keep running", "Close the terminal or lose the connection, and tui comes back to it all. From the next start", Kind::Flag),
            r("notify_after", "Say when done", "When a command took this many seconds and you are elsewhere. 0 is never", Kind::Num(0, 300, 5)),
            r("game_mode", "Rest during games", "Hold the scene still while a game runs, with no screensaver", Kind::Flag),
            r("screensaver_after", "Screensaver after", "Idle minutes. 0 is never", Kind::Num(0, 120, 5)),
            r("screensaver", "Screensaver", "Scene to play while idle", strs(wallpaper::NAMES)),
            r("lock_after", "Lock after", "Idle minutes. 0 is never", Kind::Num(0, 120, 5)),
            r("copy_on_select", "Copy on select", "Selecting text in a terminal copies it", Kind::Flag),
            r("splash", "Start animation", "Play the logo when a session starts", Kind::Flag),
        ],
    }
}

fn value(c: &Config, k: &str) -> String {
    match k {
        "border" => c.border.clone(),
        "bar" => c.bar.clone(),
        "screensaver" => c.screensaver.clone(),
        "shadows" => c.shadows.to_string(),
        "animations" => c.animations.to_string(),
        "clock_24h" => c.clock_24h.to_string(),
        "tiling" => c.tiling.to_string(),
        "desktop_icons" => c.desktop_icons.to_string(),
        "desktop_clock" => c.desktop_clock.to_string(),
        "copy_on_select" => c.copy_on_select.to_string(),
        "splash" => c.splash.to_string(),
        "restore" => c.restore.to_string(),
        "keep_running" => c.keep_running.to_string(),
        "notify_after" => c.notify_after.to_string(),
        "update_check" => c.update_check.to_string(),
        "game_mode" => c.game_mode.to_string(),
        "glass" => c.glass.to_string(),
        "workspaces" => c.workspaces.to_string(),
        "gap" => c.gap.to_string(),
        "wallpaper_fps" => c.wallpaper_fps.to_string(),
        "screensaver_after" => c.screensaver_after.to_string(),
        "lock_after" => c.lock_after.to_string(),
        _ => String::new(),
    }
}

impl Settings {
    pub fn new() -> Settings {
        Settings { fresh: true, widgets: vec![], follow: None, tab: 0, list: List::default(), preview: Default::default(), tab_x: vec![], first: 0, width: 80 }
    }

    /// Opened on the bar's page.
    pub fn bar() -> Settings {
        Settings { tab: BAR, ..Settings::new() }
    }

    fn sync(&mut self, c: &Config) {
        if self.tab != BAR {
            return;
        }
        self.widgets = widget::all();
        self.widgets.sort_by_key(|w| c.widgets.iter().position(|n| *n == w.name).unwrap_or(usize::MAX));
        if let Some(i) = self.follow.take().and_then(|f| self.widgets.iter().position(|w| w.name == f)) {
            self.list.sel = i;
        }
    }

    /// The widget under the selection.
    fn widget(&self) -> Option<&widget::Widget> {
        self.widgets.get(self.list.sel).filter(|_| self.tab == BAR)
    }

    /// Options above the plain rows: themes on Look, scenes on Wallpaper, widgets on Bar.
    fn choices(&self) -> Vec<String> {
        match self.tab {
            0 => theme::names(),
            1 => wallpaper::NAMES.iter().map(|s| s.to_string()).collect(),
            BAR => self.widgets.iter().map(|w| w.name.clone()).collect(),
            _ => vec![],
        }
    }

    fn total(&self) -> usize {
        self.choices().len() + rows(self.tab).len()
    }

    fn change(&mut self, by: i32, cx: &mut Cx) {
        if let Some(w) = self.widget() {
            let c = Cmd::Widget(w.name.clone(), !cx.config.widgets.contains(&w.name));
            self.follow = Some(w.name.clone());
            return cx.cmd(c);
        }
        let ch = self.choices();
        if let Some(n) = ch.get(self.list.sel) {
            return cx.cmd(if self.tab == 0 { Cmd::Theme(n.to_string()) } else { Cmd::Wallpaper(n.to_string()) });
        }
        let rows = rows(self.tab);
        let Some(r) = rows.get(self.list.sel - ch.len()) else { return };
        let cur = value(cx.config, r.key);
        let v = match &r.kind {
            Kind::Do(c) => return cx.cmd(c.clone()),
            Kind::Flag => (cur != "true").to_string(),
            Kind::Pick(o) => {
                let i = o.iter().position(|x| *x == cur).unwrap_or(0) as i32;
                o[(i + by).rem_euclid(o.len() as i32) as usize].clone()
            }
            Kind::Num(lo, hi, st) => {
                let v = cur.parse::<i64>().unwrap_or(0) + by as i64 * *st as i64;
                v.clamp(*lo as i64, *hi as i64).to_string()
            }
        };
        if v != cur {
            cx.cmd(Cmd::Set(r.key.into(), v));
        }
    }

    fn select(&mut self, i: usize, cx: &mut Cx) {
        self.list.sel = i.min(self.total().saturating_sub(1));
        // Moving through themes and scenes tries them on.
        if self.tab != BAR && self.list.sel < self.choices().len() {
            self.change(0, cx);
        }
    }

    fn switch(&mut self, by: i32) {
        self.tab = (self.tab as i32 + by).rem_euclid(TABS.len() as i32) as usize;
        (self.list, self.fresh) = (List::default(), true);
    }
}

impl App for Settings {
    fn title(&self) -> String {
        "Settings".into()
    }
    fn icon(&self) -> &'static str {
        "╧╤"
    }
    fn size(&self) -> (i32, i32) {
        (82, 24)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        b.fill(Rect::new(0, 0, b.w, 1), th.surface);
        self.tab_x.clear();
        self.width = b.w;
        let mut x = 1;
        for (i, t) in TABS.iter().enumerate() {
            let on = i == self.tab;
            let st = if on { Style::fg(th.on(th.accent)).on(th.accent).bold() } else { Style::fg(th.muted) };
            let e = b.text(x, 0, &format!(" {t} "), st);
            self.tab_x.push((x, e));
            x = e + 1;
        }
        self.sync(cx.config);
        let (choices, rows) = (self.choices(), rows(self.tab));
        let body = b.h - 3;
        self.first = 2;
        // Fold themes and scenes into the same list as plain rows.
        let vh = body - 1;
        if std::mem::take(&mut self.fresh) && self.tab != BAR {
            let cur = if self.tab == 0 { &cx.config.theme } else { &cx.config.wallpaper };
            self.list.sel = choices.iter().position(|c| c == cur).unwrap_or(0);
        }
        self.list.fit(choices.len() + rows.len(), vh);
        let lw = if choices.is_empty() { b.w } else { (b.w / 2).min(44) };
        for i in self.list.top..(choices.len() + rows.len()).min(self.list.top + vh.max(0) as usize) {
            let y = self.first + (i - self.list.top) as i32;
            let sel = i == self.list.sel;
            if sel {
                b.tint(Rect::new(1, y, lw - 2, 1), th.sel);
            }
            if let Some(n) = choices.get(i) {
                let cur = match self.tab {
                    0 => cx.config.theme == *n,
                    BAR => cx.config.widgets.contains(n),
                    _ => cx.config.wallpaper == *n,
                };
                b.text(2, y, if cur { "●" } else { "○" }, Style::fg(if cur { th.accent } else { th.border }));
                let e = b.text(4, y, n, Style::fg(th.text));
                if self.tab == BAR && cx.config.widgets.contains(n) {
                    let s = widget::state(n).map(|s| widget::pieces(&s.line, lw - 5 - e, th)).unwrap_or_default();
                    let mut x = lw - 3 - s.iter().map(|p| text_width(&p.0)).sum::<i32>();
                    for (t, st) in s {
                        x = b.text(x, y, &t, st);
                    }
                }
                if self.tab == 0 {
                    let t = theme::get(n);
                    for (k, c) in [t.bg, t.accent, t.accent2, t.good, t.warn, t.bad].into_iter().enumerate() {
                        b.text(lw - 16 + k as i32 * 2, y, "██", Style::fg(c));
                    }
                }
                continue;
            }
            let r = &rows[i - choices.len()];
            let v = value(cx.config, r.key);
            b.text(2, y, r.label, Style::fg(th.text));
            let right = lw - 3;
            match &r.kind {
                Kind::Flag => {
                    let on = v == "true";
                    let s = if on { "[ ■]" } else { "[■ ]" };
                    b.text_right(right, y, s, Style::fg(if on { th.good } else { th.muted }).bold());
                }
                Kind::Do(_) => {
                    b.text_right(right, y, "›", Style::fg(th.accent).bold());
                }
                Kind::Pick(_) | Kind::Num(..) => {
                    let v = match (r.key, v.as_str()) {
                        ("screensaver_after" | "lock_after" | "notify_after", "0") => "never".into(),
                        ("screensaver_after" | "lock_after", m) => format!("{m} min"),
                        ("notify_after", s) => format!("{s} s"),
                        ("glass", m) => format!("{m}%"),
                        _ => v,
                    };
                    b.text_right(right, y, &format!("‹ {v} ›"), Style::fg(th.accent));
                }
            }
        }
        b.scrollbar(lw - 1, self.first, vh, self.list.top, vh.max(0) as usize, choices.len() + rows.len(), th.bg, th.border);
        if self.tab == BAR {
            if let Some(w) = self.widget().filter(|_| b.w - lw > 20) {
                let (x, m) = (lw + 1, b.w - lw - 3);
                let on = cx.config.widgets.contains(&w.name);
                let (state, st) = match widget::state(&w.name).filter(|_| on) {
                    None => ("Not in the bar".to_string(), Style::fg(th.muted)),
                    Some(widget::State { error: Some(e), .. }) => (e, Style::fg(th.warn)),
                    Some(s) if s.line.trim().is_empty() => ("In the bar, with nothing to show right now".into(), Style::fg(th.muted)),
                    Some(_) => ("In the bar".into(), Style::fg(th.good)),
                };
                let mut y = self.first;
                for (s, st) in [(w.name.as_str(), Style::fg(th.accent).bold()), (&w.about, Style::fg(th.text)), ("", st), (&state, st), ("", st), (if w.native { "Anywhere: tui ctl music play, next or prev. These work as key bindings too" } else { w.command.trim() }, Style::fg(th.muted))] {
                    if s.is_empty() {
                        y += 1;
                    }
                    for l in s.lines().flat_map(|l| super::help::wrap(l, m)) {
                        if y < self.first + body - 1 {
                            b.text_max(x, y, m, &l, st);
                        }
                        y += 1;
                    }
                }
            }
        } else if !choices.is_empty() && b.w - lw > 12 {
            let r = Rect::new(lw, 2, b.w - lw - 2, body - 2);
            let mut p = Buffer::new(r.w - 2, r.h - 2);
            self.preview.render(&cx.config.wallpaper, &mut p, (cx.t % 7200.0) as f32, th, 0.0);
            // A miniature window shows how the theme sits on the scene.
            if self.tab == 0 && p.w > 22 && p.h > 7 {
                let w = Rect::new(p.w / 2 - 10, p.h / 2 - 2, 21, 5);
                p.fade(Rect::new(w.x + 1, w.y + 1, w.w, w.h), th.shade(), 0.5);
                p.fill(w, th.bg);
                p.frame(w, &border_style(&cx.config.border), Style::fg(th.accent));
                p.text(w.x + 2, w.y, " hello ", Style::fg(th.text).bold());
                let e = p.text(w.x + 2, w.y + 1, "$ ", Style::fg(th.accent2));
                p.text(e, w.y + 1, "ls", Style::fg(th.text));
                let e = p.text(w.x + 2, w.y + 2, "src ", Style::fg(th.ansi[4]).bold());
                let e = p.text(e, w.y + 2, "run.sh ", Style::fg(th.good));
                p.text(e, w.y + 2, "err", Style::fg(th.bad));
                p.text(w.x + 2, w.y + 3, "$ _", Style::fg(th.accent2));
            }
            for y in 0..p.h {
                for x in 0..p.w {
                    if let (Some(s), Some(d)) = (p.get(x, y), b.get_mut(r.x + 1 + x, r.y + 1 + y)) {
                        *d = *s;
                    }
                }
            }
            b.frame(r, &border_style(&cx.config.border), Style::fg(th.border));
        }
        if self.tab == UPDATES {
            // What this copy is, and what a newer one brings.
            let mut y = self.first + rows.len() as i32 + 1;
            b.text_max(2, y, b.w - 4, &format!("This is TUI {}.", update::VERSION), Style::fg(th.text));
            y += 1;
            if !update::managed() {
                b.text_max(2, y, b.w - 4, "It was not put here by the TUI installer, so it cannot replace itself.", Style::fg(th.muted));
            } else if let Some(r) = update::known() {
                b.text_max(2, y, b.w - 4, &format!("TUI {} is out:", r.version), Style::fg(th.accent).bold());
                for l in r.notes.lines().take((b.h - 4 - y).max(0) as usize) {
                    y += 1;
                    b.text_max(2, y, b.w - 4, l, Style::fg(th.muted));
                }
            }
        }
        let help = match choices.get(self.list.sel) {
            Some(n) if self.tab == 0 && theme::is_user(n) => "One of yours".to_string(),
            Some(_) if self.tab == 0 => "Colours for everything, terminals included".to_string(),
            Some(_) if self.tab == BAR => match self.widget() {
                Some(w) if w.native => "Comes with TUI, and works with any player, browsers included".into(),
                Some(w) if w.own => format!("Yours, in {}", crate::cmd::tilde(&widget::file(&w.name))),
                _ => "Comes with TUI. E makes a copy you can change".into(),
            },
            Some(n) => wallpaper::describe(n).to_string(),
            None => rows.get(self.list.sel.saturating_sub(choices.len())).map(|r| r.help.to_string()).unwrap_or_default(),
        };
        b.text_max(2, b.h - 2, b.w - 4, &help, Style::fg(th.muted).italic());
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        let mut h = vec![("↑↓", "choose"), ("←→", "change"), ("Tab", "next page"), ("E", "edit config.toml")];
        if self.tab == 0 {
            h.insert(1, ("N", "make your own"));
        }
        if self.tab == BAR && self.widget().is_some() {
            h = vec![("Enter", "on or off"), ("[ ]", "move"), ("E", "edit"), ("N", "make your own"), ("Tab", "next page")];
            if self.widget().is_some_and(|w| w.native) {
                h.remove(2);
            }
            if self.widget().is_some_and(|w| w.own) {
                h.insert(3, ("X", "delete"));
            }
        }
        hints(b, 1, y, b.w - 2, &h, th);
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        self.sync(cx.config);
        let n = self.total();
        if let Some(w) = self.widget().cloned() {
            let by = match k.code {
                KeyCode::Char('[') => -1,
                KeyCode::Char(']') => 1,
                KeyCode::Char('e') if w.native => return cx.toast("Nothing to edit", "This widget is part of TUI"),
                KeyCode::Char('e') => return cx.cmd(Cmd::WidgetEdit(w.name)),
                KeyCode::Char('r') => return cx.cmd(Cmd::WidgetRefresh(w.name)),
                KeyCode::Char('x') | KeyCode::Delete if w.own => {
                    return cx.cmd(Cmd::Ask(format!("Delete the widget {}? This cannot be undone.", w.name), Box::new(Cmd::WidgetDrop(w.name))));
                }
                KeyCode::Char('x') | KeyCode::Delete => return cx.toast("Nothing to delete", "This widget comes with TUI"),
                _ => 0,
            };
            if by != 0 {
                self.follow = Some(w.name.clone());
                return cx.cmd(Cmd::WidgetMove(w.name, by));
            }
        }
        match k.code {
            KeyCode::Tab => self.switch(1),
            KeyCode::BackTab => self.switch(-1),
            KeyCode::Left if self.list.sel < self.choices().len() => self.switch(-1),
            KeyCode::Right if self.list.sel < self.choices().len() => self.switch(1),
            KeyCode::Left => self.change(-1, cx),
            KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ') => self.change(1, cx),
            KeyCode::Char('n') if self.tab == BAR => cx.cmd(Cmd::WidgetNew),
            KeyCode::Char('n') if self.tab == 0 => cx.cmd(Cmd::App("themes".into())),
            KeyCode::Char('e') => cx.cmd(Cmd::Edit(crate::config::path())),
            KeyCode::Esc => *cx.close = true,
            _ => {
                let mut l = self.list;
                if l.key(&k, n, 8) {
                    self.select(l.sel, cx);
                }
            }
        }
    }

    fn mouse(&mut self, m: Mouse, cx: &mut Cx) {
        self.sync(cx.config);
        match m.kind {
            MouseEventKind::ScrollUp => self.list.step(-1, self.total()),
            MouseEventKind::ScrollDown => self.list.step(1, self.total()),
            MouseEventKind::Down(MouseButton::Left) if m.y == 0 => {
                if let Some(i) = self.tab_x.iter().position(|(a, z)| m.x >= *a && m.x < *z) {
                    self.tab = i;
                    (self.list, self.fresh) = (List::default(), true);
                }
            }
            MouseEventKind::Down(MouseButton::Left) if m.y >= self.first => {
                let i = self.list.top + (m.y - self.first) as usize;
                let lw = if self.choices().is_empty() { self.width } else { (self.width / 2).min(44) };
                if i < self.total() && m.x < lw {
                    self.list.sel = i;
                    // The left arrow of a value steps back, anywhere else forward.
                    let back = m.x > lw / 2 && m.x < lw - 8 && i >= self.choices().len();
                    self.change(if back { -1 } else { 1 }, cx);
                }
            }
            _ => {}
        }
    }

    fn poll(&mut self, _: &mut Cx) -> bool {
        self.tab == BAR
    }

    fn fps(&self) -> u32 {
        if self.tab < 2 { 10 } else { 0 }
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("settings", None))
    }
}
