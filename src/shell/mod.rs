//! The desktop session: state, event loop and command dispatch.

mod bar;
mod draw;
mod extras;
mod input;
pub mod launcher;
pub mod wm;

use crate::apps::terminal::{Spawn, Terminal};
use crate::apps::{self, App, Cx, Waker};
use crate::cmd::{Cmd, Dir, Power, home, tilde};
use crate::config::Config;
use crate::gfx::*;
use crate::keys::Chord;
use crate::render::Renderer;
use crate::session::{self, Session};
use crate::widget;
use crate::sys::{self, Sys};
use crate::theme::{self, Theme};
use crate::wallpaper::Wallpaper;
use crossterm::event::{Event, MouseButton};
use launcher::{Installed, Launcher};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use wm::{Mode, Window};

pub enum Msg {
    Input(Event),
    Wake,
    Ipc(Vec<String>, Sender<Result<String, String>>),
    Notify { title: String, body: String, urgent: bool },
    Unlock(bool),
    LockCheck(Option<&'static str>),
    Installed(Installed),
    Files(Vec<PathBuf>),
    /// The end of a job that ran elsewhere.
    Do(Cmd),
    Osd(String, u32),
    /// What Steam is running now, if anything.
    Playing(Option<u32>),
    /// A game started from here has ended.
    Played(String),
    ConMouse { dx: i32, dy: i32, buttons: u8, wheel: i32 },
    Quit,
}

/// Smallest time between frames while something moves.
const FRAME: f64 = 1.0 / 50.0;
const TOAST_LIFE: f64 = 5.0;

struct Toast {
    title: String,
    body: String,
    urgent: bool,
    /// What a click does.
    then: Option<Cmd>,
    at: f64,
    until: f64,
}

struct Note {
    title: String,
    body: String,
    urgent: bool,
    then: Option<Cmd>,
    when: String,
}

/// A closed window dissolving, or falling into the black hole behind it.
struct Ghost {
    buf: Buffer,
    r: Rect,
    ws: usize,
    at: f64,
    falls: bool,
}

impl Ghost {
    fn life(&self) -> f64 {
        if self.falls { 0.8 } else { wm::GLIDE }
    }
}

/// A game with a window of its own, while it runs.
struct Playing {
    name: String,
    /// Its number, when Steam runs it.
    steam: Option<u32>,
    since: f64,
}

struct Timer {
    ends: std::time::SystemTime,
    what: String,
}

struct Menu {
    items: Vec<(String, Cmd)>,
    r: Rect,
    sel: Option<usize>,
}

struct Confirm {
    text: String,
    yes: bool,
    then: Cmd,
    r: Rect,
}

struct LockState {
    input: String,
    checking: bool,
    /// Time of the last wrong password, for the shake.
    failed: Option<f64>,
    fails: u32,
}

enum Overlay {
    None,
    Launcher(Launcher),
    Menu(Menu),
    Confirm(Confirm),
    Power(usize, Rect),
    /// First one shown, and where the list was drawn.
    Inbox(usize, Rect),
    Clips(extras::Clips),
    Pick(extras::Pick),
    Overview,
}

enum Drag {
    /// Window, grab offset, whether it has moved, zone under the pointer.
    Move(u32, i32, i32, bool, Option<Mode>),
    /// Window, which edges follow the pointer (-1, 0, 1), start rect, start pointer.
    Resize(u32, (i32, i32), Rect, (i32, i32)),
    /// Pointer events belong to this window until release.
    Content(u32),
}

/// What a bar segment does when clicked.
#[derive(Clone, Debug)]
enum Hit {
    Cmd(Cmd),
    Task(u32),
    Volume,
    Inbox,
    Widget(String),
}

struct Click {
    x: i32,
    y: i32,
    at: f64,
    btn: MouseButton,
    n: u8,
}

pub struct Desktop {
    cfg: Config,
    th: Theme,
    border: Border,
    sys: Sys,
    tx: Sender<Msg>,
    wake: Waker,
    pending: Arc<AtomicBool>,
    rend: Renderer,
    screen: Buffer,
    wall: Buffer,
    wallpaper: Wallpaper,
    wall_at: f64,
    /// Measured cost of a frame on the wire, for slowing the wallpaper on slow links.
    slow: f64,
    start: Instant,
    windows: Vec<Window>,
    ghosts: Vec<Ghost>,
    focus: Option<u32>,
    next_id: u32,
    tick: u64,
    ws: usize,
    ws_from: f32,
    ws_at: f64,
    tiled: [bool; 9],
    ratio: [f32; 9],
    /// Windows hidden by "show desktop", to bring back.
    hidden: Vec<u32>,
    overlay: Overlay,
    toasts: Vec<Toast>,
    notes: VecDeque<Note>,
    unread: usize,
    osd: Option<(String, u32, f64)>,
    hits: Vec<(Rect, Hit)>,
    icon_hits: Vec<(Rect, usize)>,
    toast_hits: Vec<Rect>,
    drag: Option<Drag>,
    click: Option<Click>,
    pointer: (i32, i32),
    con_mouse: Option<(f32, f32, u8)>,
    clipboard: String,
    /// What was copied, newest first. Never written to disk.
    clips: VecDeque<extras::Clip>,
    /// When a recording started, and where it goes.
    recording: Option<(f64, PathBuf)>,
    playing: Option<Playing>,
    /// When Steam was last asked about.
    steam_at: f64,
    /// The one that ends first comes first.
    timers: Vec<Timer>,
    /// Time left on that one, as drawn.
    ticked: Option<u64>,
    /// Left running with nobody looking, and how much happened since.
    unseen: Option<usize>,
    passthrough: bool,
    window_mode: bool,
    installed: Installed,
    /// Everything in the home folder, for the launcher, and when it was last read.
    files: Arc<Vec<PathBuf>>,
    indexed: f64,
    last_input: f64,
    saver: bool,
    lock: Option<LockState>,
    dirty: bool,
    drawn: f64,
    minute: String,
    quit: bool,
    restart: bool,
    splash_until: f64,
    /// Set when this desktop is the one that remembers its windows.
    claim: Option<session::Claim>,
    saved: Session,
    saved_at: f64,
    /// Theme files as last read, and when they were last looked at.
    themes: ([Option<std::time::SystemTime>; 2], f64),
    widgets: Vec<(PathBuf, Option<std::time::SystemTime>)>,
    update_at: f64,
}

/// Returns whether to start again. `back` is set when that has just happened.
pub fn run(rend: Renderer, size: (i32, i32), rx: Receiver<Msg>, tx: Sender<Msg>, open: Vec<PathBuf>, back: bool) -> std::io::Result<bool> {
    let mut d = start(rend, size, tx, open, back);
    let r = d.main(rx);
    d.remember();
    widget::stop();
    r.map(|_| d.restart)
}

/// Bring up a session. `run` drives it here; the web build drives it from the page.
pub fn start(rend: Renderer, size: (i32, i32), tx: Sender<Msg>, open: Vec<PathBuf>, back: bool) -> Desktop {
    let (cfg, errs) = Config::load();
    let pending = Arc::new(AtomicBool::new(false));
    let wake: Waker = {
        let (tx, p) = (tx.clone(), pending.clone());
        Arc::new(move || {
            // One wake in the queue is enough, however busy the programs are.
            if !p.swap(true, Ordering::AcqRel) {
                let _ = tx.send(Msg::Wake);
            }
        })
    };
    let w = wake.clone();
    let sys = Sys::start(move || w());
    let th = theme::get(&cfg.theme);
    let mut d = Desktop {
        border: border_style(&cfg.border),
        th,
        sys,
        tx: tx.clone(),
        wake,
        pending,
        rend,
        screen: Buffer::new(size.0, size.1),
        wall: Buffer::new(size.0, size.1),
        wallpaper: Wallpaper::default(),
        wall_at: -1.0,
        slow: 0.0,
        start: Instant::now(),
        windows: vec![],
        ghosts: vec![],
        focus: None,
        next_id: 1,
        tick: 0,
        ws: 0,
        ws_from: 0.0,
        ws_at: -1.0,
        tiled: [cfg.tiling; 9],
        ratio: [0.55; 9],
        hidden: vec![],
        overlay: Overlay::None,
        toasts: vec![],
        notes: VecDeque::new(),
        unread: 0,
        osd: None,
        hits: vec![],
        icon_hits: vec![],
        toast_hits: vec![],
        drag: None,
        click: None,
        pointer: (-1, -1),
        con_mouse: None,
        clipboard: String::new(),
        clips: VecDeque::new(),
        recording: None,
        playing: None,
        steam_at: 0.0,
        timers: vec![],
        ticked: None,
        unseen: None,
        passthrough: false,
        window_mode: false,
        installed: Installed::default(),
        files: Arc::default(),
        indexed: -99.0,
        last_input: 0.0,
        saver: false,
        lock: None,
        dirty: true,
        drawn: -1.0,
        minute: String::new(),
        quit: false,
        restart: false,
        claim: if open.is_empty() { session::claim() } else { None },
        saved: Session::default(),
        saved_at: 0.0,
        themes: (theme::stamp(&cfg.theme), 0.0),
        widgets: widget::stamp(),
        update_at: -1e9,
        splash_until: if cfg.splash && cfg.animations && open.is_empty() && !back { 1.7 } else { 0.0 },
        cfg,
    };
    d.rend.set_theme(&d.th);
    if d.rend.console && !crate::keep::kept() && crate::conmouse::start(tx.clone()) {
        d.con_mouse = Some((size.0 as f32 / 2.0, size.1 as f32 / 2.0, 0));
    }
    std::thread::spawn({
        let tx = tx.clone();
        move || {
            crate::games::scan();
            tx.send(Msg::Installed(launcher::scan()))
        }
    });
    for e in errs {
        d.notify("Check your settings", &e, true);
    }
    widget::sync(&d.cfg.widgets, &d.wake);
    let restored = d.claim.is_some() && (d.cfg.restore || back) && d.restore();
    for c in d.cfg.autostart.clone() {
        match Cmd::parse(&c) {
            // The windows these open are back already.
            Ok(Cmd::App(_) | Cmd::OpenPath(_) | Cmd::Edit(_) | Cmd::Run(_) | Cmd::Workspace(_) | Cmd::WorkspaceRel(_) | Cmd::Send(_) | Cmd::Tile) if restored => {}
            Ok(c) => d.run_cmd(c),
            Err(e) => d.notify("Autostart", &e, true),
        }
    }
    let first = crate::config::state_dir().join("welcomed");
    if !open.is_empty() {
        open.into_iter().for_each(|p| d.open_path(p));
    } else if !first.exists() {
        d.run_cmd(Cmd::App("help".into()));
        let _ = std::fs::create_dir_all(crate::config::state_dir());
        let _ = std::fs::write(first, "");
    }
    d
}

impl Desktop {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Write down what is open, if it changed.
    fn remember(&mut self) {
        self.saved_at = self.now();
        if self.claim.is_none() || !(self.cfg.restore || self.restart) {
            return;
        }
        let windows = self.windows.iter().filter(|w| w.mode != Mode::Drop).filter_map(|w| {
            let mut s = w.app.saved()?;
            (s.workspace, s.minimized, s.order) = (w.ws, w.min && !self.hidden.contains(&w.id), w.seen);
            s.place = [w.float.x, w.float.y, w.float.w, w.float.h];
            s.set_mode(w.mode);
            Some(s)
        });
        let s = Session { windows: windows.collect(), workspace: self.ws, tiled: self.tiled.to_vec() };
        if s != self.saved {
            session::save(&s);
            self.saved = s;
        }
    }

