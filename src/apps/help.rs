//! Welcome page, live list of shortcuts, and a short guide.

use super::{App, Cx, Mouse};
use crate::cmd::{Cmd, Dir};
use crate::config::Config;
use crate::gfx::*;
use crate::keys::{Chord, SUPER};
use crate::ui::hints;
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};

const TABS: [&str; 3] = ["Welcome", "Shortcuts", "Guide"];

pub const LOGO: [&str; 5] = [
    "████████╗ ██╗   ██╗ ██╗",
    "╚══██╔══╝ ██║   ██║ ██║",
    "   ██║    ██║   ██║ ██║",
    "   ██║    ╚██████╔╝ ██║",
    "   ╚═╝     ╚═════╝  ╚═╝",
];

const GUIDE: &[(&str, &str)] = &[
    ("Finding things", "Press Ctrl+Space and type. It finds apps, open windows, settings, themes and programs on your PATH, does sums, and runs any command you finish with Enter."),
    ("Windows", "Drag a title bar to move, an edge or corner to resize. Drag to the left or right edge of the screen to fill half, to the top to fill it all. Double-click a title to maximise. Hold Alt and drag anywhere inside a window to move it."),
    ("Without a mouse", "Alt+W starts window mode: arrows move the window, Shift+arrows resize, H J K L snap to a side, Enter finishes. It works everywhere, the bare console included."),
    ("Tiling", "Alt+T arranges the windows on this workspace side by side, with the first one largest. Press it again to float them."),
    ("Copy and paste", "Select text in a terminal to copy it, then paste with Alt+V or the middle button. Hold Shift to select when a program has taken over the mouse. Alt+Shift+V lists what you copied before. It is kept in memory only, and forgotten when you log out."),
    ("A terminal on call", "Alt+D slides a terminal down over whatever you are doing, on any workspace, and Alt+D sends it away again. What runs in it carries on. Drag its lower edge to change its height."),
    ("Pictures and recordings", "Alt+Shift+S stops the screen so you can drag over part of it, then copy the text or save a picture. R there records the screen instead, and tui play shows a recording."),
    ("Long commands", "When a command has run for a while and you are looking at something else, TUI says when it is done. Click the message to go there."),
    ("Timers", "Press Ctrl+Space and type timer 10m tea. It counts down in the bar, and TUI tells you when it is done. Click it there to stop it."),
    ("Games", "The Games app has everything Steam has installed, other games on this computer, and ones made of text, which play in a window here. The rest open windows of their own, outside TUI. On the bare console they need gamescope. While one runs the scene holds still, and the screensaver stays away."),
    ("Leave it running", "Start with tui attach and you can close the terminal, or lose the connection, with everything still running. The same command brings it back, from any computer that can log in to this one. Alt+Shift+D leaves on purpose."),
    ("Keys a program needs", "Alt+\\ hands every key to the program in front, except Alt+\\ itself. Useful for Emacs or a nested session."),
    ("Next time", "TUI remembers what is open. Next time the windows are back in place, with terminals in the folders they were in. Settings, Session turns this off."),
    ("Your own theme", "Open the theme maker from Ctrl+Space and move the sliders. The whole desktop follows. Each theme is a small file in ~/.config/tui/themes that you can edit or share."),
    ("The bar", "Settings, Bar has widgets for the bar: buttons for your music, the weather, free space and more. A widget is a small file that runs a command and shows what it prints, so you can make your own."),
    ("Updating", "Run tui update, or find \"update\" with Ctrl+Space. Afterwards it can restart with your windows in place."),
    ("Your own apps", "Add [[apps]] entries to ~/.config/tui/config.toml and they join the launcher. Settings has a shortcut to that file."),
    ("Scripting", "Any program inside the desktop can drive it: tui ctl notify \"Done\", tui ctl workspace 2, tui ctl theme nord."),
];

pub struct Help {
    tab: usize,
    scroll: i32,
    max: i32,
    tab_x: Vec<(i32, i32)>,
}

impl Help {
    pub fn new(tab: usize) -> Help {
        Help { tab, scroll: 0, max: 0, tab_x: vec![] }
    }
}

