//! The launcher: one box that finds apps, windows, settings, programs, files,
//! and answers sums.

use crate::apps::{BUILTIN, calculator};
use crate::cmd::{Cmd, expand, tilde};
use crate::config::Config;
use crate::games::{self, Start};
use crate::gfx::*;
use crate::theme::Theme;
use crate::ui::{Input, List, fuzzy, hints};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Item {
    pub icon: String,
    pub name: String,
    pub desc: String,
    pub kind: &'static str,
    pub cmd: Cmd,
    /// Extra words to match on.
    pub alias: String,
    pub weight: i32,
}

impl Item {
    fn new(icon: &str, name: &str, desc: &str, kind: &'static str, cmd: Cmd) -> Item {
        Item { icon: icon.into(), name: name.into(), desc: desc.into(), kind, cmd, alias: String::new(), weight: 0 }
    }
    fn weigh(mut self, w: i32) -> Item {
        self.weight = w;
        self
    }
    fn alias(mut self, a: &str) -> Item {
        self.alias = a.into();
        self
    }
}

/// What was found on this machine: desktop entries and names on PATH.
#[derive(Default)]
pub struct Installed {
    pub apps: Vec<Item>,
    pub bins: Vec<String>,
}

/// Files and folders under `root`, nearest first. Hidden and generated folders are left
/// out, and the walk is bounded so that a huge home stays quick to search.
pub fn index(root: &Path) -> Vec<PathBuf> {
    const SKIP: [&str; 5] = ["node_modules", "target", "__pycache__", "venv", "vendor"];
    let (mut out, mut dirs) = (vec![], vec![root.to_path_buf()]);
    for _ in 0..7 {
        for d in std::mem::take(&mut dirs) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') || SKIP.contains(&&*name) {
                    continue;
                }
                // `file_type` does not follow links, so loops cannot happen.
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    dirs.push(e.path());
                }
                out.push(e.path());
                if out.len() >= 40_000 {
                    return out;
                }
            }
        }
    }
    out
}

fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| crate::cmd::home().join(".local/share"));
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(home).chain(sys.split(':').map(PathBuf::from)).collect()
}

