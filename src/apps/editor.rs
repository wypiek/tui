//! A text editor with the shortcuts everyone already knows.

use super::{App, Cursor, Cx, Mouse};
use crate::cmd::{Cmd, expand, tilde};
use crate::gfx::*;
use crate::keys::{ALT, CTRL, SHIFT};
use crate::render::CursorShape;
use crate::syntax::{self, Lang};
use crate::ui::{Input, hints};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MAX_FILE: u64 = 32 << 20;

/// (line, char column)
type Pos = (usize, usize);

/// Text `old` at `at` was replaced by `new`.
#[derive(Clone, Debug)]
struct Edit {
    at: Pos,
    old: String,
    new: String,
    before: Pos,
    /// Joined with the previous edit when undoing.
    chain: bool,
}

/// The editable text, independent of any screen.
struct Text {
    lines: Vec<String>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Undo depth at the last save. None once that state is unreachable.
    saved: Option<usize>,
}

fn byte(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map(|(i, _)| i).unwrap_or(s.len())
}

fn len(s: &str) -> usize {
    s.chars().count()
}

/// Where the text `s` ends when it starts at `at`.
fn end_of(at: Pos, s: &str) -> Pos {
    match s.rsplit_once('\n') {
        Some((head, tail)) => (at.0 + head.matches('\n').count() + 1, len(tail)),
        None => (at.0, at.1 + len(s)),
    }
}

impl Text {
    fn new(s: &str) -> Text {
        Text { lines: s.split('\n').map(String::from).collect(), undo: vec![], redo: vec![], saved: Some(0) }
    }
    fn dirty(&self) -> bool {
        self.saved != Some(self.undo.len())
    }
    fn clamp(&self, p: Pos) -> Pos {
        let l = p.0.min(self.lines.len() - 1);
        (l, p.1.min(len(&self.lines[l])))
    }
    fn get(&self, a: Pos, b: Pos) -> String {
        if a.0 == b.0 {
            let l = &self.lines[a.0];
            return l[byte(l, a.1)..byte(l, b.1)].to_string();
        }
        let mut s = self.lines[a.0][byte(&self.lines[a.0], a.1)..].to_string();
        for l in &self.lines[a.0 + 1..b.0] {
            s.push('\n');
            s.push_str(l);
        }
        s.push('\n');
        s.push_str(&self.lines[b.0][..byte(&self.lines[b.0], b.1)]);
        s
    }
    fn splice(&mut self, a: Pos, b: Pos, new: &str) {
        let head = self.lines[a.0][..byte(&self.lines[a.0], a.1)].to_string();
        let tail = self.lines[b.0][byte(&self.lines[b.0], b.1)..].to_string();
        let mid: Vec<String> = format!("{head}{new}{tail}").split('\n').map(String::from).collect();
        self.lines.splice(a.0..=b.0, mid);
    }
    /// Replace `a..b`, recording it for undo. Returns the end of the new text.
    fn replace(&mut self, a: Pos, b: Pos, new: &str, cursor: Pos, merge: bool, chain: bool) -> Pos {
        let old = self.get(a, b);
        self.splice(a, b, new);
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        let at_save = self.saved == Some(self.undo.len());
        if merge && !at_save
            && let Some(e) = self.undo.last_mut() {
                // Runs of typing undo as one step, broken at word boundaries.
                if old.is_empty() && e.old.is_empty() && end_of(e.at, &e.new) == a && !(e.new.ends_with(' ') && new != " ") {
                    e.new.push_str(new);
                    return end_of(a, new);
                }
                if new.is_empty() && e.new.is_empty() && b == e.at {
                    e.old.insert_str(0, &old);
                    e.at = a;
                    return a;
                }
            }
        self.undo.push(Edit { at: a, old, new: new.into(), before: cursor, chain });
        end_of(a, new)
    }
    /// Undo or redo one step, returning the cursor and first changed line.
    fn step(&mut self, undo: bool) -> Option<(Pos, usize)> {
        let mut r = None;
        loop {
            let e = if undo { self.undo.pop() } else { self.redo.pop() };
            let Some(e) = e else { return r };
            let row = e.at.0.min(r.map(|(_, x): (Pos, usize)| x).unwrap_or(usize::MAX));
            if undo {
                self.splice(e.at, end_of(e.at, &e.new), &e.old);
                r = Some((e.before, row));
                let more = e.chain;
                self.redo.push(e);
                if !more {
                    return r;
                }
            } else {
                self.splice(e.at, end_of(e.at, &e.old), &e.new);
                r = Some((end_of(e.at, &e.new), row));
                self.undo.push(e);
                if !self.redo.last().is_some_and(|n| n.chain) {
                    return r;
                }
            }
        }
    }
}

