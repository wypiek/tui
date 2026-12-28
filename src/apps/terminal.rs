//! A terminal window. Emulation is `alacritty_terminal`; this file connects it to
//! the desktop: drawing, input, selection, scrollback and titles.

use super::{App, Cursor, Cx, Mouse, Waker};
use crate::cmd::Cmd;
use crate::config::Config;
use crate::gfx::*;
use crate::keys::{CTRL, SHIFT, encode_key, encode_mouse};
use crate::render::CursorShape;
use crate::theme::Theme;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, CursorShape as VCursor, NamedColor, Rgb as VRgb};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

struct Shared {
    events: Mutex<Vec<Event>>,
    dirty: AtomicBool,
    wake: Waker,
}

impl Shared {
    /// Ask to be drawn again. The flag and the wake must always go together: a flag
    /// raised without one would silence every later wake until something else polls.
    fn mark(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }
}

#[derive(Clone)]
struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, e: Event) {
        match e {
            Event::Wakeup => {}
            Event::MouseCursorDirty => return,
            e => self.0.events.lock().unwrap().push(e),
        }
        self.0.mark();
    }
}

struct Size(i32, i32);

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.1.max(1) as usize
    }
    fn screen_lines(&self) -> usize {
        self.1.max(1) as usize
    }
    fn columns(&self) -> usize {
        self.0.max(2) as usize
    }
}

fn win_size(w: i32, h: i32) -> WindowSize {
    WindowSize { num_lines: h.max(1) as u16, num_cols: w.max(2) as u16, cell_width: 8, cell_height: 16 }
}

pub struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    tx: EventLoopSender,
    shared: Arc<Shared>,
    pid: u32,
    title: Option<String>,
    command: String,
    label: String,
    cursor: Option<Cursor>,
    size: (i32, i32),
    selecting: bool,
    exited: bool,
    /// Set for `run` windows, which stay open to show output after the command ends.
    hold: bool,
    exit_note: Option<String>,
    offset: usize,
    history: usize,
    /// Last motion cell reported to the program, to avoid repeats.
    last_motion: (i32, i32),
    job: Job,
    checked: f64,
    born: std::time::Instant,
}

/// What the shell is busy with, to say when it is done.
#[derive(Default)]
struct Job {
    /// The process group in front, its name, and when it was first seen.
    now: Option<(i32, String, f64)>,
    /// When the first of a row of commands began, and the longest of them so far.
    since: f64,
    longest: (f64, String),
    /// When the prompt was seen again.
    idle: Option<f64>,
}

impl Job {
    /// Take note of who is in front at `t`. Returns the name and length of work that is
    /// over, once the shell has been waiting for a moment: commands can follow each other.
    fn see(&mut self, front: Option<i32>, t: f64, name: impl Fn(i32) -> Option<String>) -> Option<(String, f64)> {
        if let Some((p, n, at)) = &mut self.now {
            if front == Some(*p) {
                // Shells start as themselves and then become the command.
                if t - *at < 3.0 && let Some(x) = name(*p) {
                    *n = x;
                }
                return None;
            }
            if t - *at >= self.longest.0 {
                self.longest = (t - *at, std::mem::take(n));
            }
            self.now = None;
            self.idle = Some(t);
        }
        if let Some(p) = front {
            if self.idle.take().is_none() {
                (self.since, self.longest) = (t, Default::default());
            }
            self.now = Some((p, name(p).unwrap_or_default(), t));
            return None;
        }
        let at = self.idle.filter(|at| t > *at)?;
        self.idle = None;
        Some((std::mem::take(&mut self.longest.1), at - self.since))
    }
}

