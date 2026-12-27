//! A terminal for the page: a tiny shell over the browser's in-memory files, since
//! there are no programs to run here.

use super::{App, Cursor, Cx, Mouse, Waker};
use crate::cmd::{Cmd, home, tilde};
use crate::config::Config;
use crate::gfx::*;
use crate::render::CursorShape;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use std::path::{Path, PathBuf};

/// Colours are palette numbers, so open terminals follow the theme.
const TEXT: u8 = 255;
const DIM: u8 = 254;
type Line = Vec<(char, u8)>;

pub struct Terminal {
    lines: Vec<Line>,
    input: Vec<char>,
    at: usize,
    past: Vec<String>,
    recall: usize,
    cwd: PathBuf,
    old: PathBuf,
    size: (i32, i32),
    /// Lines scrolled back.
    back: usize,
    cursor: Option<Cursor>,
    hold: bool,
}

pub struct Spawn {
    pub command: String,
    pub cwd: Option<PathBuf>,
    pub size: (i32, i32),
}

fn styled(s: &str, c: u8) -> Line {
    s.chars().map(|ch| (ch, c)).collect()
}

const HELP: &str = "\
This is a small shell that lives in your browser.

  ls cd pwd cat tree mkdir touch rm    look around; the files are real enough
  echo date history clear uname whoami
  open PATH                            open in the right window
  tui theme nord                       control the desktop, as on a real one
  tui wallpaper matrix
  fetch                                show off
  exit

On a real machine this window runs your own shell and every program you have.";

const LOGO: [&str; 6] = ["▀█▀ █ █ █", " █  █ █ █", " ▀  ▀▀▀ ▀", "", "", ""];

impl Terminal {
    pub fn spawn(s: Spawn, _: &Config, _: Waker) -> std::io::Result<Terminal> {
        let cwd = s.cwd.filter(|d| d.is_dir()).unwrap_or_else(home);
        let mut t = Terminal { lines: vec![], input: vec![], at: 0, past: vec![], recall: 0, old: cwd.clone(), cwd, size: s.size, back: 0, cursor: None, hold: false };
        if s.command.is_empty() {
            t.lines.push(styled("Type help to see what works here.", DIM));
        } else {
            t.hold = true;
            t.say("There are no programs in a browser, so this only pretends:", DIM);
            t.say(&format!("$ {}", s.command), TEXT);
            t.say("Press Enter to close.", DIM);
        }
        Ok(t)
    }

    fn say(&mut self, s: &str, c: u8) {
        self.lines.extend(s.split('\n').map(|l| styled(l, c)));
        let n = self.lines.len().saturating_sub(2000);
        self.lines.drain(..n);
    }

    fn prompt(&self) -> Line {
        let mut l = styled(&tilde(&self.cwd), 4);
        l.extend(styled(" $ ", DIM));
        l
    }

