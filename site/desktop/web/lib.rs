//! The desktop, driven by a page instead of a terminal. JavaScript calls these
//! functions, then reads the finished cells straight from memory.
#![allow(dead_code, unused_imports)]

mod apps;
mod auth;
mod cmd;
mod config;
mod games;
mod gfx;
mod hole;
mod icons;
mod keep;
mod keys;
mod music;
mod picture;
mod render;
mod runner;
mod session;
mod shell;
mod steam;
mod syntax;
mod sys;
mod theme;
mod ui;
mod update;
mod wallpaper;
mod web;
mod widget;

use crossterm::event::*;
use shell::{Desktop, Msg};
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, channel};

struct Page {
    desk: Desktop,
    rx: Receiver<Msg>,
    samples: u64,
    next: std::time::Instant,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
    /// Text handed over by the page.
    static TEXT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static SCENE: RefCell<(wallpaper::Wallpaper, Option<gfx::Buffer>, Vec<u32>)> = RefCell::new((Default::default(), None, vec![]));
}

fn with<R: Default>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with_borrow_mut(|p| p.as_mut().map(f).unwrap_or_default())
}

fn text() -> String {
    TEXT.with_borrow_mut(|t| String::from_utf8_lossy(&std::mem::take(t)).into_owned())
}

/// Room for `n` bytes of UTF-8, read by the next call that wants text.
#[unsafe(no_mangle)]
pub extern "C" fn text_buf(n: usize) -> *mut u8 {
    TEXT.with_borrow_mut(|t| {
        t.clear();
        t.resize(n, 0);
        t.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn start(w: i32, h: i32) {
    let (tx, rx) = channel();
    let desk = shell::start(Default::default(), (w, h), tx, vec![], false);
    PAGE.set(Some(Page { desk, rx, samples: sys::HISTORY as u64, next: std::time::Instant::now() }));
}

/// Do what is due. Returns a frame counter, which changes when there is a new picture.
#[unsafe(no_mangle)]
pub extern "C" fn turn() -> u32 {
    with(|p| {
        let now = std::time::Instant::now();
        if now >= p.next {
            p.next = now + std::time::Duration::from_millis(1500);
            p.samples += 1;
            p.desk.sys.sample(p.samples);
            let _ = p.desk.tx.send(Msg::Wake);
        }
        while let Ok(m) = p.rx.try_recv() {
            p.desk.handle(m);
        }
        let _ = p.desk.turn();
        p.desk.rend.frames
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ended() -> bool {
    with(|p| p.desk.quit)
}

#[unsafe(no_mangle)]
pub extern "C" fn cells() -> *const u32 {
    PAGE.with_borrow(|p| p.as_ref().map_or(std::ptr::null(), |p| p.desk.rend.cells.as_ptr()))
}

/// x, y and shape in one number, or -1 when hidden.
#[unsafe(no_mangle)]
pub extern "C" fn cursor() -> i32 {
    PAGE.with_borrow(|p| p.as_ref().and_then(|p| p.desk.rend.cursor).map_or(-1, |(x, y, s)| (s as i32) << 24 | y << 12 | x))
}

/// Twelve colours of the current theme.
#[unsafe(no_mangle)]
pub extern "C" fn palette() -> *const u32 {
    PAGE.with_borrow(|p| p.as_ref().map_or(std::ptr::null(), |p| p.desk.rend.theme.as_ptr()))
}

#[unsafe(no_mangle)]
pub extern "C" fn resize(w: u16, h: u16) {
    with(|p| p.desk.handle(Msg::Input(Event::Resize(w, h))));
}

/// Codes below 0x110000 are characters; the rest are the named keys, in the page's order.
#[unsafe(no_mangle)]
pub extern "C" fn key(code: u32, mods: u8) {
    use KeyCode::*;
    const NAMED: [KeyCode; 14] = [Enter, Esc, Backspace, Tab, BackTab, Left, Right, Up, Down, Home, End, PageUp, PageDown, Delete];
    let c = match code {
        0..0x110000 => match char::from_u32(code) {
            Some(c) => Char(c),
            None => return,
        },
        0x120000.. => F((code - 0x120000) as u8),
        _ => match NAMED.get((code - 0x110000) as usize) {
            Some(k) => *k,
            None => return,
        },
    };
    with(|p| p.desk.handle(Msg::Input(Event::Key(KeyEvent::new(c, KeyModifiers::from_bits_truncate(mods))))));
}

/// 0 move, 1 down, 2 up, 3 drag, 4 wheel up, 5 wheel down.
#[unsafe(no_mangle)]
pub extern "C" fn mouse(kind: u8, button: u8, x: u16, y: u16, mods: u8) {
    let b = [MouseButton::Left, MouseButton::Middle, MouseButton::Right][button.min(2) as usize];
    let kind = match kind {
        0 => MouseEventKind::Moved,
        1 => MouseEventKind::Down(b),
        2 => MouseEventKind::Up(b),
        3 => MouseEventKind::Drag(b),
        4 => MouseEventKind::ScrollUp,
        _ => MouseEventKind::ScrollDown,
    };
    with(|p| p.desk.handle(Msg::Input(Event::Mouse(MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::from_bits_truncate(mods) }))));
}

#[unsafe(no_mangle)]
pub extern "C" fn paste() {
    let s = text();
    with(|p| p.desk.handle(Msg::Input(Event::Paste(s))));
}

/// Run a `tui ctl` command. Returns whether it was understood.
#[unsafe(no_mangle)]
pub extern "C" fn ctl() -> bool {
    let s = text();
    let (tx, rx) = channel();
    with(|p| p.desk.handle(Msg::Ipc(s.split('\u{1f}').map(String::from).collect(), tx)));
    rx.try_recv().is_ok_and(|r| r.is_ok())
}

/// Draw one scene on its own: "theme scene" from the text buffer, at `t` seconds.
#[unsafe(no_mangle)]
pub extern "C" fn scene(w: i32, h: i32, t: f32, pan: f32) -> *const u32 {
    let s = text();
    let (th, name) = s.split_once(' ').unwrap_or(("dusk", &s));
    let th = theme::get(th);
    SCENE.with_borrow_mut(|(wp, b, out)| {
        let b = b.get_or_insert_with(|| gfx::Buffer::new(w, h));
        if (b.w, b.h) != (w, h) {
            *b = gfx::Buffer::new(w, h);
        }
        wp.render(name, b, t, &th, pan);
        out.clear();
        let pack = |c: gfx::Rgb, a: u8| c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16 | (a as u32) << 24;
        out.extend(b.cells.iter().flat_map(|c| [c.ch as u32, pack(c.fg, c.attrs), pack(c.bg, 0)]));
        out.as_ptr()
    })
}
