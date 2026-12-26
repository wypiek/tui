//! Key names for bindings, and encoding of keys and mouse events for programs
//! running inside terminal windows.

use alacritty_terminal::term::TermMode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

pub const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
pub const CTRL: KeyModifiers = KeyModifiers::CONTROL;
pub const ALT: KeyModifiers = KeyModifiers::ALT;
pub const SUPER: KeyModifiers = KeyModifiers::SUPER;

/// A key press reduced to a comparable form.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Chord {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

impl Chord {
    pub fn parse(s: &str) -> Option<Chord> {
        let mut mods = KeyModifiers::NONE;
        let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
        // "ctrl++" means the plus key.
        if s.ends_with("++") || s == "+" {
            parts.retain(|p| !p.is_empty());
            parts.push("+");
        }
        let key = parts.pop()?;
        for p in parts {
            mods |= match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => CTRL,
                "alt" | "meta" => ALT,
                "shift" => SHIFT,
                "super" | "win" | "cmd" => SUPER,
                _ => return None,
            };
        }
        let lower = key.to_ascii_lowercase();
        let code = match lower.as_str() {
            "enter" | "return" => KeyCode::Enter,
            "tab" => KeyCode::Tab,
            "space" => KeyCode::Char(' '),
            "esc" | "escape" => KeyCode::Esc,
            "backspace" => KeyCode::Backspace,
            "delete" | "del" => KeyCode::Delete,
            "insert" => KeyCode::Insert,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" => KeyCode::PageUp,
            "pagedown" => KeyCode::PageDown,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "print" => KeyCode::PrintScreen,
            _ => {
                let mut it = key.chars();
                let c = it.next()?;
                if it.as_str().is_empty() {
                    KeyCode::Char(c)
                } else {
                    KeyCode::F(lower.strip_prefix('f')?.parse().ok().filter(|n| (1..=24).contains(n))?)
                }
            }
        };
        Some(Chord { code, mods }.canon())
    }

    pub fn of(k: &KeyEvent) -> Chord {
        Chord { code: k.code, mods: k.modifiers & (SHIFT | CTRL | ALT | SUPER) }.canon()
    }

    /// Terminals report the same press in different ways; settle on one.
    fn canon(mut self) -> Chord {
        if self.code == KeyCode::BackTab {
            self.code = KeyCode::Tab;
            self.mods |= SHIFT;
        }
        if self.code == KeyCode::Null {
            self.code = KeyCode::Char(' ');
            self.mods |= CTRL;
        }
        if let KeyCode::Char(c) = self.code {
            if c.is_ascii_uppercase() {
                self.code = KeyCode::Char(c.to_ascii_lowercase());
                self.mods |= SHIFT;
            } else if let Some(i) = "!@#$%^&*(".find(c) {
                // Shifted digits on a US layout, sent by terminals without the kitty protocol.
                if self.mods.contains(ALT) {
                    self.code = KeyCode::Char((b'1' + i as u8) as char);
                    self.mods |= SHIFT;
                }
            } else if !c.is_ascii_alphanumeric() && c != ' ' {
                // Which symbols need shift depends on the layout.
                self.mods -= SHIFT;
            }
        }
        self
    }

    pub fn label(&self) -> String {
        let mut s = String::new();
        for (m, n) in [(SUPER, "Super+"), (CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
            if self.mods.contains(m) {
                s.push_str(n);
            }
        }
        match self.code {
            KeyCode::Char(' ') => s.push_str("Space"),
            KeyCode::Char(c) => s.extend(c.to_uppercase()),
            KeyCode::Left => s.push('←'),
            KeyCode::Right => s.push('→'),
            KeyCode::Up => s.push('↑'),
            KeyCode::Down => s.push('↓'),
            KeyCode::F(n) => s.push_str(&format!("F{n}")),
            KeyCode::PageUp => s.push_str("PgUp"),
            KeyCode::PageDown => s.push_str("PgDn"),
            c => s.push_str(&format!("{c:?}")),
        }
        s
    }
}

fn mod_param(m: KeyModifiers) -> u8 {
    1 + m.contains(SHIFT) as u8 + 2 * m.contains(ALT) as u8 + 4 * m.contains(CTRL) as u8
}