    fn path(&self, p: &str) -> PathBuf {
        let p = if p == "~" || p.starts_with("~/") { crate::cmd::expand(p) } else { self.cwd.join(p) };
        // Resolve dots by hand; there are no links here.
        let mut o = PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => {
                    o.pop();
                }
                std::path::Component::CurDir => {}
                c => o.push(c),
            }
        }
        o
    }

    fn names(d: &Path) -> Vec<(String, bool)> {
        let mut v: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().is_dir())).collect();
        v.sort();
        v
    }

    fn tree(&mut self, d: &Path, pre: &str, left: &mut u32) {
        let v = Self::names(d).into_iter().filter(|n| !n.0.starts_with('.')).collect::<Vec<_>>();
        for (i, (n, dir)) in v.iter().enumerate() {
            if *left == 0 {
                return;
            }
            *left -= 1;
            let last = i + 1 == v.len();
            let mut l = styled(&format!("{pre}{}", if last { "└── " } else { "├── " }), DIM);
            l.extend(styled(n, if *dir { 4 } else { TEXT }));
            self.lines.push(l);
            if *dir {
                self.tree(&d.join(n), &format!("{pre}{}", if last { "    " } else { "│   " }), left);
            }
        }
    }

    fn run(&mut self, line: &str, cx: &mut Cx) {
        // `a > b` is the one bit of shell grammar worth having.
        let (line, to) = match line.split_once('>') {
            Some((a, b)) if !b.trim().is_empty() => (a.trim(), Some(self.path(b.trim()))),
            _ => (line.trim(), None),
        };
        let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let args: Vec<&str> = rest.split_whitespace().filter(|a| !a.starts_with('-')).collect();
        let p = args.first().map(|a| self.path(a));
        let err = |c: &str, p: &str, e: std::io::Error| format!("{c}: {p}: {}", if e.kind() == std::io::ErrorKind::NotFound { "no such file or folder".into() } else { e.to_string().to_lowercase() });
        match cmd {
            "" => {}
            "help" => self.say(HELP, TEXT),
            "clear" => self.lines.clear(),
            "exit" | "logout" => *cx.close = true,
            "pwd" => self.say(&self.cwd.display().to_string(), TEXT),
            "whoami" => self.say("visitor", TEXT),
            "uname" => self.say("TUI wasm32 (your browser)", TEXT),
            "date" => self.say(&chrono::Local::now().format("%a %e %b %H:%M:%S %Y").to_string(), TEXT),
            "history" => {
                let h = self.past.iter().enumerate().map(|(i, l)| format!("{:4}  {l}", i + 1)).collect::<Vec<_>>().join("\n");
                self.say(&h, TEXT);
            }
            "echo" => {
                let s = rest.trim_matches(['"', '\'']);
                match to {
                    Some(f) => {
                        if let Err(e) = std::fs::write(&f, format!("{s}\n")) {
                            self.say(&err("echo", &tilde(&f), e), 1);
                        }
                    }
                    None => self.say(s, TEXT),
                }
            }
            "cd" => {
                let d = match rest {
                    "" => home(),
                    "-" => self.old.clone(),
                    r => self.path(r),
                };
                if d.is_dir() {
                    self.old = std::mem::replace(&mut self.cwd, d);
                } else {
                    self.say(&format!("cd: {rest}: no such folder"), 1);
                }
            }
            "ls" | "ll" | "la" => {
                let d = p.unwrap_or_else(|| self.cwd.clone());
                if !d.exists() {
                    return self.say(&format!("ls: {rest}: no such file or folder"), 1);
                }
                let all = cmd == "la" || rest.contains("-a") || rest.contains("-la");
                let v: Vec<_> = Self::names(&d).into_iter().filter(|n| all || !n.0.starts_with('.')).collect();
                let w = v.iter().map(|n| text_width(&n.0)).max().unwrap_or(0) + 2;
                let per = (self.size.0 / w.max(1)).max(1) as usize;
                for row in v.chunks(per) {
                    let mut l = vec![];
                    for (n, dir) in row {
                        let pad = " ".repeat((w - text_width(n)) as usize);
                        l.extend(styled(n, if *dir { 4 } else if n.ends_with(".rs") { 3 } else if n.ends_with(".png") { 5 } else { TEXT }));
                        l.extend(styled(&pad, TEXT));
                    }
                    self.lines.push(l);
                }
            }
            "tree" => {
                let d = p.unwrap_or_else(|| self.cwd.clone());
                self.say(&tilde(&d), 4);
                self.tree(&d, "", &mut 200);
            }
            "cat" | "less" | "head" => match p {
                None => self.say(&format!("{cmd}: say which file"), 1),
                Some(f) => match std::fs::read(&f) {
                    Ok(b) if b.contains(&0) => self.say(&format!("{cmd}: that is not text; try open {rest}"), 1),
                    Ok(b) => self.say(String::from_utf8_lossy(&b).trim_end(), TEXT),
                    Err(e) => self.say(&err(cmd, rest, e), 1),
                },
            },
            "mkdir" | "touch" | "rm" => {
                if args.is_empty() {
                    return self.say(&format!("{cmd}: say which"), 1);
                }
                for a in args {
                    let f = self.path(a);
                    let r = match cmd {
                        "mkdir" => std::fs::create_dir_all(&f),
                        "touch" => std::fs::OpenOptions::new().create(true).append(true).open(&f).map(drop),
                        _ if f == home() || f == Path::new("/") => Err(std::io::Error::other("let us not")),
                        _ if f.is_dir() => std::fs::remove_dir_all(&f),
                        _ => std::fs::remove_file(&f),
                    };
                    if let Err(e) = r {
                        self.say(&err(cmd, a, e), 1);
                    }
                }
            }
            "open" | "edit" | "vim" | "nano" | "vi" => match p {
                Some(f) if cmd == "open" => cx.cmd(Cmd::OpenPath(f)),
                Some(f) => cx.cmd(Cmd::Edit(f)),
                None => self.say(&format!("{cmd}: say which file"), 1),
            },
            "tui" => {
                let r = rest.strip_prefix("ctl").unwrap_or(rest).trim();
                if r.is_empty() {
                    return self.say("You are already in it. Try: tui theme next", TEXT);
                }
                match Cmd::parse(r) {
                    Ok(c) => cx.cmd(c),
                    Err(e) => self.say(&format!("tui: {e}"), 1),
                }
            }
            "fetch" | "neofetch" | "fastfetch" => {
                let s = cx.sys.stats.lock().unwrap().clone();
                let info = [
                    ("desktop", format!("TUI {}", env!("CARGO_PKG_VERSION"))),
                    ("theme", cx.config.theme.clone()),
                    ("wallpaper", cx.config.wallpaper.clone()),
                    ("screen", format!("{} columns in this window", self.size.0)),
                    ("uptime", format!("{} minutes", s.uptime / 60)),
                    ("made of", "text".into()),
                ];
                for (a, (k, v)) in LOGO.iter().zip(info) {
                    let mut l = styled(&format!("  {a:<13}"), 3);
                    l.extend(styled(&format!("{k:<11}"), 5));
                    l.extend(styled(&v, TEXT));
                    self.lines.push(l);
                }
                let mut l = styled("               ", TEXT);
                (0..8).for_each(|i| l.extend(styled("███", i)));
                self.lines.push(l);
            }
            "sudo" => self.say("visitor is not in the sudoers file. This incident will not be reported.", 1),
            c => self.say(&format!("{c}: not in this little shell; type help"), 1),
        }
    }

    fn complete(&mut self) {
        let s: String = self.input[..self.at].iter().collect();
        let word = s.rsplit(' ').next().unwrap_or("").to_string();
        let (dir, stem) = word.rsplit_once('/').map_or(("", word.as_str()), |(d, s)| (&word[..d.len() + 1], s));
        let hits: Vec<_> = Self::names(&self.path(if dir.is_empty() { "." } else { dir })).into_iter().filter(|n| n.0.starts_with(stem) && (!stem.is_empty() || !n.0.starts_with('.'))).collect();
        if let [(n, d)] = &hits[..] {
            let add: Vec<char> = n[stem.len()..].chars().chain([if *d { '/' } else { ' ' }]).collect();
            for c in add {
                self.input.insert(self.at, c);
                self.at += 1;
            }
        }
    }
}