enum Prompt {
    Save,
    Open,
    Find,
    Goto,
}

pub struct Editor {
    t: Text,
    path: Option<PathBuf>,
    mtime: Option<SystemTime>,
    crlf: bool,
    cur: Pos,
    /// Other end of the selection.
    anchor: Option<Pos>,
    /// Screen column to return to when moving through short lines.
    goal: Option<usize>,
    top: usize,
    left: usize,
    size: (i32, i32),
    lang: Option<Lang>,
    /// Whether each line starts in a block comment; valid for its length.
    blocks: Vec<bool>,
    prompt: Option<(Prompt, Input)>,
    find: String,
    msg: Option<String>,
    screen: Option<Cursor>,
    overwrite_ok: bool,
    tabs: bool,
}

const TAB: usize = 4;

fn cols(s: &str, upto: usize) -> usize {
    s.chars().take(upto).fold(0, |x, c| x + if c == '\t' { TAB - x % TAB } else { char_width(c).max(0) as usize })
}

fn col_at(s: &str, x: usize) -> usize {
    let mut w = 0;
    for (i, c) in s.chars().enumerate() {
        let cw = if c == '\t' { TAB - w % TAB } else { char_width(c).max(0) as usize };
        if w + cw > x {
            return i;
        }
        w += cw;
    }
    len(s)
}

impl Editor {
    pub fn empty() -> Editor {
        Editor {
            t: Text::new(""),
            path: None,
            mtime: None,
            crlf: false,
            cur: (0, 0),
            anchor: None,
            goal: None,
            top: 0,
            left: 0,
            size: (80, 24),
            lang: None,
            blocks: vec![],
            prompt: None,
            find: String::new(),
            msg: None,
            screen: None,
            overwrite_ok: false,
            tabs: false,
        }
    }

    /// Open a file. A missing file starts empty and is created on save.
    pub fn open(p: &Path) -> Result<Editor, String> {
        let mut e = Editor::empty();
        match std::fs::metadata(p) {
            Ok(m) if m.is_dir() => return Err("that is a folder".into()),
            Ok(m) if m.len() > MAX_FILE => return Err(format!("too large to edit ({})", crate::sys::human(m.len()))),
            Ok(m) => {
                let b = std::fs::read(p).map_err(|e| e.to_string())?;
                let s = String::from_utf8(b).map_err(|_| "not a UTF-8 text file".to_string())?;
                e.crlf = s.contains("\r\n");
                e.t = Text::new(&if e.crlf { s.replace("\r\n", "\n") } else { s });
                e.mtime = m.modified().ok();
                e.tabs = e.t.lines.iter().take(400).any(|l| l.starts_with('\t'));
            }
            Err(x) if x.kind() == std::io::ErrorKind::NotFound => {}
            Err(x) => return Err(x.to_string()),
        }
        e.set_path(p.to_path_buf());
        Ok(e)
    }

    fn set_path(&mut self, p: PathBuf) {
        self.lang = syntax::detect(&p.to_string_lossy(), &self.t.lines[0]);
        self.blocks.clear();
        self.path = Some(p);
    }