/// Bytes an xterm would send for this key.
pub fn encode_key(k: &KeyEvent, mode: TermMode) -> Vec<u8> {
    let m = k.modifiers;
    let p = mod_param(m);
    let app = mode.contains(TermMode::APP_CURSOR);
    let csi = |f: char| -> Vec<u8> {
        if p > 1 {
            format!("\x1b[1;{p}{f}").into_bytes()
        } else if app {
            format!("\x1bO{f}").into_bytes()
        } else {
            format!("\x1b[{f}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if p > 1 { format!("\x1b[{n};{p}~").into_bytes() } else { format!("\x1b[{n}~").into_bytes() }
    };
    let esc = |mut v: Vec<u8>| -> Vec<u8> {
        if m.contains(ALT) {
            v.insert(0, 0x1b);
        }
        v
    };
    match k.code {
        KeyCode::Up => csi('A'),
        KeyCode::Down => csi('B'),
        KeyCode::Right => csi('C'),
        KeyCode::Left => csi('D'),
        KeyCode::Home => csi('H'),
        KeyCode::End => csi('F'),
        KeyCode::Insert => tilde(2),
        KeyCode::Delete => tilde(3),
        KeyCode::PageUp => tilde(5),
        KeyCode::PageDown => tilde(6),
        KeyCode::F(n @ 1..=4) => {
            let f = (b'P' + n - 1) as char;
            if p > 1 { format!("\x1b[1;{p}{f}").into_bytes() } else { format!("\x1bO{f}").into_bytes() }
        }
        KeyCode::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]),
        KeyCode::Enter => esc(vec![b'\r']),
        KeyCode::Tab if m.contains(SHIFT) => b"\x1b[Z".to_vec(),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Tab => esc(vec![b'\t']),
        KeyCode::Esc => esc(vec![0x1b]),
        KeyCode::Backspace => esc(vec![if m.contains(CTRL) { 0x08 } else { 0x7f }]),
        KeyCode::Null => vec![0],
        KeyCode::Char(c) => {
            if m.contains(CTRL) {
                let b = match c.to_ascii_lowercase() {
                    c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
                    ' ' | '@' | '2' => Some(0),
                    '[' | '3' => Some(0x1b),
                    '\\' | '4' => Some(0x1c),
                    ']' | '5' => Some(0x1d),
                    '^' | '6' => Some(0x1e),
                    '_' | '/' | '7' | '-' => Some(0x1f),
                    '?' | '8' => Some(0x7f),
                    _ => None,
                };
                if let Some(b) = b {
                    return esc(vec![b]);
                }
            }
            esc(c.to_string().into_bytes())
        }
        _ => vec![],
    }
}

/// Mouse report for a program that asked for one, with cell coordinates from 0.
pub fn encode_mouse(kind: MouseEventKind, x: i32, y: i32, mods: KeyModifiers, mode: TermMode) -> Option<Vec<u8>> {
    let btn = |b: MouseButton| match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (mut code, release) = match kind {
        MouseEventKind::Down(b) => (btn(b), false),
        MouseEventKind::Up(b) => (btn(b), true),
        MouseEventKind::Drag(b) if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => (btn(b) + 32, false),
        MouseEventKind::Moved if mode.contains(TermMode::MOUSE_MOTION) => (35, false),
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
        _ => return None,
    };
    code += 4 * mods.contains(SHIFT) as i32 + 8 * mods.contains(ALT) as i32 + 16 * mods.contains(CTRL) as i32;
    if mode.contains(TermMode::SGR_MOUSE) {
        let f = if release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{};{}{f}", x + 1, y + 1).into_bytes());
    }
    if x > 222 || y > 222 {
        return None;
    }
    let code = if release { 3 } else { code };
    Some(vec![0x1b, b'[', b'M', 32 + code as u8, 33 + x as u8, 33 + y as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    #[test]
    fn chords_parse_and_match_terminal_quirks() {
        assert_eq!(Chord::parse("ctrl+space"), Some(Chord::of(&k(KeyCode::Null, KeyModifiers::NONE))));
        assert_eq!(Chord::parse("ctrl+space"), Some(Chord::of(&k(KeyCode::Char(' '), CTRL))));
        assert_eq!(Chord::parse("alt+shift+tab"), Some(Chord::of(&k(KeyCode::BackTab, ALT | SHIFT))));
        assert_eq!(Chord::parse("alt+shift+2"), Some(Chord::of(&k(KeyCode::Char('@'), ALT))));
        assert_eq!(Chord::parse("alt+shift+q"), Some(Chord::of(&k(KeyCode::Char('Q'), ALT))));
        assert_eq!(Chord::parse("alt+?"), Some(Chord::of(&k(KeyCode::Char('?'), ALT | SHIFT))));
        assert_eq!(Chord::parse("alt++").unwrap().code, KeyCode::Char('+'));
        assert_eq!(Chord::parse("f11").unwrap().code, KeyCode::F(11));
        assert_eq!(Chord::parse("alt+banana"), None);
        assert_eq!(Chord::parse("hyper+x"), None);
    }

    #[test]
    fn keys_encode_like_xterm() {
        let n = TermMode::NONE;
        assert_eq!(encode_key(&k(KeyCode::Up, KeyModifiers::NONE), n), b"\x1b[A");
        assert_eq!(encode_key(&k(KeyCode::Up, KeyModifiers::NONE), TermMode::APP_CURSOR), b"\x1bOA");
        assert_eq!(encode_key(&k(KeyCode::Right, CTRL), TermMode::APP_CURSOR), b"\x1b[1;5C");
        assert_eq!(encode_key(&k(KeyCode::Char('c'), CTRL), n), b"\x03");
        assert_eq!(encode_key(&k(KeyCode::Char('b'), ALT), n), b"\x1bb");
        assert_eq!(encode_key(&k(KeyCode::Char('é'), KeyModifiers::NONE), n), "é".as_bytes());
        assert_eq!(encode_key(&k(KeyCode::F(5), KeyModifiers::NONE), n), b"\x1b[15~");
        assert_eq!(encode_key(&k(KeyCode::F(1), KeyModifiers::NONE), n), b"\x1bOP");
        assert_eq!(encode_key(&k(KeyCode::Backspace, KeyModifiers::NONE), n), b"\x7f");
    }

    #[test]
    fn mouse_encoding() {
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        let none = KeyModifiers::NONE;
        assert_eq!(encode_mouse(MouseEventKind::Down(MouseButton::Left), 4, 9, none, sgr).unwrap(), b"\x1b[<0;5;10M");
        assert_eq!(encode_mouse(MouseEventKind::Up(MouseButton::Left), 4, 9, none, sgr).unwrap(), b"\x1b[<0;5;10m");
        assert!(encode_mouse(MouseEventKind::Moved, 1, 1, none, sgr).is_none());
        assert_eq!(encode_mouse(MouseEventKind::ScrollUp, 0, 0, none, TermMode::MOUSE_REPORT_CLICK).unwrap(), b"\x1b[M\x60!!");
    }
}