impl App for Terminal {
    fn title(&self) -> String {
        format!("sh: {}", tilde(&self.cwd))
    }
    fn icon(&self) -> &'static str {
        ">_"
    }
    fn size(&self) -> (i32, i32) {
        (84, 22)
    }
    fn resize(&mut self, w: i32, h: i32) {
        self.size = (w, h);
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        let w = (b.w - 1).max(4) as usize;
        let mut all: Vec<Line> = vec![];
        for l in &self.lines {
            if l.is_empty() { all.push(vec![]) } else { all.extend(l.chunks(w).map(|c| c.to_vec())) }
        }
        let mut cur = None;
        if !self.hold {
            let mut l = self.prompt();
            let at = l.len() + self.at;
            l.extend(self.input.iter().map(|c| (*c, TEXT)));
            l.push((' ', TEXT));
            cur = Some((at % w, all.len() + at / w));
            all.extend(l.chunks(w).map(|c| c.to_vec()));
        }
        let top = all.len().saturating_sub(b.h as usize);
        self.back = self.back.min(top);
        let top = top - self.back;
        for (y, l) in all.iter().skip(top).take(b.h as usize).enumerate() {
            for (x, (ch, c)) in l.iter().enumerate() {
                let fg = match *c {
                    TEXT => th.text,
                    DIM => th.muted,
                    c => th.ansi[c as usize & 15],
                };
                b.put(x as i32 + 1, y as i32, *ch, Style::fg(fg));
            }
        }
        self.cursor = cur.filter(|c| c.1 >= top && c.1 - top < b.h as usize).map(|(x, y)| (x as i32 + 1, (y - top) as i32, CursorShape::Block));
        let n = all.len();
        if n > b.h as usize {
            b.scrollbar(b.w - 1, 0, b.h, top, b.h as usize, n, th.bg, th.border);
        }
    }

    fn cursor(&self) -> Option<Cursor> {
        self.cursor
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        if self.hold {
            if k.code == KeyCode::Enter {
                *cx.close = true;
            }
            return;
        }
        self.back = 0;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('c') if ctrl => {
                let mut l = self.prompt();
                l.extend(self.input.drain(..).map(|c| (c, TEXT)));
                l.extend(styled("^C", DIM));
                self.lines.push(l);
                self.at = 0;
            }
            KeyCode::Char('l') if ctrl => self.lines.clear(),
            KeyCode::Char('d') if ctrl && self.input.is_empty() => *cx.close = true,
            KeyCode::Char('u') if ctrl => {
                self.input.drain(..self.at);
                self.at = 0;
            }
            KeyCode::Char('a') if ctrl => self.at = 0,
            KeyCode::Char('e') if ctrl => self.at = self.input.len(),
            KeyCode::Char(c) if !ctrl => {
                self.input.insert(self.at, c);
                self.at += 1;
            }
            KeyCode::Backspace if self.at > 0 => {
                self.at -= 1;
                self.input.remove(self.at);
            }
            KeyCode::Delete if self.at < self.input.len() => {
                self.input.remove(self.at);
            }
            KeyCode::Left => self.at = self.at.saturating_sub(1),
            KeyCode::Right => self.at = (self.at + 1).min(self.input.len()),
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = self.input.len(),
            KeyCode::Up | KeyCode::Down => {
                self.recall = if k.code == KeyCode::Up { self.recall.saturating_sub(1) } else { (self.recall + 1).min(self.past.len()) };
                self.input = self.past.get(self.recall).map(|s| s.chars().collect()).unwrap_or_default();
                self.at = self.input.len();
            }
            KeyCode::Tab => self.complete(),
            KeyCode::Enter => {
                let line: String = self.input.drain(..).collect();
                self.at = 0;
                let mut l = self.prompt();
                l.extend(styled(&line, TEXT));
                self.lines.push(l);
                if !line.trim().is_empty() && self.past.last() != Some(&line) {
                    self.past.push(line.clone());
                }
                self.recall = self.past.len();
                self.run(&line, cx);
            }
            _ => {}
        }
    }

    fn mouse(&mut self, m: Mouse, _cx: &mut Cx) {
        match m.kind {
            MouseEventKind::ScrollUp => self.back += 3,
            MouseEventKind::ScrollDown => self.back = self.back.saturating_sub(3),
            _ => {}
        }
    }

    fn paste(&mut self, s: &str, _cx: &mut Cx) {
        for c in s.chars().filter(|c| !c.is_control()) {
            self.input.insert(self.at, c);
            self.at += 1;
        }
    }

    fn cwd(&self) -> Option<PathBuf> {
        Some(self.cwd.clone())
    }
}