/// Drop `%f`-style placeholders from an Exec line.
fn clean_exec(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '%' {
            if it.next() == Some('%') {
                out.push('%');
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn desktop_entry(s: &str, gui: bool) -> Option<Item> {
    let mut m: HashMap<&str, &str> = HashMap::new();
    let mut on = false;
    for l in s.lines() {
        if l.starts_with('[') {
            on = l == "[Desktop Entry]";
        } else if let Some((k, v)) = l.split_once('=').filter(|_| on) {
            m.entry(k.trim()).or_insert(v.trim());
        }
    }
    let yes = |k: &str| m.get(k) == Some(&"true");
    if m.get("Type") != Some(&"Application") || yes("NoDisplay") || yes("Hidden") {
        return None;
    }
    let term = yes("Terminal");
    if !term && !gui {
        return None;
    }
    let (name, exec) = (m.get("Name")?, clean_exec(m.get("Exec")?));
    let cmd = if term { Cmd::Run(exec.clone()) } else { Cmd::Exec(exec.clone()) };
    let desc = m.get("Comment").or(m.get("GenericName")).copied().unwrap_or("");
    let bin = exec.split_whitespace().next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
    // Games go by way of the library, which knows more about them.
    let kind = if m.get("Categories").is_some_and(|c| c.split(';').any(|c| c == "Game")) { "game" } else { "app" };
    Some(Item::new(if term { ">_" } else { "::" }, name, desc, kind, cmd).alias(&format!("{bin} {}", m.get("Keywords").copied().unwrap_or(""))))
}

/// The system's menu.
fn entries(gui: bool) -> Vec<Item> {
    let (mut apps, mut seen) = (vec![], HashSet::new());
    for d in data_dirs() {
        for e in std::fs::read_dir(d.join("applications")).into_iter().flatten().flatten() {
            let p = e.path();
            // The first directory that has an entry wins, as the spec says.
            if p.extension().is_some_and(|e| e == "desktop") && seen.insert(e.file_name()) {
                apps.extend(std::fs::read_to_string(&p).ok().and_then(|s| desktop_entry(&s, gui)));
            }
        }
    }
    apps
}

/// Games in the system's menu, by name.
pub fn games() -> Vec<(String, Start)> {
    entries(true).into_iter().filter(|i| i.kind == "game").filter_map(|i| Some((i.name, match i.cmd {
        Cmd::Run(c) => Start::Text(c),
        Cmd::Exec(c) => Start::Window(c),
        _ => return None,
    }))).collect()
}

pub fn scan() -> Installed {
    let gui = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    let apps = entries(gui).into_iter().filter(|i| i.kind != "game").collect();
    let mut bins = HashSet::new();
    for d in std::env::var("PATH").unwrap_or_default().split(':') {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if let Ok(n) = e.file_name().into_string() {
                bins.insert(n);
            }
        }
    }
    let mut bins: Vec<String> = bins.into_iter().collect();
    bins.sort();
    Installed { apps, bins }
}

fn usage_path() -> PathBuf {
    crate::config::state_dir().join("launches")
}

pub fn load_usage() -> HashMap<String, u32> {
    std::fs::read_to_string(usage_path()).unwrap_or_default().lines().filter_map(|l| l.split_once('\t')).filter_map(|(n, k)| Some((k.to_string(), n.parse().ok()?))).collect()
}

fn save_usage(u: &HashMap<String, u32>) {
    let mut v: Vec<_> = u.iter().collect();
    v.sort_by_key(|(k, n)| (std::cmp::Reverse(**n), k.as_str()));
    let s: String = v.iter().take(200).map(|(k, n)| format!("{n}\t{k}\n")).collect();
    let _ = std::fs::create_dir_all(crate::config::state_dir());
    let _ = std::fs::write(usage_path(), s);
}

pub struct Launcher {
    pub input: Input,
    pub list: List,
    items: Vec<Item>,
    pub results: Vec<Item>,
    bins: Vec<String>,
    files: Arc<Vec<PathBuf>>,
    pub rect: Rect,
    pub opened: f64,
}

/// Everything that does not depend on what is typed.
fn catalogue(cfg: &Config, installed: &Installed, windows: Vec<(u32, String, String, usize)>) -> Vec<Item> {
    let mut v = vec![];
    for (id, icon, title, ws) in windows {
        v.push(Item::new(&icon, &title, &format!("Open on workspace {}", ws + 1), "window", Cmd::Activate(id)).weigh(25));
    }
    for a in BUILTIN {
        v.push(Item::new(a.icon, a.name, a.desc, "app", Cmd::App(a.id.into())).weigh(30));
    }
    for a in &cfg.apps {
        let cmd = if a.detached { Cmd::Exec(a.command.clone()) } else { Cmd::Run(a.command.clone()) };
        v.push(Item::new("**", &a.name, if a.description.is_empty() { &a.command } else { &a.description }, "app", cmd).alias(&a.command).weigh(30));
    }
    v.extend(installed.apps.iter().cloned());
    for g in games::all().into_iter().filter(|g| g.from != "TUI") {
        let mut d = match g.from {
            "app" => "A game".to_string(),
            "text" => "A game made of text".to_string(),
            f => format!("A game on {f}"),
        };
        if g.last > 0 {
            d += &format!(", played {}", games::ago(g.last));
        }
        // The ones from the system's menu are listed with everything else in it.
        v.push(Item::new("+:", &g.name, &d, if g.from == "app" { "app" } else { "game" }, Cmd::Game(g.name.clone())).alias("game play"));
    }
    let act = |n: &str, d: &str, c: Cmd| Item::new("->", n, d, "action", c).weigh(-10);
    v.extend([
        act("Tile windows", "Arrange this workspace, or stop", Cmd::Tile),
        act("Overview", "See every window at once", Cmd::Overview).alias("expose mission windows"),
        act("Show desktop", "Minimise everything, or bring it back", Cmd::ShowDesktop),
        act("Window mode", "Move and resize with the keyboard", Cmd::WindowMode),
        act("Full screen", "Give the front window the whole screen", Cmd::Fullscreen),
        act("Drop-down terminal", "Slide it down over everything, or back up", Cmd::Dropdown).alias("quake scratchpad"),
        act("Clipboard history", "What you copied before, to paste again", Cmd::Clipboard).alias("copy paste clips"),
        act("Screenshot", "Copy or save part of the screen", Cmd::Capture).alias("capture picture print image grab"),
        act("Record screen", "Start, or stop and save it", Cmd::Record).alias("video capture film cast"),
        act("Leave it running", "Go, and come back later with tui attach", Cmd::Detach).alias("detach disconnect background"),
        act("Lock", "Ask for your password to return", Cmd::Lock),
        act("Screensaver", "Watch something nice", Cmd::Screensaver),
        act("Power", "Log out, suspend, restart, shut down", Cmd::PowerMenu).alias("logout exit quit reboot shutdown poweroff suspend sleep"),
        act("Shortcuts", "Every key and what it does", Cmd::App("keys".into())).alias("keys keyboard bindings"),
        act("Update TUI", "Get the newest version", Cmd::Update).alias("upgrade version new"),
        act("Restart TUI", "Start again with the same windows", Cmd::Restart).alias("reboot reopen"),
        act("Reload settings", "Read config.toml again", Cmd::Reload).alias("config refresh"),
        act("Clear notifications", "Empty the list", Cmd::ClearNotifications),
        act("Timer, 5 minutes", "Or type timer 10m tea", Cmd::Timer(Some((300, String::new())))).alias("alarm countdown remind"),
        act("Timer, 25 minutes", "Or type timer 1h30m laundry", Cmd::Timer(Some((1500, String::new())))).alias("alarm countdown remind focus pomodoro"),
        act("Mute", "Silence the speakers, or not", Cmd::Volume("mute".into())).alias("volume sound audio"),
    ]);
    if installed.bins.binary_search(&"nmtui".to_string()).is_ok() {
        v.push(act("Networks", "Join Wi-Fi and edit connections", Cmd::Run("nmtui".into())).alias("wifi internet network nmtui"));
    }
    for t in crate::theme::names() {
        v.push(Item::new("%%", &format!("Theme {t}"), if crate::theme::is_user(&t) && cfg.theme != t { "One of yours" } else if cfg.theme == t { "In use" } else { "Change every colour" }, "theme", Cmd::Theme(t)).alias("colour color").weigh(-20));
    }
    v.extend([
        act("Play or pause", "Whatever is playing, or was last", Cmd::Music("play".into())).alias("music song stop"),
        act("Next song", "In whatever is playing", Cmd::Music("next".into())).alias("music skip track"),
        act("Previous song", "In whatever is playing", Cmd::Music("prev".into())).alias("music back track"),
    ]);
    v.push(act("Bar widgets", "Choose what the bar shows, or make your own", Cmd::App("widgets".into())).alias("panel applet"));
    for w in crate::widget::all() {
        let on = cfg.widgets.contains(&w.name);
        v.push(Item::new("..", &format!("Widget {}", w.name), if on { "Take it out of the bar" } else { &w.about }, "widget", Cmd::Widget(w.name.clone(), !on)).alias("bar").weigh(-20));
    }
    for w in crate::wallpaper::NAMES {
        v.push(Item::new("##", &format!("Wallpaper {w}"), crate::wallpaper::describe(w), "scene", Cmd::Wallpaper(w.to_string())).alias("background").weigh(-20));
    }
    v
}

impl Launcher {
    pub fn new(cfg: &Config, installed: &Installed, windows: Vec<(u32, String, String, usize)>, now: f64) -> Launcher {
        let usage = load_usage();
        let mut items = catalogue(cfg, installed, windows);
        for i in &mut items {
            i.weight += (usage.get(&i.name).copied().unwrap_or(0) as f32 * 6.0).min(60.0) as i32;
        }
        let mut l = Launcher { input: Input::default(), list: List::default(), items, results: vec![], bins: installed.bins.clone(), files: Arc::default(), rect: Rect::default(), opened: now };
        l.search();
        l
    }

    pub fn set_files(&mut self, f: Arc<Vec<PathBuf>>) {
        self.files = f;
        // Late results must not move a selection someone has already made.
        if !self.input.text.is_empty() && self.list.sel == 0 {
            self.search();
        }
    }

    pub fn search(&mut self) {
        let q = self.input.text.trim().to_string();
        self.list = List::default();
        if q.is_empty() {
            // Apps first, then what is open; actions can be found by typing.
            let mut v: Vec<Item> = self.items.iter().filter(|i| matches!(i.kind, "app" | "window")).cloned().collect();
            v.sort_by_key(|i| std::cmp::Reverse(i.weight));
            self.results = v;
            return;
        }
        let mut v: Vec<(i32, Item)> = vec![];
        for i in &self.items {
            let s = fuzzy(&q, &i.name).map(|s| s + i.weight);
            // Aliases and descriptions count only for literal hits.
            let lower = q.to_lowercase();
            let a = (i.alias.to_lowercase().split([' ', ';']).any(|w| w.starts_with(&lower))).then_some(110 + i.weight);
            let d = (q.len() > 2 && i.desc.to_lowercase().contains(&lower)).then_some(40 + i.weight);
            if let Some(s) = s.max(a).max(d) {
                v.push((s, i.clone()));
            }
        }
        if let Ok(r) = calculator::eval(&q, &HashMap::new())
            && q.chars().any(|c| "+-*/^%!(".contains(c)) {
                let r = calculator::format(r);
                v.push((9000, Item::new("+=", &r, "Enter copies the answer", "sum", Cmd::Copy(r.clone()))));
            }
        if q.starts_with("timer ")
            && let Ok(c @ Cmd::Timer(t)) = &Cmd::parse(&q) {
                let (name, what) = match t {
                    Some((s, w)) if !w.is_empty() => (format!("Timer for {w}"), format!("Tells you in {}", crate::ui::clock(*s))),
                    Some((s, _)) => ("Timer".to_string(), format!("Tells you in {}", crate::ui::clock(*s))),
                    None => ("Stop timers".to_string(), "All of them".to_string()),
                };
                v.push((9000, Item::new("->", &name, &what, "timer", c.clone())));
            }
        if q.starts_with(['/', '~', '.']) {
            v.extend(paths(&q).into_iter().enumerate().map(|(i, x)| (8000 - i as i32, x)));
        }
        if q.chars().count() >= 2 {
            let lower = q.to_lowercase();
            let mut hits: Vec<(i32, &PathBuf)> = vec![];
            for p in self.files.iter() {
                let Some(name) = p.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { continue };
                let Some(at) = name.find(&lower) else { continue };
                let stem = name.split('.').next() == Some(&*lower) || name == lower;
                let s = if stem { 95 } else if at == 0 { 72 } else { 45 };
                hits.push((s - 2 * p.components().count() as i32, p));
            }
            hits.sort_by_key(|x| std::cmp::Reverse(x.0));
            for (s, p) in hits.into_iter().take(8) {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                let place = p.parent().map(tilde).unwrap_or_default();
                v.push((s, Item::new(if p.is_dir() { "~/" } else { "≡/" }, &name, &place, "file", Cmd::OpenPath(p.clone()))));
            }
        }
        let (first, args) = q.split_once(' ').unwrap_or((&q, ""));
        if args.is_empty() {
            for b in self.bins.iter().filter(|b| b.starts_with(&q)).take(8) {
                let s = if *b == q { 170 } else { 60 - b.len() as i32 };
                v.push((s, Item::new(">_", b, "Run in a terminal", "program", Cmd::Run(b.clone()))));
            }
        }
        let known = !args.is_empty() && self.bins.binary_search(&first.to_string()).is_ok();
        v.push((if known { 500 } else { -9000 }, Item::new(">_", &format!("Run {q}"), "In a terminal window", "command", Cmd::Run(q.clone()))));
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        let mut seen = HashSet::new();
        self.results = v.into_iter().map(|x| x.1).filter(|i| seen.insert((i.name.clone(), i.kind, if i.kind == "file" { i.desc.clone() } else { String::new() }))).take(60).collect();
    }

    pub fn accept(&self) -> Option<Cmd> {
        let i = self.results.get(self.list.sel)?;
        if matches!(i.kind, "app" | "action" | "program" | "game") {
            let mut u = load_usage();
            *u.entry(i.name.clone()).or_default() += 1;
            save_usage(&u);
        }
        Some(i.cmd.clone())
    }

    /// Fill the box from the highlighted result.
    pub fn complete(&mut self) {
        if let Some(i) = self.results.get(self.list.sel) {
            let t = match &i.cmd {
                Cmd::OpenPath(p) => format!("{}{}", tilde(p), if p.is_dir() { "/" } else { "" }),
                Cmd::Run(c) if i.kind == "program" => format!("{c} "),
                _ => i.name.clone(),
            };
            self.input = Input::new(&t);
            self.search();
        }
    }

    /// Draw and return the cursor cell.
    pub fn draw(&mut self, b: &mut Buffer, th: &Theme, bd: &Border, t: f64) -> (i32, i32) {
        let full = Rect::new(0, 0, b.w, b.h).centered(68, 20);
        let r = Rect::new(full.x, (b.h / 2 - full.h / 2 - 1).max(0), full.w, full.h);
        let grow = ease_out(((t - self.opened) / 0.16) as f32);
        let h = ((r.h as f32 * (0.35 + 0.65 * grow)) as i32).clamp(4.min(r.h), r.h);
        let r = Rect::new(r.x, r.y, r.w, h);
        self.rect = r;
        b.fade(Rect::new(r.x + 2, r.y + 1, r.w, r.h), th.shade(), 0.5);
        b.fill(r, th.bg);
        b.frame(r, bd, Style::fg(th.accent));
        let x = b.text(r.x + 2, r.y + 1, "> ", Style::fg(th.accent).bold());
        let cur = self.input.draw(b, x, r.y + 1, r.w - 6, Style::fg(th.text).bold());
        if self.input.text.is_empty() {
            b.text_max(x + 1, r.y + 1, r.w - 8, "apps, windows, themes, commands, sums", Style::fg(th.muted));
        }
        b.hline(r.x + 1, r.y + 2, r.w - 2, bd.h, Style::fg(th.border));
        let rows = r.h - 5;
        self.list.fit(self.results.len(), rows);
        for (k, i) in self.results.iter().enumerate().skip(self.list.top).take(rows.max(0) as usize) {
            let y = r.y + 3 + (k - self.list.top) as i32;
            let sel = k == self.list.sel;
            if sel {
                b.tint(Rect::new(r.x + 1, y, r.w - 2, 1), th.sel);
                b.put(r.x + 1, y, '▌', Style::fg(th.accent));
            }
            b.text(r.x + 3, y, &i.icon, Style::fg(crate::icons::hue(&i.icon, th)).bold());
            let kx = b.text_right(r.right() - 3, y, i.kind, Style::fg(if sel { th.muted } else { th.border.mix(th.muted, 0.4) }));
            let e = b.text_max(r.x + 6, y, kx - r.x - 8, &i.name, Style::fg(th.text).bold());
            if kx - e > 6 {
                b.text_max(e + 2, y, kx - e - 4, &i.desc, Style::fg(th.muted));
            }
        }
        if r.h >= 5 {
            hints(b, r.x + 2, r.bottom() - 2, r.w - 4, &[("Enter", "open"), ("Tab", "complete"), ("↑↓", "choose"), ("Esc", "close")], th);
        }
        b.scrollbar(r.right() - 1, r.y + 3, rows, self.list.top, rows.max(0) as usize, self.results.len(), th.accent, th.text);
        (cur, r.y + 1)
    }
}

/// Entries that complete a typed path.
fn paths(q: &str) -> Vec<Item> {
    let p = expand(q);
    let (dir, stem) = if q.ends_with('/') || q == "~" { (p.clone(), String::new()) } else { (p.parent().map(PathBuf::from).unwrap_or_default(), p.file_name().unwrap_or_default().to_string_lossy().into_owned()) };
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n.to_lowercase().starts_with(&stem.to_lowercase()) && (!n.starts_with('.') || stem.starts_with('.'))
    }).map(|e| e.path()).collect();
    v.sort();
    v.truncate(30);
    if p.is_dir() && stem.is_empty() {
        v.insert(0, p);
    }
    v.into_iter().map(|p| {
        let d = p.is_dir();
        Item::new(if d { "~/" } else { "≡/" }, &tilde(&p), if d { "Folder" } else { "File" }, "path", Cmd::OpenPath(p))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(q: &str) -> Launcher {
        let inst = Installed { apps: vec![], bins: vec!["htop".into(), "ls".into()] };
        let mut l = Launcher::new(&Config::default(), &inst, vec![], 0.0);
        l.input = Input::new(q);
        l.search();
        l
    }

    #[test]
    fn finds_the_obvious_thing_first() {
        for (q, want) in [("term", Cmd::App("terminal".into())), ("mon", Cmd::App("monitor".into())), ("set", Cmd::App("settings".into())), ("nord", Cmd::Theme("nord".into())), ("htop", Cmd::Run("htop".into())), ("shutdown", Cmd::PowerMenu), ("2+2*3", Cmd::Copy("8".into())), ("ls -la /", Cmd::Run("ls -la /".into())), ("zzz qqq", Cmd::Run("zzz qqq".into()))] {
            assert_eq!(l(q).results[0].cmd, want, "{q}");
        }
        assert_eq!(l("timer 10m tea").results[0].cmd, Cmd::Timer(Some((600, "tea".into()))));
        assert!(l("/et").results.iter().any(|i| i.cmd == Cmd::OpenPath("/etc".into())));
    }

    #[test]
    fn finds_files_by_name() {
        let d = std::env::temp_dir().join(format!("tui-index-{}", std::process::id()));
        std::fs::create_dir_all(d.join("notes/.secret")).unwrap();
        std::fs::create_dir_all(d.join("node_modules")).unwrap();
        for f in ["notes/Groceries.md", "notes/.secret/groceries", "node_modules/groceries.js"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let mut x = l("groc");
        x.set_files(Arc::new(index(&d)));
        let found: Vec<_> = x.results.iter().filter(|i| i.kind == "file").map(|i| i.cmd.clone()).collect();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(found, [Cmd::OpenPath(d.join("notes/Groceries.md"))]);
    }

    #[test]
    fn desktop_entries() {
        let s = "[Desktop Entry]\nType=Application\nName=Vim\nExec=vim %F\nTerminal=true\n[Desktop Action x]\nName=Other\nExec=rm\n";
        let i = desktop_entry(s, false).unwrap();
        assert_eq!((i.name.as_str(), i.cmd), ("Vim", Cmd::Run("vim".into())));
        assert!(desktop_entry(&s.replace("Terminal=true", ""), false).is_none());
        assert_eq!(desktop_entry(&s.replace("Terminal=true", "Categories=Game;ArcadeGame;"), true).unwrap().kind, "game");
        assert!(desktop_entry(&s.to_string().replace("Terminal=true", "Terminal=true\nNoDisplay=true"), true).is_none());
    }
}