    /// Open what was open last time. Returns whether there was anything.
    fn restore(&mut self) -> bool {
        let s = session::load();
        let last = self.cfg.workspaces - 1;
        // Only what you asked to run at every start may run again by itself.
        let trusted: Vec<String> = self.cfg.autostart.iter().filter_map(|c| match Cmd::parse(c) {
            Ok(Cmd::Run(c)) => Some(c),
            _ => None,
        }).collect();
        let mut seen = vec![];
        for w in &s.windows {
            self.ws = w.workspace.min(last);
            let n = self.next_id;
            match (w.app.as_str(), &w.path) {
                ("terminal", d) => match &w.command {
                    None => self.terminal(String::new(), d.clone()),
                    Some(c) if trusted.contains(c) => self.terminal(c.clone(), d.clone()),
                    Some(_) => {}
                },
                ("files", Some(p)) if p.is_dir() => self.open_path(p.clone()),
                ("editor", Some(p)) if p.exists() => self.edit(p.clone()),
                ("viewer", Some(p)) if p.exists() => self.open_path(p.clone()),
                ("files" | "editor" | "viewer", _) => {}
                (a, _) if apps::BUILTIN.iter().any(|b| b.id == a) => self.run_cmd(Cmd::App(a.into())),
                _ => {}
            }
            if self.next_id > n
                && let Some(o) = self.win(n) {
                    if let Some(r) = w.rect() {
                        o.float = r;
                    }
                    (o.mode, o.min) = (w.get_mode(), w.minimized);
                    seen.push((w.order, n));
                }
        }
        for (i, on) in s.tiled.iter().take(9).enumerate() {
            self.tiled[i] = *on;
        }
        seen.sort();
        for (_, id) in &seen {
            self.tick += 1;
            let t = self.tick;
            if let Some(w) = self.win(*id) {
                w.seen = t;
            }
        }
        self.ws = s.workspace.min(last);
        self.refocus();
        self.layout(false);
        !seen.is_empty()
    }

    /// Notice theme and widget files changed by an editor, the theme maker or `tui theme`.
    fn watch_themes(&mut self) {
        let now = self.now();
        if now - self.themes.1 < 0.8 {
            return;
        }
        let s = theme::stamp(&self.cfg.theme);
        if s != self.themes.0 {
            for e in theme::scan() {
                self.notify("Check your theme", &e, true);
            }
            self.retheme();
        }
        self.themes = (s, now);
        let w = widget::stamp();
        if w != self.widgets {
            for e in widget::scan() {
                self.notify("Check your widget", &e, true);
            }
            self.rewidget();
        }
    }

    /// Bring the bar in line with the settings and the widget files.
    fn rewidget(&mut self) {
        self.widgets = widget::stamp();
        widget::sync(&self.cfg.widgets, &self.wake);
        self.windows.iter_mut().for_each(|w| w.dirty = true);
        self.dirty = true;
    }

    /// Change which widgets are in the bar, and remember it.
    fn set_widgets(&mut self, v: Vec<String>) {
        if v != self.cfg.widgets {
            self.cfg.widgets = v;
            if let Err(e) = Config::save_list("widgets", &self.cfg.widgets) {
                self.notify("Widgets not saved", &e, true);
            }
        }
        self.rewidget();
    }

    fn retheme(&mut self) {
        self.th = theme::get(&self.cfg.theme);
        self.rend.set_theme(&self.th);
        self.windows.iter_mut().for_each(|w| w.dirty = true);
        self.themes = (theme::stamp(&self.cfg.theme), self.now());
        self.wall_at = -1.0;
        self.dirty = true;
    }