    fn save(&mut self, cx: &mut Cx) {
        let Some(p) = self.path.clone() else {
            self.prompt = Some((Prompt::Save, Input::new(&format!("{}/", tilde(&crate::cmd::home())))));
            return;
        };
        let disk = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if disk.is_some() && disk != self.mtime && !self.overwrite_ok {
            self.overwrite_ok = true;
            self.msg = Some(if self.mtime.is_none() { "That file already exists. Ctrl+S again to replace it.".into() } else { "Changed on disk since you opened it. Ctrl+S again to overwrite.".into() });
            return;
        }
        let mut s = self.t.lines.join("\n");
        if self.crlf {
            s = s.replace('\n', "\r\n");
        }
        match std::fs::write(&p, s) {
            Ok(()) => {
                self.mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
                self.t.saved = Some(self.t.undo.len());
                self.overwrite_ok = false;
                self.msg = Some(format!("Saved {}", tilde(&p)));
            }
            Err(e) => cx.alert("Could not save", &format!("{}: {e}", tilde(&p))),
        }
    }

    fn sel(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor?;
        (a != self.cur).then(|| if a < self.cur { (a, self.cur) } else { (self.cur, a) })
    }

    fn edit(&mut self, a: Pos, b: Pos, s: &str, merge: bool, chain: bool) {
        self.cur = self.t.replace(a, b, s, self.cur, merge, chain);
        self.anchor = None;
        self.goal = None;
        self.msg = None;
        self.blocks.truncate(a.0 + 1);
    }

    fn insert(&mut self, s: &str, merge: bool) {
        let (a, b) = self.sel().unwrap_or((self.cur, self.cur));
        self.edit(a, b, s, merge && a == b, false);
    }

    fn step(&self, p: Pos, by: i32) -> Pos {
        if by < 0 {
            if p.1 > 0 { (p.0, p.1 - 1) } else if p.0 > 0 { (p.0 - 1, len(&self.t.lines[p.0 - 1])) } else { p }
        } else if p.1 < len(&self.t.lines[p.0]) {
            (p.0, p.1 + 1)
        } else if p.0 + 1 < self.t.lines.len() {
            (p.0 + 1, 0)
        } else {
            p
        }
    }

    fn word(&self, p: Pos, by: i32) -> Pos {
        let mut q = self.step(p, by);
        let at = |q: Pos| {
            let i = if by < 0 { q.1.checked_sub(1) } else { Some(q.1) };
            i.and_then(|i| self.t.lines[q.0].chars().nth(i))
        };
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let mut seen = by < 0 && self.t.lines[q.0].chars().nth(q.1).is_some_and(|c| c.is_alphanumeric() || c == '_') || by > 0 && p.0 == q.0 && word(self.t.lines[p.0].chars().nth(p.1));
        while q.0 == p.0 && at(q).is_some() {
            if word(at(q)) {
                seen = true;
            } else if seen {
                break;
            }
            q = self.step(q, by);
        }
        q
    }

    fn vertical(&mut self, by: i64) {
        let x = self.goal.unwrap_or_else(|| cols(&self.t.lines[self.cur.0], self.cur.1));
        let row = (self.cur.0 as i64 + by).clamp(0, self.t.lines.len() as i64 - 1) as usize;
        self.cur = (row, col_at(&self.t.lines[row], x));
        self.goal = Some(x);
    }

    fn move_to(&mut self, p: Pos, select: bool) {
        if select {
            self.anchor.get_or_insert(self.cur);
        } else {
            self.anchor = None;
        }
        self.cur = self.t.clamp(p);
        self.goal = None;
        self.msg = None;
    }

    fn search(&mut self, forward: bool, from_here: bool) {
        let n = self.find.to_lowercase();
        if n.is_empty() {
            return;
        }
        let total = self.t.lines.len();
        let start = self.sel().filter(|_| from_here || !forward).map(|s| s.0).unwrap_or(self.cur);
        for i in 0..=total {
            let row = if forward { (start.0 + i) % total } else { (start.0 + total * 2 - i) % total };
            let l = self.t.lines[row].to_lowercase();
            let hits: Vec<usize> = l.match_indices(&n).map(|(b, _)| l[..b].chars().count()).collect();
            let hit = match (i, forward) {
                (0, true) => hits.into_iter().find(|&c| c >= start.1),
                (0, false) => hits.into_iter().rev().find(|&c| c < start.1),
                (_, true) => hits.into_iter().next(),
                (_, false) => hits.into_iter().next_back(),
            };
            if let Some(c) = hit {
                self.anchor = Some(self.t.clamp((row, c)));
                self.cur = self.t.clamp((row, c + n.chars().count()));
                self.msg = None;
                self.goal = None;
                return;
            }
        }
        self.msg = Some(format!("No match for “{}”", self.find));
    }