fn describe(c: &Cmd) -> Option<(&'static str, String)> {
    let d = |d: &Dir| match d {
        Dir::Left => "left",
        Dir::Right => "right",
        Dir::Up => "up",
        Dir::Down => "down",
    };
    let s = |x: &str| x.to_string();
    Some(match c {
        Cmd::Launcher => ("Essentials", s("Find anything")),
        Cmd::App(a) if a == "terminal" => ("Essentials", s("New terminal")),
        Cmd::App(a) if a == "keys" => ("Essentials", s("This list")),
        Cmd::App(a) => ("Essentials", format!("Open {a}")),
        Cmd::Dropdown => ("Essentials", s("Drop-down terminal")),
        Cmd::Clipboard => ("Essentials", s("What you copied before")),
        Cmd::Capture => ("Essentials", s("Copy or save the screen")),
        Cmd::Record => ("Session", s("Record the screen, or stop")),
        Cmd::Detach => ("Session", s("Leave it running and go")),
        Cmd::Close => ("Essentials", s("Close window")),
        Cmd::Paste => ("Essentials", s("Paste")),
        Cmd::Next => ("Windows", s("Next window")),
        Cmd::Prev => ("Windows", s("Previous window")),
        Cmd::Focus(x) => ("Windows", format!("Focus {}", d(x))),
        Cmd::Move(x) => ("Windows", format!("Move or snap {}", d(x))),
        Cmd::Resize(x) => ("Windows", format!("Resize {}", d(x))),
        Cmd::WindowMode => ("Windows", s("Move and resize by keyboard")),
        Cmd::Maximize => ("Windows", s("Maximise")),
        Cmd::Minimize => ("Windows", s("Minimise")),
        Cmd::Fullscreen => ("Windows", s("Full screen")),
        Cmd::Tile => ("Windows", s("Tile this workspace")),
        Cmd::Overview => ("Desktop", s("See all windows")),
        Cmd::ShowDesktop => ("Desktop", s("Show desktop")),
        Cmd::Workspace(n) => ("Desktop", format!("Workspace {}", n + 1)),
        Cmd::WorkspaceRel(n) => ("Desktop", s(if *n > 0 { "Next workspace" } else { "Previous workspace" })),
        Cmd::Send(n) => ("Desktop", format!("Send window to {}", n + 1)),
        Cmd::Lock => ("Session", s("Lock")),
        Cmd::PowerMenu => ("Session", s("Log out, restart, shut down")),
        Cmd::Passthrough => ("Session", s("Send all keys to the program")),
        Cmd::Restart => ("Session", s("Restart TUI")),
        Cmd::Update => ("Session", s("Update TUI")),
        Cmd::Music(m) => ("Yours", s(match m.as_str() { "next" => "Next song", "prev" => "Previous song", _ => "Play or pause" })),
        Cmd::Widget(n, on) => ("Yours", format!("Widget {n} {}", if *on { "on" } else { "off" })),
        Cmd::Run(r) => ("Yours", format!("Run {r}")),
        Cmd::Exec(r) => ("Yours", format!("Start {r}")),
        Cmd::Game(g) => ("Yours", format!("Play {g}")),
        Cmd::Timer(Some((s, w))) => ("Yours", format!("Timer, {}{}{w}", crate::ui::clock(*s), if w.is_empty() { "" } else { " " })),
        Cmd::Timer(None) => ("Yours", s("Stop timers")),
        Cmd::Theme(t) => ("Yours", format!("Theme {t}")),
        Cmd::Wallpaper(t) => ("Yours", format!("Wallpaper {t}")),
        c => ("Yours", format!("{c:?}")),
    })
}

