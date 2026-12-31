//! Built-in applications and the interface they share.

pub mod calculator;
pub mod calendar;
pub mod editor;
pub mod files;
pub mod games;
pub mod help;
pub mod monitor;
pub mod orbit;
pub mod settings;
pub mod snake;
pub mod terminal;
pub mod themer;
pub mod viewer;

use crate::cmd::Cmd;
use crate::config::Config;
use crate::gfx::Buffer;
use crate::render::CursorShape;
use crate::session::Saved;
use crate::sys::Sys;
use crate::theme::Theme;
use crossterm::event::{KeyEvent, KeyModifiers, MouseEventKind};
use std::sync::Arc;

pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// What an app can see and do while handling an event or drawing.
pub struct Cx<'a> {
    pub theme: &'a Theme,
    pub config: &'a Config,
    pub sys: &'a Sys,
    pub clipboard: &'a str,
    pub focused: bool,
    /// On the bare console, with its few colours and characters.
    pub console: bool,
    /// Seconds since start, for animation.
    pub t: f64,
    pub cmds: &'a mut Vec<Cmd>,
    pub close: &'a mut bool,
}

impl Cx<'_> {
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }
    pub fn toast(&mut self, title: &str, body: &str) {
        self.cmds.push(Cmd::Notify { title: title.into(), body: body.into(), urgent: false });
    }
    pub fn alert(&mut self, title: &str, body: &str) {
        self.cmds.push(Cmd::Notify { title: title.into(), body: body.into(), urgent: true });
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mouse {
    pub kind: MouseEventKind,
    pub x: i32,
    pub y: i32,
    pub mods: KeyModifiers,
    /// 1 for a single click, 2 for a double, 3 for a triple.
    pub clicks: u8,
}

pub type Cursor = (i32, i32, CursorShape);

pub trait App {
    fn title(&self) -> String;
    fn icon(&self) -> &'static str;
    /// Preferred content size in cells.
    fn size(&self) -> (i32, i32) {
        (80, 24)
    }
    fn render(&mut self, b: &mut Buffer, cx: &mut Cx);
    fn cursor(&self) -> Option<Cursor> {
        None
    }
    fn key(&mut self, k: KeyEvent, cx: &mut Cx);
    fn mouse(&mut self, _m: Mouse, _cx: &mut Cx) {}
    fn paste(&mut self, _s: &str, _cx: &mut Cx) {}
    fn resize(&mut self, _w: i32, _h: i32) {}
    fn focus(&mut self, _on: bool) {}
    /// Called whenever something woke the desktop. Return true to be redrawn.
    fn poll(&mut self, _cx: &mut Cx) -> bool {
        false
    }
    /// Frames per second wanted right now, 0 when still.
    fn fps(&self) -> u32 {
        0
    }
    /// A reason to ask before closing.
    fn unsaved(&self) -> Option<String> {
        None
    }
    /// Entries for the right-click menu.
    fn menu(&mut self, _x: i32, _y: i32) -> Vec<(String, Cmd)> {
        vec![]
    }
    /// True when the program inside wants raw mouse events, right-clicks included.
    fn grabs_mouse(&self) -> bool {
        false
    }
    /// The file this window shows, so opening it again finds the window.
    fn file(&self) -> Option<&std::path::Path> {
        None
    }
    /// How to open this window again next time, if that makes sense.
    fn saved(&self) -> Option<Saved> {
        None
    }
    /// Directory a new terminal should start in.
    fn cwd(&self) -> Option<std::path::PathBuf> {
        None
    }
}

pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// Two cells wide.
    pub icon: &'static str,
}

pub const BUILTIN: &[Builtin] = &[
    Builtin { id: "terminal", name: "Terminal", desc: "A shell in a window", icon: ">_" },
    Builtin { id: "files", name: "Files", desc: "Browse, preview and organise files", icon: "~/" },
    Builtin { id: "editor", name: "Editor", desc: "Write text and code", icon: "≡/" },
    Builtin { id: "monitor", name: "Monitor", desc: "Processor, memory and processes", icon: "▂▆" },
    Builtin { id: "calendar", name: "Calendar", desc: "Month view and clock", icon: "31" },
    Builtin { id: "calculator", name: "Calculator", desc: "Expressions, history and variables", icon: "+=" },
    Builtin { id: "settings", name: "Settings", desc: "Themes, wallpaper and behaviour", icon: "╧╤" },
    Builtin { id: "themes", name: "Theme maker", desc: "Make a theme of your own, or change one", icon: "%%" },
    Builtin { id: "games", name: "Games", desc: "Your Steam library and other games", icon: "+:" },
    Builtin { id: "orbit", name: "Orbit", desc: "Circle a black hole, catch sparks, stay out", icon: "@." },
    Builtin { id: "snake", name: "Snake", desc: "Eat, grow, do not bite yourself", icon: "~o" },
    Builtin { id: "help", name: "Help", desc: "Getting started and every shortcut", icon: " ?" },
];

/// The best score so far in one of our own games.
pub fn best(game: &str) -> u32 {
    std::fs::read_to_string(crate::config::state_dir().join(game)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

pub fn save_best(game: &str, n: u32) {
    let d = crate::config::state_dir();
    let _ = std::fs::create_dir_all(&d);
    let _ = std::fs::write(d.join(game), n.to_string());
}

/// Create a built-in app that needs no arguments. `terminal` is made by the shell.
pub fn create(id: &str, wake: &Waker) -> Option<Box<dyn App>> {
    Some(match id {
        "files" => Box::new(files::Files::new(crate::cmd::home(), wake.clone())),
        "editor" => Box::new(editor::Editor::empty()),
        "monitor" => Box::new(monitor::Monitor::new()),
        "calendar" => Box::new(calendar::Calendar::new()),
        "calculator" => Box::new(calculator::Calculator::new()),
        "settings" => Box::new(settings::Settings::new()),
        "widgets" => Box::new(settings::Settings::bar()),
        "themes" => Box::new(themer::Themer::new()),
        "games" => Box::new(games::Games::new(wake.clone())),
        "orbit" => Box::new(orbit::Orbit::new()),
        "snake" => Box::new(snake::Snake::new()),
        "help" => Box::new(help::Help::new(0)),
        "keys" => Box::new(help::Help::new(1)),
        _ => return None,
    })
}