/// What to call a command: its words, without folders and without the interpreter.
fn call(argv: &[String]) -> String {
    let base = |s: &str| s.rsplit('/').next().unwrap_or(s).trim_start_matches('-').to_string();
    let first = argv.first().map(|a| base(a)).unwrap_or_default();
    let runs = ["sh", "bash", "dash", "zsh", "node", "ruby", "perl"].contains(&&*first) || first.starts_with("python");
    let skip = (runs && argv.get(1).is_some_and(|a| !a.starts_with('-'))) as usize;
    let mut v: Vec<String> = argv.iter().skip(skip).cloned().collect();
    if let Some(f) = v.first_mut() {
        *f = base(f);
    }
    ellipsize(&v.join(" "), 32)
}

fn lasted(s: f64) -> String {
    match s.round() as u64 {
        s @ 0..60 => format!("{s} seconds"),
        s @ 60..3600 => format!("{} min {} s", s / 60, s % 60),
        s => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

pub struct Spawn {
    /// Shell command to run, or a login shell when empty.
    pub command: String,
    pub cwd: Option<PathBuf>,
    pub size: (i32, i32),
}

impl Terminal {
    pub fn spawn(s: Spawn, cfg: &Config, wake: Waker) -> std::io::Result<Terminal> {
        let shared = Arc::new(Shared { events: Mutex::default(), dirty: AtomicBool::new(false), wake });
        let l = Listener(shared.clone());
        let shell = if cfg.shell.is_empty() { std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into()) } else { cfg.shell.clone() };
        let args = if s.command.is_empty() { vec![] } else { vec!["-c".into(), s.command.clone()] };
        let mut env: std::collections::HashMap<String, String> =
            [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "tui"), ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"))]
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .into();
        env.insert("TUI_SOCKET".into(), crate::ipc::socket_path().display().to_string());
        let opts = tty::Options {
            shell: Some(tty::Shell::new(shell.clone(), args)),
            working_directory: s.cwd.filter(|d| d.is_dir()).or_else(|| Some(crate::cmd::home()).filter(|d| d.is_dir())),
            drain_on_exit: true,
            env,
        };
        let pty = tty::new(&opts, win_size(s.size.0, s.size.1), 0)?;
        let pid = pty.child().id();
        let conf = term::Config { scrolling_history: cfg.scrollback, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(conf, &Size(s.size.0, s.size.1), l.clone())));
        let el = EventLoop::new(term.clone(), l, pty, true, false)?;
        let tx = el.channel();
        drop(el.spawn());
        let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
        let label = if s.command.is_empty() { base(&shell) } else { base(s.command.split_whitespace().next().unwrap_or("")) };
        Ok(Terminal {
            term,
            tx,
            shared,
            pid,
            title: None,
            command: s.command.clone(),
            label,
            cursor: None,
            size: s.size,
            selecting: false,
            exited: false,
            hold: !s.command.is_empty(),
            exit_note: None,
            offset: 0,
            history: 0,
            last_motion: (-1, -1),
            job: Job::default(),
            checked: 0.0,
            born: std::time::Instant::now(),
        })
    }

    fn write(&self, b: Vec<u8>) {
        if !b.is_empty() && !self.exited {
            let _ = self.tx.send(Msg::Input(b.into()));
        }
    }

    fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    fn point(&self, x: i32, y: i32) -> (Point, Side) {
        let off = self.term.lock().grid().display_offset() as i32;
        let x = x.clamp(0, self.size.0 - 1);
        (Point::new(Line(y.clamp(0, self.size.1 - 1) - off), Column(x as usize)), Side::Left)
    }

    fn redraw(&self) {
        self.shared.mark();
    }

    /// The process group in the foreground, if it is not the shell itself.
    fn front(&self) -> Option<i32> {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", self.pid)).ok()?;
        let f: Vec<&str> = stat.get(stat.rfind(')')? + 1..)?.split_whitespace().collect();
        let fg: i32 = f.get(5)?.parse().ok()?;
        if fg <= 0 || fg as u32 == self.pid {
            return None;
        }
        Some(fg)
    }

    fn foreground(&self) -> Option<String> {
        Some(std::fs::read_to_string(format!("/proc/{}/comm", self.front()?)).ok()?.trim().to_string())
    }

    /// Say so when a long command ends while you are looking at something else.
    fn watch(&mut self, cx: &mut Cx) {
        if self.hold || self.exited || cx.t - self.checked < 0.4 {
            return;
        }
        self.checked = cx.t;
        let name = |p: i32| {
            let b = std::fs::read(format!("/proc/{p}/cmdline")).ok()?;
            let v: Vec<String> = b.split(|c| *c == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
            Some(call(&v)).filter(|s| !s.is_empty())
        };
        if let Some((what, took)) = self.job.see(self.front(), cx.t, name)
            && !cx.focused && cx.config.notify_after > 0 && took >= cx.config.notify_after as f64 {
                cx.toast(&format!("{what} is done"), &format!("It took {}. Click to go there", lasted(took)));
            }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
    }
}

fn dim(c: Rgb, bg: Rgb) -> Rgb {
    c.mix(bg, 0.4)
}

fn resolve(c: Color, th: &Theme, over: &term::color::Colors) -> Rgb {
    let custom = |i: usize| over[i].map(|c| Rgb(c.r, c.g, c.b));
    match c {
        Color::Spec(c) => Rgb(c.r, c.g, c.b),
        Color::Indexed(i) => custom(i as usize).unwrap_or_else(|| th.indexed(i)),
        Color::Named(n) => custom(n as usize).unwrap_or_else(|| match n {
            NamedColor::Background => th.bg,
            NamedColor::Foreground | NamedColor::BrightForeground => th.text,
            NamedColor::Cursor => th.accent,
            NamedColor::DimForeground => dim(th.text, th.bg),
            n if (n as usize) < 16 => th.ansi[n as usize],
            n => dim(th.ansi[(n as usize).saturating_sub(NamedColor::DimBlack as usize) % 8], th.bg),
        }),
    }
}

impl App for Terminal {
    fn title(&self) -> String {
        self.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| self.label.clone())
    }
    fn icon(&self) -> &'static str {
        ">_"
    }
    fn size(&self) -> (i32, i32) {
        self.size
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        let term = self.term.lock();
        let c = term.renderable_content();
        let off = c.display_offset as i32;
        let block_cursor = c.cursor.point;
        for cell in c.display_iter {
            let (x, y) = (cell.point.column.0 as i32, cell.point.line.0 + off);
            if x >= b.w || y >= b.h || cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let (mut fg, mut bg) = (cell.fg, cell.bg);
            // Bold text in the base palette is conventionally drawn bright.
            if cell.flags.contains(Flags::BOLD)
                && let Color::Named(n) = fg
                    && (n as usize) < 8 {
                        fg = Color::Indexed(n as u8 + 8);
                    }
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            let (mut f, mut g) = (resolve(fg, th, c.colors), resolve(bg, th, c.colors));
            if cell.flags.contains(Flags::DIM) {
                f = dim(f, g);
            }
            if cell.flags.contains(Flags::HIDDEN) {
                f = g;
            }
            if c.selection.is_some_and(|s| s.contains(cell.point)) {
                g = th.sel;
                f = if f.dist(g) < 9000 { th.text } else { f };
            }
            let mut st = Style::fg(f).on(g);
            for (fl, a) in [(Flags::BOLD, attr::BOLD), (Flags::ITALIC, attr::ITALIC), (Flags::STRIKEOUT, attr::STRIKE)] {
                if cell.flags.contains(fl) {
                    st.attrs |= a;
                }
            }
            if cell.flags.intersects(Flags::ALL_UNDERLINES) || cell.hyperlink().is_some() {
                st.attrs |= attr::UNDERLINE;
            }
            b.put(x, y, if cell.c == '\t' { ' ' } else { cell.c }, st);
        }
        let shape = match c.cursor.shape {
            VCursor::Beam => CursorShape::Bar,
            VCursor::Underline => CursorShape::Underline,
            _ => CursorShape::Block,
        };
        let cy = block_cursor.line.0 + off;
        self.cursor = (c.cursor.shape != VCursor::Hidden && !self.exited && cy < b.h).then_some((block_cursor.column.0 as i32, cy, shape));
        let hist = term.grid().history_size();
        drop(term);
        self.offset = off as usize;
        self.history = hist;
        if !cx.focused
            && let Some((x, y, _)) = self.cursor {
                b.tint(Rect::new(x, y, 1, 1), th.border);
            }
        if off > 0 {
            let total = hist + b.h as usize;
            b.scrollbar(b.w - 1, 0, b.h, hist - off as usize, b.h as usize, total, th.border, th.accent);
            let s = format!(" {off} lines up ");
            b.text_right(b.w - 2, 0, &s, Style::fg(th.on(th.accent)).on(th.accent));
        }
        if let Some(n) = &self.exit_note {
            let y = b.h - 1;
            b.fill(Rect::new(0, y, b.w, 1), th.surface);
            b.text_max(1, y, b.w - 2, n, Style::fg(th.muted).on(th.surface));
        }
    }

    fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        if self.exited {
            if matches!(k.code, KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char(' ')) {
                *cx.close = true;
            }
            return;
        }
        let page = (self.size.1 - 2).max(1);
        let alt_screen = self.mode().contains(TermMode::ALT_SCREEN);
        if k.modifiers == SHIFT && !alt_screen {
            let s = match k.code {
                KeyCode::PageUp => Some(Scroll::Delta(page)),
                KeyCode::PageDown => Some(Scroll::Delta(-page)),
                KeyCode::Home => Some(Scroll::Top),
                KeyCode::End => Some(Scroll::Bottom),
                KeyCode::Up => Some(Scroll::Delta(1)),
                KeyCode::Down => Some(Scroll::Delta(-1)),
                _ => None,
            };
            if let Some(s) = s {
                self.term.lock().scroll_display(s);
                return self.redraw();
            }
        }
        if k.modifiers.contains(CTRL | SHIFT) {
            match k.code {
                KeyCode::Char('c' | 'C') => {
                    if let Some(s) = self.term.lock().selection_to_string() {
                        cx.cmd(Cmd::Copy(s));
                    }
                    return;
                }
                KeyCode::Char('v' | 'V') => return cx.cmd(Cmd::Paste),
                _ => {}
            }
        }
        if k.modifiers == SHIFT && k.code == KeyCode::Insert {
            return cx.cmd(Cmd::Paste);
        }
        let bytes = encode_key(&k, self.mode());
        if !bytes.is_empty() {
            {
                let mut t = self.term.lock();
                t.selection = None;
                if t.grid().display_offset() > 0 {
                    t.scroll_display(Scroll::Bottom);
                }
            }
            self.redraw();
            self.write(bytes);
        }
    }

    fn mouse(&mut self, m: Mouse, cx: &mut Cx) {
        let mode = self.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !m.mods.contains(SHIFT) && !self.selecting {
            if matches!(m.kind, MouseEventKind::Moved | MouseEventKind::Drag(_)) {
                if self.last_motion == (m.x, m.y) {
                    return;
                }
                self.last_motion = (m.x, m.y);
            }
            if let Some(b) = encode_mouse(m.kind, m.x, m.y, m.mods, mode) {
                self.write(b);
            }
            return;
        }
        match m.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = m.kind == MouseEventKind::ScrollUp;
                if mode.contains(TermMode::ALT_SCREEN) {
                    if mode.contains(TermMode::ALTERNATE_SCROLL) {
                        let k = KeyEvent::new(if up { KeyCode::Up } else { KeyCode::Down }, crossterm::event::KeyModifiers::NONE);
                        self.write(encode_key(&k, mode).repeat(3));
                    }
                } else {
                    self.term.lock().scroll_display(Scroll::Delta(if up { 3 } else { -3 }));
                    self.redraw();
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let (p, side) = self.point(m.x, m.y);
                let ty = match m.clicks {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ if m.mods.contains(CTRL) => SelectionType::Block,
                    _ => SelectionType::Simple,
                };
                self.term.lock().selection = Some(Selection::new(ty, p, side));
                self.selecting = true;
                self.redraw();
            }
            MouseEventKind::Drag(MouseButton::Left) if self.selecting => {
                if m.y < 0 {
                    self.term.lock().scroll_display(Scroll::Delta(1));
                } else if m.y >= self.size.1 {
                    self.term.lock().scroll_display(Scroll::Delta(-1));
                }
                let (p, _) = self.point(m.x, m.y);
                if let Some(s) = self.term.lock().selection.as_mut() {
                    s.update(p, Side::Right);
                }
                self.redraw();
            }
            MouseEventKind::Up(MouseButton::Left) if self.selecting => {
                self.selecting = false;
                let mut t = self.term.lock();
                match t.selection_to_string().filter(|s| !s.is_empty()) {
                    Some(s) if cx.config.copy_on_select => cx.cmd(Cmd::Copy(s)),
                    Some(_) => {}
                    None => t.selection = None,
                }
                drop(t);
                self.redraw();
            }
            MouseEventKind::Down(MouseButton::Middle) => cx.cmd(Cmd::Paste),
            _ => {}
        }
    }

    fn paste(&mut self, s: &str, _cx: &mut Cx) {
        if self.mode().contains(TermMode::BRACKETED_PASTE) {
            // Strip the terminator so pasted text cannot break out of the bracket.
            let s = s.replace("\x1b[201~", "").replace('\x1b', "");
            self.write(format!("\x1b[200~{s}\x1b[201~").into_bytes());
        } else {
            self.write(s.replace("\r\n", "\r").replace('\n', "\r").replace('\x1b', "").into_bytes());
        }
    }

    fn resize(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(2), h.max(1));
        if self.size != (w, h) {
            self.size = (w, h);
            self.term.lock().resize(Size(w, h));
            let _ = self.tx.send(Msg::Resize(win_size(w, h)));
            self.redraw();
        }
    }

    fn focus(&mut self, on: bool) {
        self.term.lock().is_focused = on;
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if on { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
        self.redraw();
    }

    fn poll(&mut self, cx: &mut Cx) -> bool {
        let dirty = self.shared.dirty.swap(false, Ordering::AcqRel);
        let events = std::mem::take(&mut *self.shared.events.lock().unwrap());
        for e in events {
            match e {
                Event::Title(t) => self.title = Some(t.chars().filter(|c| !c.is_control()).collect()),
                Event::ResetTitle => self.title = None,
                Event::PtyWrite(s) => self.write(s.into_bytes()),
                Event::ClipboardStore(_, s) => cx.cmd(Cmd::Copy(s)),
                // Reading the clipboard is refused: any program or remote host could ask.
                Event::ClipboardLoad(..) => {}
                Event::ColorRequest(i, f) => {
                    let c = match i {
                        0..=255 => cx.theme.indexed(i as u8),
                        257 => cx.theme.bg,
                        258 => cx.theme.accent,
                        _ => cx.theme.text,
                    };
                    self.write(f(VRgb { r: c.0, g: c.1, b: c.2 }).into_bytes());
                }
                Event::TextAreaSizeRequest(f) => self.write(f(win_size(self.size.0, self.size.1)).into_bytes()),
                Event::Bell if !cx.focused => {
                    let t = self.title();
                    cx.toast("Bell", &t);
                }
                Event::ChildExit(st) => {
                    self.exited = true;
                    if self.hold {
                        let took = self.born.elapsed().as_secs_f64();
                        if !cx.focused && cx.config.notify_after > 0 && took >= cx.config.notify_after as f64 {
                            let how = match st.code() { Some(0) => "is done", Some(_) => "failed", None => "was stopped" };
                            cx.toast(&format!("{} {how}", ellipsize(&self.command, 32)), &format!("It took {}. Click to go there", lasted(took)));
                        }
                        self.exit_note = Some(match st.code() {
                            Some(0) => "Finished. Press Enter to close.".into(),
                            Some(127) => "Command not found. Press Enter to close.".into(),
                            Some(c) => format!("Exited with status {c}. Press Enter to close."),
                            None => "Stopped by a signal. Press Enter to close.".into(),
                        });
                    } else {
                        *cx.close = true;
                    }
                }
                Event::Exit if !self.hold => *cx.close = true,
                _ => {}
            }
        }
        self.watch(cx);
        dirty
    }

    fn unsaved(&self) -> Option<String> {
        if self.exited {
            return None;
        }
        self.foreground().map(|p| format!("{p} is still running here. Close anyway?"))
    }

    fn menu(&mut self, _x: i32, _y: i32) -> Vec<(String, Cmd)> {
        let mut m = vec![];
        if let Some(s) = self.term.lock().selection_to_string().filter(|s| !s.is_empty()) {
            m.push(("Copy".into(), Cmd::Copy(s)));
        }
        m.push(("Paste".into(), Cmd::Paste));
        if let Some(d) = self.cwd() {
            m.push(("New terminal here".into(), Cmd::RunIn(String::new(), d.clone())));
            m.push(("Show folder in Files".into(), Cmd::OpenPath(d)));
        }
        m
    }

    fn grabs_mouse(&self) -> bool {
        self.mode().intersects(TermMode::MOUSE_MODE)
    }

    fn cwd(&self) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{}/cwd", self.pid)).ok().filter(|p| p.is_dir())
    }

    fn saved(&self) -> Option<super::Saved> {
        if self.exited {
            return None;
        }
        Some(super::Saved { command: Some(self.command.clone()).filter(|c| !c.is_empty()), ..super::Saved::new("terminal", self.cwd()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_row_of_commands_counts_as_one() {
        let mut j = Job::default();
        let name = |p: i32| Some(format!("job{p}"));
        assert_eq!(j.see(None, 0.0, name), None);
        for (front, t) in [(Some(7), 1.0), (Some(7), 5.0), (Some(8), 6.0), (Some(8), 21.0), (None, 22.0), (Some(9), 22.5), (Some(9), 23.0), (None, 24.0)] {
            assert_eq!(j.see(front, t, name), None, "{t}");
        }
        assert_eq!(j.see(None, 24.5, name), Some(("job8".into(), 23.0)));
        assert_eq!(j.see(None, 25.0, name), None);
        // The next one starts from nothing.
        j.see(Some(10), 30.0, name);
        j.see(None, 31.0, name);
        assert_eq!(j.see(None, 32.0, name), Some(("job10".into(), 1.0)));
    }

    #[test]
    fn commands_are_called_what_you_typed() {
        let c = |s: &str| call(&s.split(' ').map(String::from).collect::<Vec<_>>());
        assert_eq!(c("/usr/bin/cargo build --release"), "cargo build --release");
        assert_eq!(c("node /usr/bin/npm run build"), "npm run build");
        assert_eq!(c("python3 -m http.server"), "python3 -m http.server");
        assert_eq!(c("/bin/bash ./x.sh"), "x.sh");
        assert_eq!(lasted(134.2), "2 min 14 s");
    }

    #[test]
    fn output_after_a_redraw_still_wakes_the_desktop() {
        let n = Arc::new(AtomicUsize::new(0));
        let c = n.clone();
        let wake: Waker = Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        let s = Spawn { command: "read x; echo $x".into(), cwd: None, size: (40, 5) };
        let t = Terminal::spawn(s, &Config::default(), wake).unwrap();
        // A redraw request is itself a wake, so the flag never blocks the next one.
        t.redraw();
        assert!(n.load(Ordering::SeqCst) >= 1);
        t.shared.dirty.store(false, Ordering::SeqCst);
        let before = n.load(Ordering::SeqCst);
        t.write(b"hi\r".to_vec());
        for _ in 0..200 {
            if n.load(Ordering::SeqCst) > before {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("program output did not wake the desktop");
    }
}