    fn main(&mut self, rx: Receiver<Msg>) -> std::io::Result<()> {
        while !self.quit {
            let wait = (self.deadline() - self.now()).max(0.0);
            match rx.recv_timeout(Duration::from_secs_f64(wait)) {
                Ok(m) => {
                    self.handle(m);
                    // Take what has queued up, but never starve the screen.
                    for m in rx.try_iter().take(500) {
                        self.handle(m);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.turn()?;
        }
        Ok(())
    }

    /// Whatever is due now: idle timers, then a frame if anything changed.
    pub fn turn(&mut self) -> std::io::Result<()> {
        self.idle();
        let now = self.now();
        if !(self.dirty && now - self.drawn < FRAME * 0.8) && self.needs_frame(now) {
            self.frame(now)?;
        }
        Ok(())
    }

    fn animating(&self, now: f64) -> bool {
        now < self.splash_until
            || !self.ghosts.is_empty()
            || now - self.ws_at < wm::GLIDE
            || self.windows.iter().any(|w| w.gliding(now))
            || self.toasts.iter().any(|t| now - t.at < 0.3 || t.until - now < 0.25)
            || matches!(&self.overlay, Overlay::Launcher(l) if now - l.opened < 0.2)
            || self.lock.as_ref().is_some_and(|l| l.failed.is_some_and(|f| now - f < 0.6))
    }

    /// The scene is on screen somewhere.
    fn wall_visible(&self, now: f64) -> bool {
        if self.saver || self.lock.is_some() || now - self.ws_at < wm::GLIDE {
            return true;
        }
        !self.windows.iter().any(|w| w.ws == self.ws && !w.min && matches!(w.mode, Mode::Max | Mode::Full) && !w.gliding(now) && !self.tiled[self.ws]) || self.cfg.glass > 0
    }

    /// A game has the machine to itself, as far as we are concerned.
    fn resting(&self) -> bool {
        self.cfg.game_mode && self.playing.is_some() && !self.saver && self.lock.is_none()
    }

    fn wall_fps(&self) -> f64 {
        if self.resting() {
            return 0.0;
        }
        // Aim to spend at most a third of the time writing wallpaper to the host.
        let cap = if self.slow > 0.0 { 0.33 / self.slow } else { 60.0 };
        (self.cfg.wallpaper_fps as f64).min(cap).max(if self.cfg.wallpaper_fps == 0 { 0.0 } else { 1.0 })
    }

    fn deadline(&self) -> f64 {
        let now = self.now();
        if self.unseen.is_some() {
            return now + 1.0;
        }
        if self.dirty {
            return self.drawn + FRAME;
        }
        if self.animating(now) {
            return self.drawn + FRAME;
        }
        let mut d = now + 1.0;
        let fps = self.wall_fps();
        if fps > 0.0 && self.wall_visible(now) && self.cfg.wallpaper != "plain" {
            d = d.min(self.wall_at + 1.0 / fps);
        }
        for w in self.windows.iter().filter(|w| w.ws == self.ws && !w.min) {
            let f = w.app.fps();
            if f > 0 {
                d = d.min(w.drawn + 1.0 / f as f64);
            }
        }
        for t in &self.toasts {
            d = d.min(t.until - 0.25);
        }
        if let Some(o) = &self.osd {
            d = d.min(o.2);
        }
        if let Some(t) = self.timers.first() {
            // Just after the clock in the bar changes.
            d = d.min(now + t.ends.duration_since(std::time::SystemTime::now()).map_or(0.0, |l| l.as_secs_f64().fract() + 0.01));
        }
        d
    }

    fn needs_frame(&mut self, now: f64) -> bool {
        if self.unseen.is_some() {
            return false;
        }
        let m = apps::calendar::clock(self.cfg.clock_24h);
        if m != self.minute {
            self.minute = m;
            return true;
        }
        let fps = self.wall_fps();
        self.timer_left() != self.ticked
            || self.dirty
            || self.animating(now)
            || fps > 0.0 && self.wall_visible(now) && self.cfg.wallpaper != "plain" && now >= self.wall_at + 1.0 / fps
            || self.windows.iter().any(|w| w.ws == self.ws && !w.min && (w.dirty || w.app.fps() > 0 && now >= w.drawn + 1.0 / w.app.fps() as f64))
            || self.toasts.iter().any(|t| now >= t.until - 0.25)
            || self.osd.as_ref().is_some_and(|o| now >= o.2)
    }

    /// Screensaver and automatic lock.
    fn idle(&mut self) {
        self.watch_themes();
        let now = self.now();
        if now - self.saved_at > 15.0 {
            self.remember();
        }
        if self.cfg.update_check && now - self.update_at > 3600.0 {
            self.update_at = now;
            crate::update::daily(self.tx.clone());
        }
        self.ring();
        if now - self.steam_at > 5.0 && crate::games::has_steam() {
            self.steam_at = now;
            let (tx, was) = (self.tx.clone(), self.playing.as_ref().and_then(|p| p.steam));
            std::thread::spawn(move || {
                let id = crate::steam::now();
                if id != was {
                    let _ = tx.send(Msg::Playing(id));
                }
            });
        }
        let mins = (now - self.last_input) / 60.0;
        let (s, l) = (self.cfg.screensaver_after as f64, self.cfg.lock_after as f64);
        if l > 0.0 && mins >= l && self.lock.is_none() {
            // Restart the count, so a refused lock is not retried every frame.
            self.last_input = self.now();
            self.run_cmd(Cmd::Lock);
        } else if s > 0.0 && mins >= s && !self.saver && self.lock.is_none() && !self.resting() {
            self.saver = true;
            self.dirty = true;
        }
    }

    pub fn handle(&mut self, m: Msg) {
        match m {
            Msg::Input(e) => self.event(e),
            Msg::Wake => {
                self.pending.store(false, Ordering::Release);
                self.poll();
            }
            Msg::Ipc(a, r) => {
                let v = self.ipc(a);
                let _ = r.send(v);
            }
            Msg::Notify { title, body, urgent } => self.notify(&title, &body, urgent),
            Msg::Unlock(ok) => {
                if let Some(l) = &mut self.lock {
                    l.checking = false;
                    l.input.clear();
                    if ok {
                        self.lock = None;
                        self.saver = false;
                    } else {
                        l.failed = Some(self.start.elapsed().as_secs_f64());
                        l.fails += 1;
                    }
                    self.dirty = true;
                }
            }
            Msg::LockCheck(None) => {
                self.lock.get_or_insert(LockState { input: String::new(), checking: false, failed: None, fails: 0 });
                self.overlay = Overlay::None;
                self.dirty = true;
            }
            Msg::LockCheck(Some(why)) => self.notify("Not locked", why, true),
            Msg::Installed(i) => self.installed = i,
            Msg::Do(c) => self.run_cmd(c),
            Msg::Files(f) => {
                self.files = Arc::new(f);
                if let Overlay::Launcher(l) = &mut self.overlay {
                    l.set_files(self.files.clone());
                    self.dirty = true;
                }
            }
            Msg::Osd(s, v) => {
                self.osd = Some((s, v, self.now() + 1.4));
                self.dirty = true;
            }
            Msg::Playing(Some(id)) => {
                let name = crate::games::all().into_iter().find(|g| g.id() == Some(id)).map_or("A game".into(), |g| g.name);
                self.play_ended();
                self.play_began(name, Some(id));
            }
            Msg::Playing(None) => {
                if self.playing.as_ref().is_some_and(|p| p.steam.is_some()) {
                    self.play_ended();
                }
            }
            Msg::Played(name) => {
                if self.playing.as_ref().is_some_and(|p| p.steam.is_none() && p.name == name) {
                    self.play_ended();
                }
            }
            Msg::ConMouse { dx, dy, buttons, wheel } => self.con_mouse(dx, dy, buttons, wheel),
            Msg::Quit => self.quit = true,
        }
    }

    // ── apps ────────────────────────────────────────────────────────────────

    /// Run `f` on one window's app and carry out what it asks for.
    fn with_app<R>(&mut self, id: u32, f: impl FnOnce(&mut dyn App, &mut Cx) -> R) -> Option<R> {
        let t = self.now();
        let mut cmds = vec![];
        let mut close = false;
        let focused = self.focus == Some(id) && self.lock.is_none() && self.unseen.is_none() && !self.saver;
        let w = self.windows.iter_mut().find(|w| w.id == id)?;
        let mut cx = Cx { theme: &self.th, config: &self.cfg, sys: &self.sys, clipboard: &self.clipboard, focused, console: self.rend.console, t, cmds: &mut cmds, close: &mut close };
        let r = f(w.app.as_mut(), &mut cx);
        if close {
            self.close(id);
        }
        for c in cmds {
            match c {
                // Clicking what an app says leads to the app.
                Cmd::Notify { title, body, urgent } => self.tell(&title, &body, urgent, Some(Cmd::Activate(id))),
                c => self.run_cmd(c),
            }
        }
        Some(r)
    }

    fn poll(&mut self) {
        // The process list is sampled only while a monitor asks for it.
        self.sys.want_procs.store(false, Ordering::Relaxed);
        for id in self.windows.iter().map(|w| w.id).collect::<Vec<_>>() {
            if self.with_app(id, |a, cx| a.poll(cx)) == Some(true)
                && let Some(w) = self.win(id) {
                    w.dirty = true;
                }
        }
        // The bar shows live numbers.
        self.dirty = true;
    }

    fn win(&mut self, id: u32) -> Option<&mut Window> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    fn touch(&mut self, id: u32) {
        if let Some(w) = self.win(id) {
            w.dirty = true;
        }
        self.dirty = true;
    }

    fn area(&self) -> Rect {
        let y = if self.cfg.bar == "bottom" { 0 } else { 1 };
        Rect::new(0, y, self.screen.w, (self.screen.h - 1).max(1))
    }

    fn open(&mut self, app: Box<dyn App>) -> u32 {
        let (now, area) = (self.now(), self.area());
        let (pw, ph) = app.size();
        // Never quite fill the screen, except when it is too small to matter.
        let (w, h) = if area.w < 90 || area.h < 26 { (area.w, area.h) } else { ((pw + 2).min(area.w * 9 / 10), (ph + 2).min(area.h * 9 / 10)) };
        let r = area.centered(w, h);
        let taken: Vec<Rect> = self.windows.iter().filter(|o| o.ws == self.ws && !o.min && o.mode == Mode::Float).map(|o| o.float).collect();
        let float = wm::free_spot(r, area, &taken);
        let id = self.next_id;
        self.next_id += 1;
        let small = w == area.w && h == area.h;
        self.windows.push(Window {
            id,
            app,
            ws: self.ws,
            float,
            mode: if small { Mode::Max } else { Mode::Float },
            min: false,
            seen: 0,
            from: Rect::default(),
            target: Rect::default(),
            at: -9.0,
            born: if self.cfg.animations { now } else { -9.0 },
            buf: Buffer::new(0, 0),
            dirty: true,
            drawn: -9.0,
            title: String::new(),
        });
        self.hidden.clear();
        self.overlay = Overlay::None;
        self.layout(true);
        if let Some(w) = self.windows.last_mut() {
            // Grow from the centre of the final place.
            w.from = w.target.centered(w.target.w * 3 / 4, w.target.h * 3 / 4);
            w.at = w.born;
        }
        self.set_focus(Some(id));
        // Let it ask for what it needs now, not at the next tick.
        self.poll();
        id
    }

    fn set_focus(&mut self, id: Option<u32>) {
        if let Some(i) = id {
            self.tick += 1;
            let t = self.tick;
            if let Some(w) = self.win(i) {
                w.seen = t;
            }
        }
        if self.focus != id {
            for (i, on) in [(self.focus, false), (id, true)] {
                if let Some(w) = i.and_then(|i| self.win(i)) {
                    w.app.focus(on);
                    w.dirty = true;
                }
            }
            self.focus = id;
        }
        // The drop-down goes away when something else is wanted.
        if id.is_some() && self.drop_shown().is_some_and(|d| Some(d) != id) {
            self.hide_drop();
        }
        self.dirty = true;
    }

    /// Focus whatever is now in front.
    fn refocus(&mut self) {
        let ws = self.ws;
        let id = self.windows.iter().filter(|w| w.ws == ws && !w.min).max_by_key(|w| w.seen).map(|w| w.id);
        self.set_focus(id);
    }

    fn activate(&mut self, id: u32) {
        let Some(w) = self.win(id) else { return };
        w.min = false;
        let ws = w.ws;
        self.go_workspace(ws);
        self.set_focus(Some(id));
        self.layout(true);
    }

    fn close(&mut self, id: u32) {
        let Some(i) = self.windows.iter().position(|w| w.id == id) else { return };
        let mut ghost = None;
        if self.cfg.animations && !self.windows[i].min {
            let now = self.now();
            let r = self.windows[i].visual(now);
            let mut b = Buffer::new(r.w, r.h);
            self.paint_window(&mut b, &self.windows[i], Rect::new(0, 0, r.w, r.h), false);
            ghost = Some(Ghost { buf: b, r, ws: self.windows[i].ws, at: now, falls: false });
        }
        self.windows.remove(i);
        if let Some(mut g) = ghost {
            // It takes a hole that can be seen.
            g.falls = self.cfg.wallpaper == "black-hole" && self.wall_visible(g.at) && !self.resting();
            self.ghosts.push(g);
        }
        if matches!(self.drag, Some(Drag::Move(d, ..) | Drag::Resize(d, ..) | Drag::Content(d)) if d == id) {
            self.drag = None;
        }
        if self.focus == Some(id) {
            self.focus = None;
            self.refocus();
        }
        self.layout(true);
    }

    /// Work out where every window belongs and start it moving there.
    fn layout(&mut self, animate: bool) {
        let (now, area) = (self.now(), self.area());
        let screen = self.screen.area();
        let mut to: Vec<(u32, Rect)> = vec![];
        for ws in 0..9 {
            let tiled = self.tiled[ws];
            let ids: Vec<u32> = self.windows.iter().filter(|w| w.ws == ws && !w.min && tiled && !matches!(w.mode, Mode::Full | Mode::Drop)).map(|w| w.id).collect();
            for (id, r) in ids.iter().zip(wm::tile(ids.len(), area, self.cfg.gap, self.ratio[ws])) {
                to.push((*id, r));
            }
        }
        let overview = matches!(self.overlay, Overlay::Overview);
        if overview {
            let ids: Vec<u32> = self.windows.iter().filter(|w| w.ws == self.ws && !w.min).map(|w| w.id).collect();
            let g = wm::grid(ids.len(), area);
            to.retain(|(i, _)| !ids.contains(i));
            to.extend(ids.into_iter().zip(g));
        }
        let bar_y = if self.cfg.bar == "bottom" { self.screen.h - 1 } else { 0 };
        let tasks: Vec<(u32, i32)> = self.hits.iter().filter_map(|(r, h)| if let Hit::Task(i) = h { Some((*i, r.x)) } else { None }).collect();
        let animate = animate && self.cfg.animations;
        for w in &mut self.windows {
            let placed = to.iter().find(|x| x.0 == w.id).map(|x| x.1);
            let real = if w.min { None } else { Some(placed.unwrap_or_else(|| wm::place(w.mode, w.float, area, screen))) };
            let up = |r: Rect| Rect { y: area.y - r.h, ..r };
            let t = real.unwrap_or_else(|| if w.mode == Mode::Drop { up(wm::place(w.mode, w.float, area, screen)) } else { Rect::new(tasks.iter().find(|x| x.0 == w.id).map(|x| x.1).unwrap_or(area.w / 2), bar_y, 12, 1) });
            if t != w.target {
                w.from = w.visual(now);
                w.at = if animate && w.target.w > 0 { now } else { now - 9.0 };
                w.target = t;
                w.dirty = true;
            }
            // Programs see their final size at once; the picture catches up. The
            // overview only crops, because resizing everything twice would flicker.
            if real.is_some() && !overview {
                let m = if placed.is_some() { Mode::Float } else { w.mode };
                let i = wm::inner(t, m);
                if (w.buf.w, w.buf.h) != (i.w, i.h) {
                    w.buf = Buffer::new(i.w, i.h);
                    w.app.resize(i.w, i.h);
                    w.dirty = true;
                }
            }
        }
        self.dirty = true;
    }

    /// The mode used for drawing: tiled windows look like floating ones.
    fn shown_mode(&self, w: &Window) -> Mode {
        if !matches!(w.mode, Mode::Full | Mode::Drop) && (self.tiled[w.ws] || matches!(self.overlay, Overlay::Overview)) { Mode::Float } else { w.mode }
    }

    fn go_workspace(&mut self, ws: usize) {
        if ws == self.ws || ws >= 9 {
            return;
        }
        let now = self.now();
        self.ws_from = self.ws_pos(now);
        self.ws_at = if self.cfg.animations { now } else { now - 9.0 };
        self.ws = ws;
        if matches!(self.overlay, Overlay::Overview) {
            self.overlay = Overlay::None;
        }
        self.hidden.clear();
        // The drop-down comes along.
        if let Some(w) = self.drop_shown().and_then(|i| self.win(i)) {
            w.ws = ws;
        }
        self.refocus();
        self.layout(true);
    }

    fn ws_pos(&self, now: f64) -> f32 {
        let t = ((now - self.ws_at) / wm::GLIDE) as f32;
        if t >= 1.0 { self.ws as f32 } else { self.ws_from + (self.ws as f32 - self.ws_from) * ease_out(t) }
    }

    // ── commands ────────────────────────────────────────────────────────────

    fn notify(&mut self, title: &str, body: &str, urgent: bool) {
        self.tell(title, body, urgent, None);
    }

    fn tell(&mut self, title: &str, body: &str, urgent: bool, then: Option<Cmd>) {
        let clean = |s: &str| s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
        let (title, body) = (clean(title), clean(body));
        let now = self.now();
        let until = now + if urgent { TOAST_LIFE * 2.0 } else { TOAST_LIFE };
        // The same message again just stays longer.
        if let Some(t) = self.toasts.iter_mut().find(|t| t.title == title && t.body == body) {
            t.until = until;
            return;
        }
        self.toasts.push(Toast { title: title.clone(), body: body.clone(), urgent, then: then.clone(), at: now, until });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        self.notes.push_front(Note { title, body, urgent, then, when: chrono::Local::now().format("%H:%M").to_string() });
        self.notes.truncate(50);
        self.unread += 1;
        if let Some(n) = &mut self.unseen {
            *n += 1;
        }
        self.dirty = true;
    }

    fn terminal(&mut self, command: String, cwd: Option<PathBuf>) {
        // Start at the size the window will get, so programs do not redraw twice.
        let a = self.area();
        let size = (100.min(a.w * 9 / 10 - 2).max(20), 30.min(a.h * 9 / 10 - 2).max(5));
        match Terminal::spawn(Spawn { command, cwd, size }, &self.cfg, self.wake.clone()) {
            Ok(t) => {
                self.open(Box::new(t));
            }
            Err(e) => self.notify("Could not start a terminal", &e.to_string(), true),
        }
    }

    fn open_path(&mut self, p: PathBuf) {
        // Already open? Go there.
        if let Some(id) = self.windows.iter().find(|w| w.app.file().is_some_and(|f| f == p)).map(|w| w.id) {
            return self.activate(id);
        }
        if p.is_dir() {
            self.open(Box::new(apps::files::Files::new(p, self.wake.clone())));
        } else if apps::viewer::is_image(&p) {
            self.open(Box::new(apps::viewer::Viewer::new(p, self.wake.clone())));
        } else if is_text(&p) {
            self.edit(p);
        } else if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
            self.exec(&format!("xdg-open {}", quote(&p.display().to_string())), None);
        } else {
            self.notify("Nothing here opens that", &tilde(&p), false);
        }
    }

    fn edit(&mut self, p: PathBuf) {
        if let Some(id) = self.windows.iter().find(|w| w.app.file().is_some_and(|f| f == p)).map(|w| w.id) {
            return self.activate(id);
        }
        match apps::editor::Editor::open(&p) {
            Ok(e) => {
                self.open(Box::new(e));
            }
            Err(e) => self.notify("Could not open that", &format!("{}: {e}", tilde(&p)), true),
        }
    }

    /// Start a program that has its own window, or none. `game` is its name if it is one.
    fn exec(&mut self, c: &str, game: Option<String>) {
        use std::os::unix::process::CommandExt;
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg(c).current_dir(home()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: setsid is async-signal-safe and touches nothing shared.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        match cmd.spawn() {
            Ok(mut ch) => {
                let (tx, c) = (self.tx.clone(), c.to_string());
                if let Some(g) = &game {
                    self.play_began(g.clone(), None);
                }
                std::thread::spawn(move || {
                    if ch.wait().is_ok_and(|s| s.code() == Some(127)) {
                        let _ = tx.send(Msg::Notify { title: "Command not found".into(), body: c, urgent: true });
                    }
                    if let Some(g) = game {
                        let _ = tx.send(Msg::Played(g));
                    }
                });
            }
            Err(e) => self.notify("Could not start that", &e.to_string(), true),
        }
    }

    fn ask(&mut self, text: String, then: Cmd) {
        self.overlay = Overlay::Confirm(Confirm { text, yes: false, then, r: Rect::default() });
        self.dirty = true;
    }

    fn set(&mut self, key: &str, v: &str, save: bool) {
        if let Err(e) = self.cfg.set(key, v) {
            return self.notify("That setting did not work", &e, true);
        }
        match key {
            "theme" => self.retheme(),
            "border" => self.border = border_style(&self.cfg.border),
            "tiling" => self.tiled = [self.cfg.tiling; 9],
            "workspaces" => {
                // Bring windows along from workspaces that no longer exist.
                let last = self.cfg.workspaces - 1;
                self.windows.iter_mut().for_each(|w| w.ws = w.ws.min(last));
                self.go_workspace(self.ws.min(last));
            }
            _ => {}
        }
        self.wall_at = -1.0;
        self.windows.iter_mut().for_each(|w| w.dirty = true);
        self.layout(true);
        if save
            && let Err(e) = Config::save(key, v) {
                self.notify("Setting not saved", &e, true);
            }
    }

    pub fn run_cmd(&mut self, c: Cmd) {
        self.dirty = true;
        let f = self.focus;
        match c {
            Cmd::App(a) if a == "terminal" => {
                let d = f.and_then(|i| self.win(i)).and_then(|w| w.app.cwd());
                self.terminal(String::new(), d);
            }
            Cmd::App(a) => {
                if a == "widgets"
                    && let Some(id) = self.windows.iter().find(|w| w.app.title() == "Settings").map(|w| w.id) {
                        self.close(id);
                    }
                // One of each is plenty for these.
                if matches!(a.as_str(), "settings" | "monitor" | "calendar" | "help" | "themes" | "games") {
                    let n = apps::BUILTIN.iter().find(|b| b.id == a).map(|b| b.name).unwrap_or("");
                    if let Some(id) = self.windows.iter().find(|w| w.app.title() == n).map(|w| w.id) {
                        return self.activate(id);
                    }
                }
                match apps::create(&a, &self.wake) {
                    Some(x) => {
                        self.open(x);
                    }
                    None => self.notify("No such app", &a, true),
                }
            }
            Cmd::OpenPath(p) => self.open_path(p),
            Cmd::Edit(p) => {
                if p == crate::config::path() && !p.exists() {
                    let _ = std::fs::create_dir_all(crate::config::dir());
                    let _ = std::fs::write(&p, include_str!("../../config.example.toml"));
                }
                self.edit(p)
            }
            Cmd::Run(c) => self.terminal(c, None),
            Cmd::RunIn(c, d) => self.terminal(c, Some(d)),
            Cmd::Exec(c) => self.exec(&c, None),
            Cmd::Launcher => {
                if matches!(self.overlay, Overlay::Launcher(_)) {
                    self.overlay = Overlay::None;
                } else {
                    let w = self.windows.iter().map(|w| (w.id, w.app.icon().to_string(), w.app.title(), w.ws)).collect();
                    let now = if self.cfg.animations { self.now() } else { -9.0 };
                    self.leave_overview();
                    let mut l = Launcher::new(&self.cfg, &self.installed, w, now);
                    l.set_files(self.files.clone());
                    self.overlay = Overlay::Launcher(l);
                    // The last index serves until the fresh one arrives.
                    if self.now() - self.indexed > 20.0 {
                        self.indexed = self.now();
                        let tx = self.tx.clone();
                        std::thread::spawn(move || tx.send(Msg::Files(launcher::index(&crate::cmd::home()))));
                    }
                }
            }
            Cmd::Dropdown => self.dropdown(),
            Cmd::Clipboard => {
                self.leave_overview();
                self.overlay = if matches!(self.overlay, Overlay::Clips(_)) { Overlay::None } else { Overlay::Clips(Default::default()) };
            }
            Cmd::PasteThis(s) => {
                self.run_cmd(Cmd::Copy(s));
                match f {
                    Some(_) => self.run_cmd(Cmd::Paste),
                    None => self.notify("Copied", "There is no window to paste it in", false),
                }
            }
            Cmd::Capture => self.start_pick(),
            Cmd::Record => self.record(),
            Cmd::Detach => {
                if let Err(e) = crate::keep::detach() {
                    self.notify("This desktop cannot be left running", &e, false);
                }
            }
            Cmd::Close => {
                if let Some(id) = f {
                    match self.win(id).and_then(|w| w.app.unsaved()) {
                        Some(q) => self.ask(q, Cmd::ForceClose(id)),
                        None => self.close(id),
                    }
                }
            }
            Cmd::ForceClose(id) => self.close(id),
            Cmd::Minimize => {
                if let Some(w) = f.and_then(|i| self.win(i)) {
                    w.min = true;
                    self.refocus();
                    self.layout(true);
                }
            }
            Cmd::Maximize | Cmd::Fullscreen if self.drop_focused() => {
                // All of the screen, or the part it had.
                let h = self.area().h;
                if let Some(w) = f.and_then(|i| self.win(i)) {
                    w.float.h = if w.float.h >= h { h * 45 / 100 } else { h };
                }
                self.layout(true);
            }
            Cmd::Maximize | Cmd::Fullscreen => {
                let to = if c == Cmd::Maximize { Mode::Max } else { Mode::Full };
                if to == Mode::Max && self.tiled[self.ws] {
                    // In a tiled workspace, promote the window to the main slot.
                    if let Some(i) = self.windows.iter().position(|w| Some(w.id) == f) {
                        let w = self.windows.remove(i);
                        let at = self.windows.iter().position(|w| w.ws == self.ws).unwrap_or(0);
                        self.windows.insert(at, w);
                    }
                } else if let Some(w) = f.and_then(|i| self.win(i)) {
                    w.mode = if w.mode == to { Mode::Float } else { to };
                }
                self.layout(true);
            }
            Cmd::Tile => {
                self.tiled[self.ws] ^= true;
                self.layout(true);
            }
            Cmd::Overview => {
                if self.hide_drop() {
                    self.refocus();
                }
                if matches!(self.overlay, Overlay::Overview) {
                    self.leave_overview();
                } else if self.windows.iter().any(|w| w.ws == self.ws && !w.min) {
                    self.overlay = Overlay::Overview;
                    self.layout(true);
                }
            }
            Cmd::ShowDesktop => {
                self.hide_drop();
                if self.hidden.is_empty() {
                    let ws = self.ws;
                    for w in self.windows.iter_mut().filter(|w| w.ws == ws && !w.min) {
                        w.min = true;
                        self.hidden.push(w.id);
                    }
                } else {
                    for id in std::mem::take(&mut self.hidden) {
                        if let Some(w) = self.win(id) {
                            w.min = false;
                        }
                    }
                }
                self.refocus();
                self.layout(true);
            }
            Cmd::Next | Cmd::Prev => {
                let mut v: Vec<(u32, bool)> = self.windows.iter().filter(|w| w.ws == self.ws && w.mode != Mode::Drop).map(|w| (w.id, w.min)).collect();
                if v.iter().any(|x| !x.1) {
                    v.retain(|x| !x.1);
                }
                if !v.is_empty() {
                    let n = v.len();
                    let at = v.iter().position(|x| Some(x.0) == f);
                    let i = match at {
                        Some(i) if c == Cmd::Next => (i + 1) % n,
                        Some(i) => (i + n - 1) % n,
                        None => 0,
                    };
                    self.activate(v[i].0);
                }
            }
            Cmd::Focus(d) => {
                let v: Vec<(u32, Rect)> = self.windows.iter().filter(|w| w.ws == self.ws && !w.min && Some(w.id) != f).map(|w| (w.id, w.target)).collect();
                let from = f.and_then(|i| self.win(i)).map(|w| w.target).unwrap_or(self.area());
                match wm::toward(from, d, &v) {
                    Some(id) => self.set_focus(Some(id)),
                    // Off the edge is the next workspace.
                    None if d == Dir::Left => self.run_cmd(Cmd::WorkspaceRel(-1)),
                    None if d == Dir::Right => self.run_cmd(Cmd::WorkspaceRel(1)),
                    None => {}
                }
            }
            Cmd::Move(d) => self.move_window(d),
            Cmd::Resize(d) => self.resize_window(d),
            Cmd::WindowMode => {
                if f.is_some() && !self.drop_focused() {
                    self.window_mode ^= true;
                }
            }
            Cmd::Workspace(n) => {
                if n < self.cfg.workspaces {
                    self.go_workspace(n);
                }
            }
            Cmd::WorkspaceRel(by) => {
                let n = self.ws as i32 + by;
                if n >= 0 && n < self.cfg.workspaces as i32 {
                    self.go_workspace(n as usize);
                }
            }
            Cmd::Send(n) => {
                if n < self.cfg.workspaces && n != self.ws && !self.drop_focused()
                    && let Some(w) = f.and_then(|i| self.win(i)) {
                        w.ws = n;
                        self.go_workspace(n);
                        self.set_focus(f);
                        self.layout(true);
                    }
            }
            Cmd::Theme(t) => {
                let n = theme::names();
                let v = cycle(&n.iter().map(String::as_str).collect::<Vec<_>>(), &self.cfg.theme, &t);
                self.set("theme", &v, true);
            }
            Cmd::Wallpaper(t) => {
                let v = cycle(crate::wallpaper::NAMES, &self.cfg.wallpaper, &t);
                self.set("wallpaper", &v, true);
            }
            Cmd::Set(k, v) => self.set(&k, &v, true),
            Cmd::Retheme => self.retheme(),
            Cmd::DropTheme(n) => {
                let base = theme::load(&n).ok().and_then(|d| d.base).unwrap_or_else(|| "dusk".into());
                match theme::remove(&n) {
                    Ok(()) if self.cfg.theme == n => self.set("theme", &base, true),
                    Ok(()) => {}
                    Err(e) => self.notify("Theme not deleted", &e, true),
                }
            }
            Cmd::Widget(n, on) => {
                let mut v = self.cfg.widgets.clone();
                v.retain(|x| *x != n);
                if on {
                    // Turning on one that is on already leaves it where it is.
                    let at = self.cfg.widgets.iter().position(|x| *x == n).unwrap_or(v.len());
                    v.insert(at, n);
                }
                self.set_widgets(v);
            }
            Cmd::WidgetMove(n, by) => {
                let mut v = self.cfg.widgets.clone();
                if let Some(i) = v.iter().position(|x| *x == n) {
                    let to = (i as i32 + by).clamp(0, v.len() as i32 - 1) as usize;
                    let x = v.remove(i);
                    v.insert(to, x);
                    self.set_widgets(v);
                }
            }
            Cmd::WidgetRefresh(n) => widget::refresh(&n, std::time::Duration::ZERO),
            Cmd::Music(what) => {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    if let Err(e) = crate::music::press(&what) {
                        let _ = tx.send(Msg::Notify { title: "Nothing to play".into(), body: e, urgent: false });
                    }
                });
            }
            Cmd::WidgetNew => match widget::blank("mine") {
                Ok(n) => {
                    self.edit(widget::file(&n));
                    self.run_cmd(Cmd::Widget(n, true));
                }
                Err(e) => self.notify("Widget not made", &e, true),
            },
            Cmd::WidgetEdit(n) => match widget::adopt(&n) {
                Ok(p) => {
                    self.rewidget();
                    self.edit(p);
                }
                Err(e) => self.notify("Widget not opened", &e, true),
            },
            Cmd::WidgetDrop(n) => match widget::remove(&n) {
                // Without your copy, one of ours is itself again.
                Ok(()) if widget::get(&n).is_some() => self.rewidget(),
                Ok(()) => self.run_cmd(Cmd::Widget(n, false)),
                Err(e) => self.notify("Widget not deleted", &e, true),
            },
            Cmd::Restart => {
                self.restart = true;
                self.power(Power::Logout, false);
                // Set again once it is certain, if there is something to ask first.
                self.restart = self.quit;
            }
            Cmd::RestartNow => (self.restart, self.quit) = (true, true),
            Cmd::Update => {
                if crate::update::managed() {
                    self.terminal(format!("{} update", quote(&crate::update::program().display().to_string())), None);
                } else {
                    self.notify("Update this copy the way you got it", "It was not put here by the TUI installer", false);
                }
            }
            Cmd::CheckUpdate => {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let (title, body) = match crate::update::look() {
                        Ok(r) if r.is_new() => (format!("TUI {} is out", r.version), "Choose Update now in Settings to get it".into()),
                        Ok(_) => ("TUI is up to date".to_string(), format!("{} is the newest version", crate::update::VERSION)),
                        Err(e) => ("Could not look for updates".to_string(), e),
                    };
                    let _ = tx.send(Msg::Notify { title, body, urgent: false });
                });
            }
            Cmd::Lock => {
                // Off the main thread, since it asks another program.
                let tx = self.tx.clone();
                std::thread::spawn(move || tx.send(Msg::LockCheck(crate::auth::unavailable())));
            }
            Cmd::Screensaver => {
                self.saver = true;
                self.overlay = Overlay::None;
            }
            Cmd::PowerMenu => {
                self.leave_overview();
                self.overlay = Overlay::Power(0, Rect::default());
            }
            Cmd::Power(p) => self.power(p, false),
            Cmd::PowerNow(p) => self.power(p, true),
            Cmd::Volume(s) => {
                let (tx, sys) = (self.tx.clone(), self.sys.clone());
                std::thread::spawn(move || {
                    if !sys::set_volume(&s) {
                        let _ = tx.send(Msg::Notify { title: "No sound control".into(), body: "Install WirePlumber, PulseAudio or alsa-utils".into(), urgent: false });
                        return;
                    }
                    sys.refresh.store(true, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(250));
                    if let Some((v, m)) = sys.stats.lock().unwrap().volume {
                        let _ = tx.send(Msg::Osd(if m { "Muted".into() } else { "Volume".into() }, if m { 0 } else { v }));
                    }
                });
            }
            Cmd::Brightness(s) => {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(match sys::set_brightness(&s) {
                        Some(v) => Msg::Osd("Brightness".into(), v),
                        None => Msg::Notify { title: "Brightness did not change".into(), body: "This screen has no backlight you can control".into(), urgent: false },
                    });
                });
            }
            Cmd::Notify { title, body, urgent } => self.notify(&title, &body, urgent),
            Cmd::Game(n) => self.play(&n),
            Cmd::Timer(t) => self.set_timer(t),
            Cmd::Tell { title, body, then } => self.tell(&title, &body, false, Some(*then)),
            Cmd::Activate(id) => {
                self.overlay = Overlay::None;
                self.activate(id)
            }
            Cmd::Paste => {
                let s = self.clipboard.clone();
                if s.is_empty() {
                    self.notify("Nothing to paste", "Copy something first", false);
                } else if let Some(id) = f {
                    self.with_app(id, |a, cx| a.paste(&s, cx));
                    self.touch(id);
                }
            }
            Cmd::Copy(s) => {
                // Share it with the host terminal, unless it is absurdly large.
                if s.len() < 100_000 && !self.rend.console {
                    self.rend.raw(&format!("\x1b]52;c;{}\x07", base64(s.as_bytes())));
                }
                self.remember_copy(&s);
                self.clipboard = s;
            }
            Cmd::Passthrough => self.passthrough ^= true,
            Cmd::ClearNotifications => {
                self.notes.clear();
                self.toasts.clear();
                self.unread = 0;
            }
            Cmd::Reload => {
                let (c, errs) = Config::load();
                self.cfg = c;
                let t = self.cfg.theme.clone();
                self.border = border_style(&self.cfg.border);
                self.set("theme", &t, false);
                self.rewidget();
                let ok = errs.is_empty();
                errs.into_iter().for_each(|e| self.notify("Check your settings", &e, true));
                if ok {
                    self.notify("Settings reloaded", "", false);
                }
            }
            Cmd::Key(k) => {
                if let Some(id) = f {
                    self.with_app(id, |a, cx| a.key(k, cx));
                    self.touch(id);
                }
            }
            Cmd::Ask(q, c) => self.ask(q, *c),
            Cmd::Purge(v) => {
                if let Err(e) = apps::files::purge(&v) {
                    self.notify("Could not remove", &e, true);
                }
                self.poll();
            }
            Cmd::Kill(pid, sig) => {
                // SAFETY: plain syscall; pid is positive, so it names one process.
                if pid > 1 && unsafe { libc::kill(pid, sig) } != 0 {
                    let e = std::io::Error::last_os_error();
                    self.notify("Could not stop it", &e.to_string(), true);
                }
            }
        }
    }

    fn leave_overview(&mut self) {
        if matches!(self.overlay, Overlay::Overview) {
            self.overlay = Overlay::None;
            self.layout(true);
        }
    }

    fn move_window(&mut self, d: Dir) {
        let Some(id) = self.focus.filter(|_| !self.drop_focused()) else { return };
        if self.tiled[self.ws] {
            let v: Vec<(u32, Rect)> = self.windows.iter().filter(|w| w.ws == self.ws && !w.min && w.id != id).map(|w| (w.id, w.target)).collect();
            let Some(from) = self.win(id).map(|w| w.target) else { return };
            if let Some(o) = wm::toward(from, d, &v) {
                let p = |i| self.windows.iter().position(|w| w.id == i);
                if let (Some(a), Some(b)) = (p(id), p(o)) {
                    self.windows.swap(a, b);
                }
            }
        } else if let Some(w) = self.win(id) {
            w.mode = wm::nudge(w.mode, d);
        }
        self.layout(true);
    }

    fn resize_window(&mut self, d: Dir) {
        let (dx, dy) = d.delta();
        if self.drop_focused() {
            let h = self.area().h;
            if let Some(w) = self.focus.and_then(|i| self.win(i)) {
                w.float.h = (w.float.h + dy * 2).clamp(wm::MIN_H, h);
            }
        } else if self.tiled[self.ws] {
            self.ratio[self.ws] = (self.ratio[self.ws] + (dx + dy) as f32 * 0.04).clamp(0.2, 0.8);
        } else if let Some(w) = self.focus.and_then(|i| self.win(i)) {
            // Start from what is on screen, so the first press is never a jump.
            w.float = w.target;
            w.mode = Mode::Float;
            w.float.w = (w.float.w + dx * 4).max(wm::MIN_W);
            w.float.h = (w.float.h + dy * 2).max(wm::MIN_H);
        }
        self.layout(true);
    }

    fn power(&mut self, p: Power, sure: bool) {
        self.overlay = Overlay::None;
        if p != Power::Suspend && !sure {
            let busy: Vec<String> = self.windows.iter().filter(|w| w.app.unsaved().is_some()).map(|w| w.app.title().trim_end_matches(" *").to_string()).collect();
            if !busy.is_empty() {
                let n = busy.len();
                let list = busy.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                let q = format!("{list}{} still {} work in progress. {} anyway?", if n > 3 { " and others" } else { "" }, if n == 1 { "has" } else { "have" }, if self.restart { "Restart" } else { "Leave" });
                return self.ask(q, if self.restart { Cmd::RestartNow } else { Cmd::PowerNow(p) });
            }
        }
        let verb = match p {
            Power::Logout => {
                self.quit = true;
                return;
            }
            Power::Suspend => "suspend",
            Power::Reboot => "reboot",
            Power::Shutdown => "poweroff",
        };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = ["systemctl", "loginctl"].iter().find_map(|c| Command::new(c).arg(verb).stdin(Stdio::null()).output().ok());
            let err = match r {
                Some(o) if o.status.success() => return,
                Some(o) => String::from_utf8_lossy(&o.stderr).trim().to_string(),
                None => "This system has neither systemctl nor loginctl".into(),
            };
            let _ = tx.send(Msg::Notify { title: format!("Could not {verb}"), body: err, urgent: true });
        });
    }

    fn ipc(&mut self, a: Vec<String>) -> Result<String, String> {
        // From the keeper, about who is looking.
        match (crate::keep::kept(), a.iter().map(String::as_str).collect::<Vec<_>>()[..].as_ref()) {
            (true, ["attached", colours, console]) => {
                self.rend.host(colours, *console == "true", &self.th);
                crate::keep::seen_by(colours, *console == "true");
                self.last_input = self.now();
                self.saver = false;
                self.wall_at = -1.0;
                self.dirty = true;
                // Say again what was said to an empty room.
                if let Some(n) = self.unseen.take() {
                    let now = self.now();
                    self.toasts = self.notes.iter().take(n.min(3)).rev().map(|n| Toast { title: n.title.clone(), body: n.body.clone(), urgent: n.urgent, then: n.then.clone(), at: now, until: now + TOAST_LIFE * 2.0 }).collect();
                }
                return Ok(String::new());
            }
            (true, ["unattached"]) => {
                self.unseen.get_or_insert(0);
                return Ok(String::new());
            }
            _ => {}
        }
        if self.lock.is_some() {
            return Err("the screen is locked".into());
        }
        let c = match a.first().map(String::as_str) {
            Some("windows") => {
                return Ok(self.windows.iter().map(|w| format!("{}\t{}\t{}{}\n", w.id, w.ws + 1, w.app.title(), if Some(w.id) == self.focus { "\t*" } else { "" })).collect());
            }
            Some("notify") => {
                let urgent = a.iter().any(|x| x == "--urgent");
                let mut r = a[1..].iter().filter(|x| *x != "--urgent");
                let title = r.next().cloned().ok_or("`notify` needs a title")?;
                Cmd::Notify { title, body: r.cloned().collect::<Vec<_>>().join(" "), urgent }
            }
            Some("activate") => Cmd::Activate(a.get(1).and_then(|n| n.parse().ok()).ok_or("`activate` needs a window number")?),
            // One argument is a path, spaces and all.
            Some("open") if a.len() == 2 && a[1].starts_with('/') => Cmd::OpenPath(PathBuf::from(&a[1])),
            Some("edit") if a.len() == 2 => Cmd::Edit(PathBuf::from(&a[1])),
            Some(_) => Cmd::parse(&a.join(" "))?,
            None => return Err("say what to do; see tui --help".into()),
        };
        if let Cmd::Set(k, v) = &c {
            self.cfg.clone().set(k, v)?;
        }
        if let Cmd::Game(n) = &c
            && crate::games::find(n).is_none() {
                return Err(format!("no game like `{n}`; tui ctl open games shows them"));
            }
        self.run_cmd(c);
        Ok(String::new())
    }

    fn bound(&self, k: &Chord) -> Option<Cmd> {
        self.cfg.keys.get(k).cloned()
    }
}