/// Shortcuts grouped for display, read from the live bindings.
fn shortcuts(cfg: &Config) -> Vec<(&'static str, Vec<(String, String)>)> {
    let mut all: Vec<(&'static str, String, Chord)> = cfg.keys.iter().filter(|(k, _)| !k.mods.contains(SUPER)).filter_map(|(k, c)| describe(c).map(|(g, d)| (g, d, *k))).collect();
    all.sort_by_key(|(_, d, k)| (d.clone(), !k.label().starts_with("Ctrl"), k.label().len(), k.label()));
    ["Essentials", "Windows", "Desktop", "Session", "Yours"]
        .into_iter()
        .map(|g| {
            let mut v: Vec<(String, String)> = vec![];
            let digits = |d: &str| d.strip_prefix("Workspace ").or_else(|| d.strip_prefix("Send window to ")).and_then(|n| n.parse::<usize>().ok());
            for (_, d, k) in all.iter().filter(|x| x.0 == g) {
                // Nine numbered bindings read better as one line.
                match digits(d) {
                    Some(1) if k.label().ends_with('1') => v.push((format!("{}…9", k.label()), d.replace('1', "1 to 9"))),
                    Some(_) if k.label().chars().last().is_some_and(|c| c.is_ascii_digit()) => {}
                    _ => match v.iter_mut().find(|x| x.1 == *d) {
                        Some(x) => x.0 = format!("{}, {}", x.0, k.label()),
                        None => v.push((k.label(), d.clone())),
                    },
                }
            }
            (g, v)
        })
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

pub fn wrap(s: &str, w: i32) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in s.split(' ') {
        let l = out.last_mut().unwrap();
        if !l.is_empty() && text_width(l) + 1 + text_width(word) > w {
            out.push(word.into());
        } else {
            if !l.is_empty() {
                l.push(' ');
            }
            l.push_str(word);
        }
    }
    out
}

impl App for Help {
    fn title(&self) -> String {
        "Help".into()
    }
    fn icon(&self) -> &'static str {
        " ?"
    }
    fn size(&self) -> (i32, i32) {
        (76, 24)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        let bind = |c: Cmd| {
            let mut v: Vec<String> = cx.config.keys.iter().filter(|(k, x)| **x == c && !k.mods.contains(SUPER)).map(|(k, _)| k.label()).collect();
            v.sort_by_key(|s| (!s.starts_with("Ctrl"), s.len()));
            v.into_iter().next().unwrap_or_else(|| "unbound".into())
        };
        let y0 = 2 - self.scroll;
        let mut y = y0;
        match self.tab {
            0 => {
                let w = text_width(LOGO[0]);
                let x = ((b.w - w) / 2).max(1);
                for (j, l) in LOGO.iter().enumerate() {
                    for (i, c) in l.chars().enumerate() {
                        if c != ' ' {
                            // A band of light passes over the letters now and then.
                            let p = (cx.t * 30.0 % 160.0) as f32 - i as f32 - j as f32 * 2.0;
                            let base = th.accent.mix(th.accent2, i as f32 / w as f32);
                            let glow = (1.0 - (p.abs() / 5.0)).max(0.0) * 0.7;
                            let c2 = if c == '█' { base } else { base.mix(th.bg, 0.55) };
                            b.put(x + i as i32, y + j as i32, c, Style::fg(c2.mix(th.text, glow)));
                        }
                    }
                }
                y += 7;
                let r = Rect::new(0, 0, b.w, b.h);
                b.text_center(r, y, "Welcome. Three keys will get you everywhere.", Style::fg(th.text));
                y += 2;
                let kx = (b.w / 2 - 24).max(2);
                for (k, d) in [
                    (bind(Cmd::Launcher), "find apps, windows, settings, anything"),
                    (bind(Cmd::App("terminal".into())), "open a terminal"),
                    (bind(Cmd::App("keys".into())), "see every shortcut"),
                ] {
                    let e = b.text_right(kx + 13, y, &format!(" {k} "), Style::fg(th.on(th.accent)).on(th.accent).bold());
                    let _ = e;
                    b.text_max(kx + 15, y, b.w - kx - 17, d, Style::fg(th.text));
                    y += 2;
                }
                y += 1;
                for l in wrap("The mouse works too: drag windows by their title, right-click for menus, and scroll over the volume to change it.", (b.w - 8).min(58)) {
                    b.text_center(r, y, &l, Style::fg(th.muted));
                    y += 1;
                }
            }
            1 => {
                let groups = shortcuts(cx.config);
                let two = b.w >= 70;
                let cw = if two { (b.w - 4) / 2 } else { b.w - 4 };
                let mut col = [y, y];
                for (g, v) in groups {
                    let c = (two && col[1] < col[0]) as usize;
                    let x = 2 + c as i32 * cw;
                    let y = &mut col[c];
                    b.text(x, *y, g, Style::fg(th.accent2).bold());
                    *y += 1;
                    for (k, d) in v {
                        // Description first; long alternatives give way to it.
                        let e = b.text_max(x, *y, cw - 3, &d, Style::fg(th.text));
                        let room = x + cw - 2 - e - 1;
                        let k = if text_width(&k) > room { k.split(", ").next().unwrap_or("").to_string() } else { k };
                        b.text_right(x + cw - 2, *y, &ellipsize(&k, room), Style::fg(th.accent));
                        *y += 1;
                    }
                    *y += 1;
                }
                y = col[0].max(col[1]);
            }
            _ => {
                for (t, s) in GUIDE {
                    b.text(3, y, t, Style::fg(th.accent).bold());
                    y += 1;
                    for l in wrap(s, (b.w - 6).min(84)) {
                        b.text(3, y, &l, Style::fg(th.text));
                        y += 1;
                    }
                    y += 1;
                }
            }
        }
        self.max = (y - y0 + 2 - (b.h - 1)).max(0);
        self.scroll = self.scroll.min(self.max);
        // Chrome goes on last so scrolled text passes beneath it.
        b.fill(Rect::new(0, 0, b.w, 1), th.surface);
        self.tab_x.clear();
        let mut x = 1;
        for (i, t) in TABS.iter().enumerate() {
            let on = i == self.tab;
            let e = b.text(x, 0, &format!(" {t} "), if on { Style::fg(th.on(th.accent)).on(th.accent).bold() } else { Style::fg(th.muted) });
            self.tab_x.push((x, e));
            x = e + 1;
        }
        b.scrollbar(b.w - 1, 1, b.h - 2, self.scroll as usize, (b.h - 2).max(0) as usize, (self.max + b.h - 2).max(0) as usize, th.bg, th.border);
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        hints(b, 1, y, b.w - 2, &[("←→", "page"), ("↑↓", "scroll"), ("Esc", "close")], th);
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        let mut tab = |by: usize| {
            self.tab = (self.tab + by) % TABS.len();
            self.scroll = 0;
        };
        match k.code {
            KeyCode::Right | KeyCode::Tab => tab(1),
            KeyCode::Left | KeyCode::BackTab => tab(TABS.len() - 1),
            KeyCode::Up => self.scroll = (self.scroll - 1).max(0),
            KeyCode::Down => self.scroll = (self.scroll + 1).min(self.max),
            KeyCode::PageUp => self.scroll = (self.scroll - 10).max(0),
            KeyCode::PageDown | KeyCode::Char(' ') => self.scroll = (self.scroll + 10).min(self.max),
            KeyCode::Esc | KeyCode::Char('q') => *cx.close = true,
            _ => {}
        }
    }

    fn mouse(&mut self, m: Mouse, _cx: &mut Cx) {
        match m.kind {
            MouseEventKind::ScrollUp => self.scroll = (self.scroll - 3).max(0),
            MouseEventKind::ScrollDown => self.scroll = (self.scroll + 3).min(self.max),
            MouseEventKind::Down(MouseButton::Left) if m.y == 0 => {
                if let Some(i) = self.tab_x.iter().position(|(a, z)| m.x >= *a && m.x < *z) {
                    self.tab = i;
                    self.scroll = 0;
                }
            }
            _ => {}
        }
    }

    fn fps(&self) -> u32 {
        if self.tab == 0 { 15 } else { 0 }
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("help", None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcuts_all_have_names() {
        let g = shortcuts(&Config::default());
        assert!(!g.iter().any(|(n, _)| *n == "Yours"), "{:?}", g.last());
        let desk = &g.iter().find(|(n, _)| *n == "Desktop").unwrap().1;
        assert!(desk.iter().any(|(k, _)| k == "Alt+1…9"), "{desk:?}");
    }
}