    fn indent(&mut self, out: bool) {
        let (a, b) = self.sel().unwrap_or((self.cur, self.cur));
        let last = if b.1 == 0 && b.0 > a.0 { b.0 - 1 } else { b.0 };
        let (cur, anchor) = (self.cur, self.anchor);
        let unit = if self.tabs { "\t".to_string() } else { " ".repeat(TAB) };
        let mut first = true;
        for r in a.0..=last {
            if out {
                let l = &self.t.lines[r];
                let n = if l.starts_with('\t') { 1 } else { l.chars().take(TAB).take_while(|c| *c == ' ').count() };
                if n > 0 {
                    self.edit((r, 0), (r, n), "", false, !first);
                    first = false;
                }
            } else if !self.t.lines[r].is_empty() {
                self.edit((r, 0), (r, 0), &unit, false, !first);
                first = false;
            }
        }
        let k = |p: Pos| if out { (p.0, p.1.saturating_sub(unit.len())) } else { (p.0, if p.1 == 0 { 0 } else { p.1 + unit.len() }) };
        self.cur = self.t.clamp(k(cur));
        self.anchor = anchor.map(|p| self.t.clamp(k(p)));
    }

    fn gutter(&self) -> i32 {
        self.t.lines.len().to_string().len().max(3) as i32 + 2
    }

    fn view_h(&self) -> i32 {
        (self.size.1 - 1).max(1)
    }

    fn prompt_key(&mut self, k: KeyEvent, cx: &mut Cx) {
        let Some((kind, mut input)) = self.prompt.take() else { return };
        match k.code {
            KeyCode::Esc => {}
            KeyCode::Enter => {
                let v = input.text.trim().to_string();
                match kind {
                    Prompt::Save if !v.is_empty() => {
                        let p = expand(&v);
                        if p.is_dir() || v.ends_with('/') {
                            self.msg = Some("Add a file name after the folder".into());
                            self.prompt = Some((Prompt::Save, input));
                            return;
                        }
                        self.mtime = None;
                        self.overwrite_ok = false;
                        self.set_path(p);
                        self.save(cx);
                    }
                    Prompt::Open if !v.is_empty() => cx.cmd(Cmd::Edit(expand(&v))),
                    Prompt::Find => {
                        self.search(!k.modifiers.contains(SHIFT), false);
                        self.prompt = Some((Prompt::Find, input));
                    }
                    Prompt::Goto => {
                        if let Ok(n) = v.parse::<usize>() {
                            self.move_to((n.saturating_sub(1), 0), false);
                        }
                    }
                    _ => {}
                }
            }
            KeyCode::Down if matches!(kind, Prompt::Find) => {
                self.search(true, false);
                self.prompt = Some((kind, input));
            }
            KeyCode::Up if matches!(kind, Prompt::Find) => {
                self.search(false, false);
                self.prompt = Some((kind, input));
            }
            _ => {
                input.key(&k);
                if matches!(kind, Prompt::Find) && self.find != input.text {
                    self.find = input.text.clone();
                    self.search(true, true);
                }
                self.prompt = Some((kind, input));
            }
        }
    }

    fn at_screen(&self, x: i32, y: i32) -> Pos {
        let row = (self.top as i64 + y as i64).clamp(0, self.t.lines.len() as i64 - 1) as usize;
        let sx = (x - self.gutter()).max(0) as usize + self.left;
        (row, col_at(&self.t.lines[row], sx))
    }
}