fn cycle(all: &[&str], cur: &str, to: &str) -> String {
    let i = all.iter().position(|x| *x == cur).unwrap_or(0);
    match to {
        "next" => all[(i + 1) % all.len()].into(),
        "prev" => all[(i + all.len() - 1) % all.len()].into(),
        t => t.into(),
    }
}

fn quote(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(&b)) {
        return s.into();
    }
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Whether the start of a file reads as text. Missing files count, so they can be created.
fn is_text(p: &Path) -> bool {
    use std::io::Read;
    let Ok(m) = std::fs::metadata(p) else { return true };
    if !m.is_file() {
        return false;
    }
    let mut b = vec![0; 8192];
    let Ok(n) = std::fs::File::open(p).and_then(|mut f| f.read(&mut b)) else { return true };
    b.truncate(n);
    // A character may be cut in half at the end of the sample.
    !b.contains(&0) && std::str::from_utf8(&b).map_or_else(|e| e.error_len().is_none(), |_| true)
}

fn base64(b: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(a.as_bytes()), b);
        }
    }

    #[test]
    fn cycling_wraps() {
        assert_eq!(cycle(&["a", "b"], "b", "next"), "a");
        assert_eq!(cycle(&["a", "b"], "a", "prev"), "b");
        assert_eq!(cycle(&["a", "b"], "a", "b"), "b");
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