impl App for Editor {
    fn title(&self) -> String {
        let n = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Untitled".into());
        if self.t.dirty() { format!("{n} *") } else { n }
    }
    fn icon(&self) -> &'static str {
        "≡/"
    }
    fn size(&self) -> (i32, i32) {
        (88, 28)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        self.size = (b.w, b.h);
        let (g, vh) = (self.gutter(), self.view_h());
        let tw = (b.w - g - 1).max(1) as usize;
        // Follow the cursor.
        let cx_ = cols(&self.t.lines[self.cur.0], self.cur.1);
        if self.cur.0 < self.top {
            self.top = self.cur.0;
        }
        if self.cur.0 >= self.top + vh as usize {
            self.top = self.cur.0 + 1 - vh as usize;
        }
        if cx_ < self.left {
            self.left = cx_.saturating_sub(4);
        }
        if cx_ >= self.left + tw {
            self.left = cx_ + 5 - tw.min(cx_ + 5);
        }
        b.fill(b.area(), th.bg);
        let bottom = (self.top + vh as usize).min(self.t.lines.len());
        if let Some(l) = &self.lang {
            if self.blocks.is_empty() {
                self.blocks.push(false);
            }
            while self.blocks.len() <= bottom && self.blocks.len() <= self.t.lines.len() {
                let i = self.blocks.len() - 1;
                let chars: Vec<char> = self.t.lines[i].chars().collect();
                self.blocks.push(syntax::line(l, &chars, self.blocks[i]).1);
            }
        }
        b.scrollbar(b.w - 1, 0, vh, self.top, vh as usize, self.t.lines.len(), th.bg, th.border);
        let sel = self.sel();
        for row in self.top..bottom {
            let y = (row - self.top) as i32;
            let here = row == self.cur.0;
            if here && cx.focused {
                b.tint(Rect::new(0, y, b.w, 1), th.surface);
            }
            let n = (row + 1).to_string();
            b.text_right(g - 1, y, &n, Style::fg(if here { th.accent } else { th.border.mix(th.muted, 0.35) }));
            let chars: Vec<char> = self.t.lines[row].chars().collect();
            let toks = self.lang.as_ref().map(|l| syntax::line(l, &chars, self.blocks.get(row).copied().unwrap_or(false)).0);
            let mut x = 0usize;
            for (i, &c) in chars.iter().enumerate() {
                let w = if c == '\t' { TAB - x % TAB } else { char_width(c).max(0) as usize };
                let marked = sel.is_some_and(|(a, z)| (row, i) >= a && (row, i) < z);
                if x >= self.left && x + w <= self.left + tw {
                    let sx = g + (x - self.left) as i32;
                    let tok = toks.as_ref().map(|t| t[i]).unwrap_or(syntax::Tok::Text);
                    let mut st = Style::fg(syntax::color(tok, th));
                    if tok == syntax::Tok::Head {
                        st = st.bold();
                    }
                    if tok == syntax::Tok::Comment {
                        st = st.italic();
                    }
                    if marked {
                        st = st.on(th.sel);
                        b.tint(Rect::new(sx, y, w as i32, 1), th.sel);
                    }
                    b.put(sx, y, if c == '\t' { ' ' } else { c }, st);
                }
                x += w;
                if x > self.left + tw {
                    b.put(b.w - 1, y, '›', Style::fg(th.muted));
                    break;
                }
            }
            if sel.is_some_and(|(a, z)| (row, chars.len()) >= a && (row, chars.len()) < z) && x >= self.left && x < self.left + tw {
                b.tint(Rect::new(g + (x - self.left) as i32, y, 1, 1), th.sel);
            }
        }
        self.screen = Some((g + (cx_ - self.left) as i32, (self.cur.0 - self.top) as i32, CursorShape::Bar));

        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        if let Some((kind, input)) = &self.prompt {
            let label = match kind {
                Prompt::Save => " Save as ",
                Prompt::Open => " Open ",
                Prompt::Find => " Find ",
                Prompt::Goto => " Go to line ",
            };
            let x = b.text(0, y, label, Style::fg(th.on(th.accent)).on(th.accent).bold()) + 1;
            let note = self.msg.clone().unwrap_or_default();
            let c = input.draw(b, x, y, (b.w - x - text_width(&note) - 2).max(4), Style::fg(th.text));
            b.text_right(b.w - 1, y, &note, Style::fg(th.warn));
            self.screen = Some((c, y, CursorShape::Bar));
            return;
        }
        let pos = format!("{}:{}", self.cur.0 + 1, self.cur.1 + 1);
        let info = match (&self.lang, sel) {
            (_, Some((a, z))) => format!("{} selected  {pos} ", len(&self.t.get(a, z))),
            (Some(l), _) => format!("{}  {pos} ", l.name),
            _ => format!("{pos} "),
        };
        let r = b.text_right(b.w, y, &info, Style::fg(th.muted));
        match &self.msg {
            Some(m) => {
                b.text_max(1, y, r - 2, m, Style::fg(th.accent));
            }
            None => hints(b, 1, y, r - 2, &[("^S", "save"), ("^O", "open"), ("^F", "find"), ("^Z", "undo"), ("^G", "line")], th),
        }
    }

    fn cursor(&self) -> Option<Cursor> {
        self.screen
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        if self.prompt.is_some() {
            return self.prompt_key(k, cx);
        }
        let (ctrl, shift, alt) = (k.modifiers.contains(CTRL), k.modifiers.contains(SHIFT), k.modifiers.contains(ALT));
        let page = (self.view_h() - 2).max(1) as i64;
        match k.code {
            KeyCode::Char(c) if ctrl => match c.to_ascii_lowercase() {
                's' if shift => {
                    let at = self.path.as_ref().map(|p| tilde(p)).unwrap_or_else(|| "~/".into());
                    self.prompt = Some((Prompt::Save, Input::new(&at)));
                }
                's' => self.save(cx),
                'o' => {
                    let d = self.path.as_ref().and_then(|p| p.parent()).map(tilde).unwrap_or_else(|| "~".into());
                    self.prompt = Some((Prompt::Open, Input::new(&format!("{d}/"))));
                }
                'n' => cx.cmd(Cmd::App("editor".into())),
                'f' => {
                    if let Some((a, b)) = self.sel().filter(|(a, b)| a.0 == b.0) {
                        self.find = self.t.get(a, b);
                    }
                    self.prompt = Some((Prompt::Find, Input::new(&self.find.clone())));
                }
                'g' => self.prompt = Some((Prompt::Goto, Input::default())),
                'z' | 'y' => {
                    let undo = c.eq_ignore_ascii_case(&'z') && !shift;
                    match self.t.step(undo) {
                        Some((p, row)) => {
                            self.cur = self.t.clamp(p);
                            self.anchor = None;
                            self.goal = None;
                            self.blocks.truncate(row + 1);
                        }
                        None => self.msg = Some(if undo { "Nothing to undo".into() } else { "Nothing to redo".into() }),
                    }
                }
                'a' => {
                    self.anchor = Some((0, 0));
                    let l = self.t.lines.len() - 1;
                    self.cur = (l, len(&self.t.lines[l]));
                }
                'c' | 'x' => {
                    // With no selection, act on the whole line.
                    let (a, b) = self.sel().unwrap_or_else(|| {
                        let r = self.cur.0;
                        if r + 1 < self.t.lines.len() { ((r, 0), (r + 1, 0)) } else { ((r, 0), (r, len(&self.t.lines[r]))) }
                    });
                    cx.cmd(Cmd::Copy(self.t.get(a, b)));
                    if c.eq_ignore_ascii_case(&'x') {
                        self.edit(a, b, "", false, false);
                    }
                }
                'v' => {
                    let s = cx.clipboard.to_string();
                    self.paste(&s, cx);
                }
                'd' => {
                    let r = self.cur.0;
                    let l = self.t.lines[r].clone();
                    let (at, cur) = ((r, len(&l)), self.cur);
                    self.edit(at, at, &format!("\n{l}"), false, false);
                    self.cur = (r + 1, cur.1);
                }
                'w' => {
                    let a = self.word(self.cur, -1);
                    self.edit(a, self.cur, "", false, false);
                }
                _ => {}
            },
            KeyCode::F(3) => self.search(!shift, false),
            KeyCode::Char(c) if !alt => self.insert(&c.to_string(), true),
            KeyCode::Enter => {
                let l = &self.t.lines[self.cur.0];
                let ind: String = l.chars().take(self.cur.1).take_while(|c| c.is_whitespace()).collect();
                let deeper = l.chars().take(self.cur.1).filter(|c| !c.is_whitespace()).last().is_some_and(|c| "{([:".contains(c)) && self.lang.is_some_and(|l| l.name != "Markdown");
                let extra = if !deeper { "" } else if self.tabs { "\t" } else { "    " };
                self.insert(&format!("\n{ind}{extra}"), false);
            }
            KeyCode::Tab | KeyCode::BackTab if shift || k.code == KeyCode::BackTab => self.indent(true),
            KeyCode::Tab if self.sel().is_some_and(|(a, b)| a.0 != b.0) => self.indent(false),
            KeyCode::Tab if self.tabs => self.insert("\t", false),
            KeyCode::Tab => {
                let n = TAB - cols(&self.t.lines[self.cur.0], self.cur.1) % TAB;
                self.insert(&" ".repeat(n), false);
            }
            KeyCode::Backspace => {
                let (a, b) = self.sel().unwrap_or_else(|| (if ctrl || alt { self.word(self.cur, -1) } else { self.step(self.cur, -1) }, self.cur));
                if a != b {
                    let m = self.sel().is_none();
                    self.edit(a, b, "", m, false);
                }
            }
            KeyCode::Delete => {
                let (a, b) = self.sel().unwrap_or_else(|| (self.cur, if ctrl { self.word(self.cur, 1) } else { self.step(self.cur, 1) }));
                if a != b {
                    self.edit(a, b, "", false, false);
                }
            }
            KeyCode::Left | KeyCode::Right => {
                let by = if k.code == KeyCode::Left { -1 } else { 1 };
                let p = match self.sel() {
                    // Plain arrows collapse a selection to its edge.
                    Some((a, b)) if !shift && !ctrl => if by < 0 { a } else { b },
                    _ if ctrl => self.word(self.cur, by),
                    _ => self.step(self.cur, by),
                };
                self.move_to(p, shift);
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                if shift {
                    self.anchor.get_or_insert(self.cur);
                } else {
                    self.anchor = None;
                }
                self.msg = None;
                self.vertical(match k.code {
                    KeyCode::Up => -1,
                    KeyCode::Down => 1,
                    KeyCode::PageUp => -page,
                    _ => page,
                });
            }
            KeyCode::Home if ctrl => self.move_to((0, 0), shift),
            KeyCode::End if ctrl => self.move_to((usize::MAX, usize::MAX), shift),
            KeyCode::Home => {
                let ind = self.t.lines[self.cur.0].chars().take_while(|c| c.is_whitespace()).count();
                self.move_to((self.cur.0, if self.cur.1 == ind { 0 } else { ind }), shift);
            }
            KeyCode::End => self.move_to((self.cur.0, usize::MAX), shift),
            KeyCode::Esc => {
                self.anchor = None;
                self.msg = None;
            }
            _ => {}
        }
    }

    fn mouse(&mut self, m: Mouse, _cx: &mut Cx) {
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) if m.y < self.view_h() => {
                let p = self.at_screen(m.x, m.y);
                self.move_to(p, m.mods.contains(SHIFT));
                if m.clicks == 2 {
                    let l: Vec<char> = self.t.lines[p.0].chars().collect();
                    let w = |c: &char| c.is_alphanumeric() || *c == '_';
                    let a = l[..p.1.min(l.len())].iter().rposition(|c| !w(c)).map(|i| i + 1).unwrap_or(0);
                    let z = l[p.1.min(l.len())..].iter().position(|c| !w(c)).map(|i| i + p.1).unwrap_or(l.len());
                    self.anchor = Some((p.0, a));
                    self.cur = (p.0, z);
                } else if m.clicks == 3 {
                    self.anchor = Some((p.0, 0));
                    self.cur = self.t.clamp((p.0, usize::MAX));
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let p = self.at_screen(m.x, m.y);
                self.move_to(p, true);
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let vh = self.view_h() as usize;
                let max = self.t.lines.len().saturating_sub(vh);
                self.top = if m.kind == MouseEventKind::ScrollUp { self.top.saturating_sub(3) } else { (self.top + 3).min(max.max(self.top)) };
                // Drag the cursor along, so the view does not snap back.
                let row = self.cur.0.clamp(self.top, (self.top + vh - 1).min(self.t.lines.len() - 1));
                if row != self.cur.0 {
                    self.vertical(row as i64 - self.cur.0 as i64);
                }
            }
            _ => {}
        }
    }

    fn paste(&mut self, s: &str, _cx: &mut Cx) {
        if let Some((_, i)) = &mut self.prompt {
            return i.insert(s);
        }
        if !s.is_empty() {
            self.insert(&s.replace("\r\n", "\n").replace('\r', "\n"), false);
        }
    }

    fn unsaved(&self) -> Option<String> {
        self.t.dirty().then(|| format!("{} has unsaved changes. Discard them?", self.title().trim_end_matches(" *")))
    }

    fn menu(&mut self, _x: i32, _y: i32) -> Vec<(String, Cmd)> {
        let k = |c| Cmd::Key(KeyEvent::new(KeyCode::Char(c), CTRL));
        vec![("Cut".into(), k('x')), ("Copy".into(), k('c')), ("Paste".into(), k('v')), ("Select all".into(), k('a')), ("Undo".into(), k('z')), ("Save".into(), k('s'))]
    }

    fn file(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn cwd(&self) -> Option<PathBuf> {
        self.path.as_ref()?.parent().map(Path::to_path_buf)
    }

    fn saved(&self) -> Option<super::Saved> {
        self.path.clone().map(|p| super::Saved::new("editor", Some(p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_undo_redo_round_trip() {
        let mut t = Text::new("one\ntwo\nthree");
        let e = t.replace((0, 1), (2, 2), "X\nżY", (0, 1), false, false);
        assert_eq!(t.lines, ["oX", "żYree"]);
        assert_eq!(e, (1, 2));
        t.step(true);
        assert_eq!(t.lines, ["one", "two", "three"]);
        assert!(!t.dirty());
        t.step(false);
        assert_eq!(t.lines, ["oX", "żYree"]);
        assert!(t.dirty());
    }

    #[test]
    fn typing_merges_by_word() {
        let mut t = Text::new("");
        let mut p = (0, 0);
        for c in "hi there".chars() {
            p = t.replace(p, p, &c.to_string(), p, true, false);
        }
        t.step(true);
        assert_eq!(t.lines, ["hi "]);
        t.step(true);
        assert_eq!(t.lines, [""]);
    }

    #[test]
    fn save_point_survives_merging_and_branching() {
        let mut t = Text::new("");
        t.replace((0, 0), (0, 0), "a", (0, 0), true, false);
        t.saved = Some(t.undo.len());
        t.replace((0, 1), (0, 1), "b", (0, 1), true, false);
        assert!(t.dirty());
        t.step(true);
        assert!(!t.dirty());
        assert_eq!(t.lines, ["a"]);
        t.step(true);
        t.replace((0, 0), (0, 0), "z", (0, 0), true, false);
        assert!(t.dirty(), "the saved state can no longer be reached");
    }

    #[test]
    fn chained_edits_undo_together() {
        let mut t = Text::new("a\nb");
        t.replace((0, 0), (0, 0), "  ", (0, 0), false, false);
        t.replace((1, 0), (1, 0), "  ", (0, 0), false, true);
        t.step(true);
        assert_eq!(t.lines, ["a", "b"]);
        t.step(false);
        assert_eq!(t.lines, ["  a", "  b"]);
    }

    #[test]
    fn tab_columns() {
        assert_eq!(cols("a\tb", 2), 4);
        assert_eq!(col_at("a\tb", 4), 2);
        assert_eq!(col_at("a\tb", 2), 1);
    }

    #[test]
    fn word_motion() {
        let mut e = Editor::empty();
        e.t = Text::new("foo bar_baz  qux");
        assert_eq!(e.word((0, 0), 1), (0, 3));
        assert_eq!(e.word((0, 3), 1), (0, 11));
        assert_eq!(e.word((0, 11), -1), (0, 4));
        assert_eq!(e.word((0, 16), -1), (0, 13));
    }
}
