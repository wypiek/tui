//! File manager: places on the left, the folder in the middle, a preview on the
//! right. Copies run in the background, deletes go to the trash.

use super::viewer::{self, Picture};
use super::{App, Cursor, Cx, Mouse, Waker};
use crate::cmd::{Cmd, home, tilde};
use crate::gfx::*;
use crate::keys::{ALT, CTRL};
use crate::render::CursorShape;
use crate::syntax;
use crate::sys::human;
use crate::theme::Theme;
use crate::ui::{Input, List, fuzzy, hints};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Clone)]
struct Entry {
    name: String,
    path: PathBuf,
    dir: bool,
    link: bool,
    exec: bool,
    size: u64,
    mtime: Option<SystemTime>,
}

enum Preview {
    None,
    Loading,
    Text(Vec<(String, Vec<syntax::Tok>)>),
    Image(Picture),
    Dir(Vec<Entry>, usize),
    Info(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Name,
    Size,
    Time,
}

enum Prompt {
    Rename(PathBuf),
    NewDir,
    NewFile,
    Go,
}

/// Something finished in the background.
enum Done {
    Preview(PathBuf, Preview),
    Paste { ok: usize, err: Option<String>, last: Option<PathBuf> },
}

/// The files most recently copied or cut, shared by all windows.
static PASTE: Mutex<(Vec<PathBuf>, bool)> = Mutex::new((Vec::new(), false));

pub struct Files {
    dir: PathBuf,
    entries: Vec<Entry>,
    err: Option<String>,
    list: List,
    marks: HashSet<PathBuf>,
    hidden: bool,
    sort: Sort,
    filter: Option<Input>,
    prompt: Option<(Prompt, Input)>,
    places: Vec<(String, PathBuf)>,
    preview: Preview,
    preview_of: Option<PathBuf>,
    dir_mtime: Option<SystemTime>,
    done: Arc<Mutex<Vec<Done>>>,
    wake: Waker,
    busy: usize,
    screen: Option<Cursor>,
    /// Trashed files, newest last: (where it is now, info file, where it was).
    trashed: Vec<Vec<(PathBuf, PathBuf, PathBuf)>>,
    /// Layout from the last draw: sidebar width, list width, first row, rows.
    geo: (i32, i32, i32, i32),
    back: Vec<PathBuf>,
    /// The last thing done, shown in the footer until its time is up.
    said: Option<(String, String, f64)>,
}

fn stat(p: PathBuf) -> Option<Entry> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    let l = fs::symlink_metadata(&p).ok()?;
    let m = fs::metadata(&p).unwrap_or_else(|_| l.clone());
    Some(Entry { name, dir: m.is_dir(), link: l.is_symlink(), exec: m.is_file() && m.mode() & 0o111 != 0, size: m.len(), mtime: m.modified().ok(), path: p })
}

fn read_dir(d: &Path, hidden: bool, sort: Sort) -> io::Result<Vec<Entry>> {
    let mut v: Vec<Entry> = fs::read_dir(d)?.flatten().filter(|e| hidden || !e.file_name().to_string_lossy().starts_with('.')).filter_map(|e| stat(e.path())).collect();
    v.sort_by(|a, b| {
        b.dir.cmp(&a.dir).then_with(|| match sort {
            Sort::Size => b.size.cmp(&a.size),
            Sort::Time => b.mtime.cmp(&a.mtime),
            Sort::Name => std::cmp::Ordering::Equal,
        })
        .then_with(|| natural(&a.name, &b.name))
    });
    Ok(v)
}

/// Case-insensitive order in which `file9` comes before `file10`.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| {
        let mut v: Vec<(u64, String)> = vec![];
        let (mut num, mut txt) = (String::new(), String::new());
        for c in s.to_lowercase().chars() {
            if c.is_ascii_digit() {
                if !txt.is_empty() {
                    v.push((u64::MAX, std::mem::take(&mut txt)));
                }
                num.push(c);
            } else {
                if !num.is_empty() {
                    v.push((num.parse().unwrap_or(u64::MAX - 1), String::new()));
                    num.clear();
                }
                txt.push(c);
            }
        }
        if !num.is_empty() {
            v.push((num.parse().unwrap_or(u64::MAX - 1), String::new()));
        }
        if !txt.is_empty() {
            v.push((u64::MAX, txt));
        }
        v
    };
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

/// First free name like `a (2).txt`.
fn free_name(p: &Path) -> PathBuf {
    if fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|i| p.with_file_name(format!("{stem} ({i}){ext}"))).find(|q| fs::symlink_metadata(q).is_err()).unwrap()
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(from)?;
    if m.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if m.is_dir() {
        fs::create_dir(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        return fs::set_permissions(to, m.permissions());
    }
    if !m.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    fs::copy(from, to).map(|_| ())
}

fn remove_tree(p: &Path) -> io::Result<()> {
    if fs::symlink_metadata(p)?.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }
}

fn move_tree(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        // Different filesystem: copy everything first, only then remove.
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            copy_tree(from, to)?;
            remove_tree(from)
        }
        r => r,
    }
}

fn percent(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().iter().map(|&b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn trash_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share")).join("Trash")
}

/// Move to the freedesktop.org trash, so other desktops can restore it too.
fn trash(p: &Path, root: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let (files, info) = (root.join("files"), root.join("info"));
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let _ = fs::set_permissions(root, fs::Permissions::from_mode(0o700));
    let name = p.file_name().ok_or_else(|| io::Error::other("no name"))?;
    let to = free_name(&files.join(name));
    let mut inf = to.file_name().unwrap().to_os_string();
    inf.push(".trashinfo");
    let inf = info.join(inf);
    fs::write(&inf, format!("[Trash Info]\nPath={}\nDeletionDate={}\n", percent(p), chrono::Local::now().format("%Y-%m-%dT%H:%M:%S")))?;
    if let Err(e) = move_tree(p, &to) {
        let _ = fs::remove_file(&inf);
        return Err(e);
    }
    Ok((to, inf))
}

/// Permanently remove files that are in the trash. Anything else is refused.
pub fn purge(paths: &[PathBuf]) -> Result<(), String> {
    let root = trash_dir();
    for p in paths {
        if !p.starts_with(root.join("files")) || p.components().any(|c| c.as_os_str() == "..") {
            return Err("only files in the trash can be removed".into());
        }
        remove_tree(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if p.parent() == Some(root.join("files").as_path()) {
            let mut n = p.file_name().unwrap_or_default().to_os_string();
            n.push(".trashinfo");
            let _ = fs::remove_file(root.join("info").join(n));
        }
    }
    Ok(())
}

fn make_preview(p: &Path, hidden: bool) -> Preview {
    let Ok(m) = fs::metadata(p) else { return Preview::Info("Broken link or no access".into()) };
    if m.is_dir() {
        return match read_dir(p, hidden, Sort::Name) {
            Ok(mut v) => {
                let n = v.len();
                v.truncate(200);
                Preview::Dir(v, n)
            }
            Err(e) => Preview::Info(e.to_string()),
        };
    }
    if !m.is_file() {
        return Preview::Info("Device, socket or pipe".into());
    }
    if viewer::is_image(p) && m.len() < 64 << 20 {
        return match viewer::load(p, 320) {
            Ok(i) => Preview::Image(i),
            Err(e) => Preview::Info(e),
        };
    }
    let mut buf = vec![0; 16384];
    let n = fs::File::open(p).and_then(|mut f| f.read(&mut buf));
    match n {
        Err(e) => Preview::Info(e.to_string()),
        Ok(0) => Preview::Info("Empty file".into()),
        Ok(n) => {
            buf.truncate(n);
            if buf.contains(&0) {
                let rows = buf.chunks(8).take(64).map(|c| {
                    let hex: String = c.iter().map(|b| format!("{b:02x} ")).collect();
                    let txt: String = c.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
                    let s = format!("{hex:<24} {txt}");
                    let t = vec![syntax::Tok::Comment; s.chars().count()];
                    (s, t)
                });
                return Preview::Text(rows.collect());
            }
            let s = String::from_utf8_lossy(&buf);
            let lang = syntax::detect(&p.to_string_lossy(), s.lines().next().unwrap_or(""));
            let mut block = false;
            Preview::Text(
                s.lines()
                    .take(120)
                    .map(|l| {
                        let l: String = l.chars().take(300).collect::<String>().replace('\t', "    ");
                        let ch: Vec<char> = l.chars().collect();
                        let t = match &lang {
                            Some(g) => {
                                let (t, b) = syntax::line(g, &ch, block);
                                block = b;
                                t
                            }
                            None => vec![syntax::Tok::Text; ch.len()],
                        };
                        (l, t)
                    })
                    .collect(),
            )
        }
    }
}

fn age(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let d: chrono::DateTime<chrono::Local> = t.into();
    let now = chrono::Local::now();
    if d.date_naive() == now.date_naive() {
        d.format("%H:%M").to_string()
    } else if (now - d).num_days() < 300 {
        d.format("%d %b").to_string()
    } else {
        d.format("%b %Y").to_string()
    }
}

fn glyph(e: &Entry, th: &Theme) -> (&'static str, Rgb) {
    if e.dir {
        return ("/", th.accent);
    }
    if viewer::is_image(&e.path) {
        return ("#", th.accent2);
    }
    if syntax::detect(&e.name, "").is_some() {
        return ("=", th.ansi[4]);
    }
    let ext = e.name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "mp3" | "ogg" | "flac" | "wav" | "opus" | "mp4" | "mkv" | "webm" | "avi" => ("~", th.ansi[6]),
        "zip" | "gz" | "xz" | "zst" | "tar" | "7z" | "bz2" | "deb" | "rpm" => ("%", th.warn),
        _ if e.exec => ("*", th.good),
        _ => ("·", th.muted),
    }
}

impl Files {
    pub fn new(dir: PathBuf, wake: Waker) -> Files {
        let h = home();
        let mut places = vec![("Home".to_string(), h.clone())];
        for n in ["Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"] {
            if h.join(n).is_dir() {
                places.push((n.into(), h.join(n)));
            }
        }
        places.push(("Trash".into(), trash_dir().join("files")));
        places.push(("Root".into(), "/".into()));
        for m in fs::read_to_string("/proc/mounts").unwrap_or_default().lines() {
            if let Some(p) = m.split(' ').nth(1).map(|p| p.replace("\\040", " "))
                && (p.starts_with("/media/") || p.starts_with("/run/media/") || p.starts_with("/mnt/")) {
                    places.push((p.rsplit('/').next().unwrap_or("Disk").into(), p.into()));
                }
        }
        let mut f = Files {
            dir,
            entries: vec![],
            err: None,
            list: List::default(),
            marks: HashSet::new(),
            hidden: false,
            sort: Sort::Name,
            filter: None,
            prompt: None,
            places,
            preview: Preview::None,
            preview_of: None,
            dir_mtime: None,
            done: Default::default(),
            wake,
            busy: 0,
            screen: None,
            trashed: vec![],
            geo: (0, 80, 1, 20),
            back: vec![],
            said: None,
        };
        f.reload(None);
        f
    }

    fn reload(&mut self, select: Option<&Path>) {
        let keep = select.map(Path::to_path_buf).or_else(|| self.current().map(|e| e.path.clone()));
        self.dir_mtime = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        match read_dir(&self.dir, self.hidden, self.sort) {
            Ok(v) => {
                self.entries = v;
                self.err = None;
            }
            Err(e) => {
                self.entries.clear();
                self.err = Some(match e.kind() {
                    io::ErrorKind::PermissionDenied => "You do not have permission to look in here".into(),
                    io::ErrorKind::NotFound => "This folder is not here any more".into(),
                    _ => e.to_string(),
                });
            }
        }
        let live: HashSet<&PathBuf> = self.entries.iter().map(|e| &e.path).collect();
        self.marks.retain(|p| live.contains(p));
        if let Some(k) = keep
            && let Some(i) = self.shown().iter().position(|e| e.path == k) {
                self.list.sel = i;
            }
        self.preview_of = None;
    }

    fn shown(&self) -> Vec<&Entry> {
        match &self.filter {
            Some(f) if !f.text.is_empty() => {
                let mut v: Vec<(i32, &Entry)> = self.entries.iter().filter_map(|e| Some((fuzzy(&f.text, &e.name)?, e))).collect();
                v.sort_by_key(|x| std::cmp::Reverse(x.0));
                v.into_iter().map(|x| x.1).collect()
            }
            _ => self.entries.iter().collect(),
        }
    }

    fn current(&self) -> Option<&Entry> {
        self.shown().get(self.list.sel).copied()
    }

    fn go(&mut self, d: PathBuf) {
        if d == self.dir {
            return;
        }
        let from = std::mem::replace(&mut self.dir, d);
        let up = from.parent() == Some(self.dir.as_path());
        self.filter = None;
        self.marks.clear();
        self.list = List::default();
        self.reload(up.then_some(from.as_path()));
        self.back.push(from);
    }

    fn up(&mut self) {
        if let Some(p) = self.dir.parent().map(Path::to_path_buf) {
            self.go(p);
        }
    }

    fn open(&mut self, cx: &mut Cx) {
        if let Some(e) = self.current().cloned() {
            if e.dir {
                self.go(e.path);
            } else {
                cx.cmd(Cmd::OpenPath(e.path));
            }
        }
    }

    /// Marked files, or the one under the cursor.
    fn targets(&self) -> Vec<PathBuf> {
        if self.marks.is_empty() {
            self.current().map(|e| vec![e.path.clone()]).unwrap_or_default()
        } else {
            self.entries.iter().filter(|e| self.marks.contains(&e.path)).map(|e| e.path.clone()).collect()
        }
    }

    /// Small news goes in the footer; it becomes a notification only when nobody is
    /// looking at this window.
    fn say(&mut self, cx: &mut Cx, title: &str, body: &str) {
        if cx.focused {
            self.said = Some((title.into(), body.into(), cx.t + 4.0));
        } else {
            cx.toast(title, body);
        }
    }

    fn paste_files(&mut self, cx: &mut Cx) {
        let (src, cut) = {
            let mut p = PASTE.lock().unwrap();
            let r = p.clone();
            if p.1 {
                *p = Default::default();
            }
            r
        };
        if src.is_empty() {
            return self.say(cx, "Nothing to paste", "Copy files with C or cut them with X first");
        }
        let (dir, done, wake) = (self.dir.clone(), self.done.clone(), self.wake.clone());
        self.busy += 1;
        std::thread::spawn(move || {
            let (mut ok, mut err, mut last) = (0, None, None);
            for s in &src {
                let Some(name) = s.file_name() else { continue };
                let same = s.parent() == Some(dir.as_path());
                if cut && same {
                    continue;
                }
                if dir.starts_with(s) {
                    err = Some(format!("{} cannot go inside itself", name.to_string_lossy()));
                    continue;
                }
                let to = free_name(&dir.join(name));
                match if cut { move_tree(s, &to) } else { copy_tree(s, &to) } {
                    Ok(()) => {
                        ok += 1;
                        last = Some(to);
                    }
                    Err(e) => err = Some(format!("{}: {e}", name.to_string_lossy())),
                }
            }
            done.lock().unwrap().push(Done::Paste { ok, err, last });
            wake();
        });
    }

    fn trash_targets(&mut self, cx: &mut Cx) {
        let root = trash_dir();
        let t = self.targets();
        if t.is_empty() {
            return;
        }
        if self.dir.starts_with(&root) {
            return self.say(cx, "Already in the trash", "Press Shift+Delete to remove it for good");
        }
        let (mut moved, mut err) = (vec![], None);
        for p in t {
            match trash(&p, &root) {
                Ok((to, inf)) => moved.push((to, inf, p)),
                Err(e) => err = Some(format!("{}: {e}", p.display())),
            }
        }
        if !moved.is_empty() {
            let what = if moved.len() == 1 { moved[0].2.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { format!("{} items", moved.len()) };
            self.say(cx, "Moved to trash", &format!("{what}. Press U to undo"));
            self.trashed.push(moved);
        }
        if let Some(e) = err {
            cx.alert("Could not move to trash", &e);
        }
        self.marks.clear();
        self.reload(None);
    }

    fn untrash(&mut self, cx: &mut Cx) {
        let Some(v) = self.trashed.pop() else { return self.say(cx, "Nothing to undo", "Only files trashed from this window can be brought back here") };
        let mut last = None;
        for (at, inf, orig) in v {
            let to = free_name(&orig);
            match move_tree(&at, &to) {
                Ok(()) => {
                    let _ = fs::remove_file(inf);
                    last = Some(to);
                }
                Err(e) => cx.alert("Could not restore", &format!("{}: {e}", orig.display())),
            }
        }
        self.reload(last.as_deref());
    }

    fn finish_prompt(&mut self, kind: Prompt, v: &str, cx: &mut Cx) {
        if v.is_empty() {
            return;
        }
        if !matches!(kind, Prompt::Go) && (v.contains('/') || v == "." || v == "..") {
            return cx.alert("That name will not work", "Names cannot contain a slash");
        }
        let to = self.dir.join(v);
        let taken = fs::symlink_metadata(&to).is_ok();
        let r = match kind {
            Prompt::Go => {
                let p = crate::cmd::expand(v);
                let p = if p.is_absolute() { p } else { self.dir.join(p) };
                match fs::canonicalize(&p) {
                    Ok(p) if p.is_dir() => self.go(p),
                    Ok(p) => cx.cmd(Cmd::OpenPath(p)),
                    Err(_) => cx.alert("No such place", &p.display().to_string()),
                }
                return;
            }
            Prompt::Rename(p) if p == to => return,
            _ if taken => Err(io::Error::other(format!("{v} already exists"))),
            Prompt::Rename(p) => fs::rename(p, &to),
            Prompt::NewDir => fs::create_dir(&to),
            Prompt::NewFile => fs::File::create_new(&to).map(|_| ()),
        };
        match r {
            Ok(()) => self.reload(Some(&to)),
            Err(e) => cx.alert("That did not work", &e.to_string()),
        }
    }

    fn want_preview(&mut self) {
        let cur = self.current().map(|e| e.path.clone());
        if self.preview_of == cur {
            return;
        }
        self.preview_of = cur.clone();
        let Some(p) = cur else {
            self.preview = Preview::None;
            return;
        };
        self.preview = Preview::Loading;
        let (done, wake, hidden) = (self.done.clone(), self.wake.clone(), self.hidden);
        std::thread::spawn(move || {
            let v = make_preview(&p, hidden);
            done.lock().unwrap().push(Done::Preview(p, v));
            wake();
        });
    }

    fn mark(&mut self) {
        if let Some(p) = self.current().map(|e| e.path.clone()) {
            if !self.marks.remove(&p) {
                self.marks.insert(p);
            }
            self.list.step(1, self.shown().len());
        }
    }

    fn draw_preview(&mut self, b: &mut Buffer, r: Rect, cx: &Cx) {
        let th = cx.theme;
        let Some(e) = self.current().cloned() else { return };
        let info = if e.dir { String::new() } else { human(e.size) };
        b.text_max(r.x, r.y, r.w, &e.name, Style::fg(th.text).bold());
        let mode = fs::symlink_metadata(&e.path).map(|m| m.mode()).unwrap_or(0);
        let rwx: String = (0..9).map(|i| if mode & (0o400 >> i) != 0 { "rwxrwxrwx".as_bytes()[i] as char } else { '-' }).collect();
        let mut sub = format!("{rwx}  {info}");
        if e.link
            && let Ok(t) = fs::read_link(&e.path) {
                sub = format!("→ {}", t.display());
            }
        b.text_max(r.x, r.y + 1, r.w, &sub, Style::fg(th.muted));
        let c = Rect::new(r.x, r.y + 3, r.w, r.h - 3);
        match &self.preview {
            Preview::None | Preview::Loading => {}
            Preview::Info(s) => {
                b.text_max(c.x, c.y, c.w, s, Style::fg(th.muted));
            }
            Preview::Image(p) => p.draw(b, Rect { h: c.h.min(c.w * p.size.1 as i32 / (p.size.0 as i32 * 2).max(1) + 1), ..c }, cx.t as f32, false, 1.0, (0.0, 0.0), th.bg),
            Preview::Dir(v, n) => {
                if *n == 0 {
                    b.text(c.x, c.y, "Empty folder", Style::fg(th.muted));
                }
                for (i, e) in v.iter().take(c.h.max(0) as usize).enumerate() {
                    let (g, col) = glyph(e, th);
                    b.text(c.x, c.y + i as i32, g, Style::fg(col));
                    b.text_max(c.x + 2, c.y + i as i32, c.w - 2, &e.name, Style::fg(if e.dir { th.text } else { th.muted }));
                }
            }
            Preview::Text(l) => {
                for (i, (s, t)) in l.iter().take(c.h.max(0) as usize).enumerate() {
                    let mut x = c.x;
                    for (ch, k) in s.chars().zip(t) {
                        let w = char_width(ch);
                        if x + w > c.right() {
                            break;
                        }
                        if w > 0 {
                            b.put(x, c.y + i as i32, ch, Style::fg(syntax::color(*k, th).mix(th.bg, 0.12)));
                        }
                        x += w;
                    }
                }
            }
        }
    }
}

impl App for Files {
    fn title(&self) -> String {
        // The full path is at the top of the window already.
        if self.dir == crate::cmd::home() {
            return "Home".into();
        }
        self.dir.file_name().map_or_else(|| "/".into(), |n| n.to_string_lossy().into_owned())
    }
    fn icon(&self) -> &'static str {
        "~/"
    }
    fn size(&self) -> (i32, i32) {
        (100, 28)
    }

    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        self.screen = None;
        let side = if b.w >= 64 { 16 } else { 0 };
        let prev = if b.w >= 88 { (b.w - side) * 2 / 5 } else { 0 };
        let lw = b.w - side - prev;
        let rows = b.h - 2;
        self.geo = (side, lw, 1, rows);

        if side > 0 {
            b.fill(Rect::new(0, 0, side, b.h - 1), th.surface);
            for (i, (n, p)) in self.places.iter().enumerate() {
                let y = 1 + i as i32;
                if y >= b.h - 1 {
                    break;
                }
                let on = *p == self.dir;
                if on {
                    b.put(0, y, '▌', Style::fg(th.accent));
                }
                b.text_max(2, y, side - 3, n, Style::fg(if on { th.text } else { th.muted }));
            }
        }

        // Path as breadcrumbs, dropping leading parts when it is too long.
        let path = tilde(&self.dir);
        let mut parts: Vec<&str> = path.split('/').collect();
        while parts.len() > 2 && text_width(&parts.join(" / ")) > lw - 14 {
            parts.remove(0);
        }
        let mut x = side + 1;
        for (i, p) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            x = b.text_max(x, 0, side + lw - 12 - x, p, if last { Style::fg(th.accent).bold() } else { Style::fg(th.muted) });
            if !last || path == "/" {
                x = b.text(x, 0, " / ", Style::fg(th.border));
            }
        }

        let shown: Vec<Entry> = self.shown().into_iter().cloned().collect();
        self.list.fit(shown.len(), rows);
        let count = if self.marks.is_empty() { format!("{} {} ", shown.len(), if shown.len() == 1 { "item" } else { "items" }) } else { format!("{} marked ", self.marks.len()) };
        b.text_right(side + lw, 0, &count, Style::fg(if self.marks.is_empty() { th.muted } else { th.warn }));
        if let Some(e) = &self.err {
            b.text_center(Rect::new(side, 0, lw, b.h), b.h / 2, e, Style::fg(th.warn));
        } else if shown.is_empty() {
            let m = if self.filter.is_some() { "Nothing matches" } else { "Nothing in here yet" };
            b.text_center(Rect::new(side, 0, lw, b.h), b.h / 2, m, Style::fg(th.muted));
        }
        let cut = PASTE.lock().unwrap().clone();
        let wide = lw >= 44;
        for (i, e) in shown.iter().enumerate().skip(self.list.top).take(rows as usize) {
            let y = 1 + (i - self.list.top) as i32;
            let sel = i == self.list.sel;
            let marked = self.marks.contains(&e.path);
            if sel {
                b.tint(Rect::new(side, y, lw - 1, 1), if cx.focused { th.sel } else { th.surface });
            }
            if marked {
                b.put(side, y, '▌', Style::fg(th.warn));
            }
            let (g, col) = glyph(e, th);
            b.text(side + 1, y, g, Style::fg(col).bold());
            let fade = cut.1 && cut.0.contains(&e.path) || e.name.starts_with('.');
            let mut st = Style::fg(if fade { th.muted } else if marked { th.warn } else { th.text });
            if e.dir {
                st = st.bold();
            }
            if e.link {
                st = st.italic();
            }
            b.text_max(side + 3, y, lw - 5 - if wide { 17 } else { 0 }, &e.name, st);
            if wide {
                if !e.dir {
                    b.text_right(side + lw - 11, y, &human(e.size), Style::fg(th.muted));
                }
                b.text_right(side + lw - 2, y, &age(e.mtime), Style::fg(th.muted));
            }
        }
        b.scrollbar(side + lw - 1, 1, rows, self.list.top, rows as usize, shown.len(), th.bg, th.border);

        if prev > 0 {
            self.want_preview();
            b.vline(side + lw, 0, b.h - 1, '│', Style::fg(th.border));
            self.draw_preview(b, Rect::new(side + lw + 2, 1, prev - 3, b.h - 3), cx);
        }

        if self.said.as_ref().is_some_and(|s| cx.t >= s.2) {
            self.said = None;
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        let field = match (&self.prompt, &self.filter) {
            (Some((k, i)), _) => Some((
                match k {
                    Prompt::Rename(_) => " Rename ",
                    Prompt::NewDir => " New folder ",
                    Prompt::NewFile => " New file ",
                    Prompt::Go => " Go to ",
                },
                i,
            )),
            (None, Some(f)) => Some((" Filter ", f)),
            _ => None,
        };
        if let Some((label, input)) = field {
            let x = b.text(0, y, label, Style::fg(th.on(th.accent)).on(th.accent).bold()) + 1;
            let c = input.draw(b, x, y, b.w - x - 1, Style::fg(th.text));
            self.screen = Some((c, y, CursorShape::Bar));
        } else if self.busy > 0 {
            let spin = ["|", "/", "-", "\\"][(cx.t * 8.0) as usize % 4];
            b.text(1, y, &format!("{spin} Copying…"), Style::fg(th.accent));
        } else if let Some((title, body, _)) = &self.said {
            let x = b.text(1, y, title, Style::fg(th.accent).bold()) + 2;
            b.text_max(x, y, b.w - x - 1, body, Style::fg(th.text));
        } else {
            hints(
                b,
                1,
                y,
                b.w - 2,
                &[("Enter", "open"), ("Space", "mark"), ("C", "copy"), ("X", "cut"), ("V", "paste"), ("D", "trash"), ("R", "rename"), ("N", "folder"), ("/", "filter"), (".", "hidden"), ("S", "sort"), ("T", "terminal")],
                th,
            );
        }
    }

    fn cursor(&self) -> Option<Cursor> {
        self.screen
    }

    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        if let Some((kind, mut input)) = self.prompt.take() {
            match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => self.finish_prompt(kind, input.text.trim(), cx),
                _ => {
                    input.key(&k);
                    self.prompt = Some((kind, input));
                }
            }
            return;
        }
        let n = self.shown().len();
        let page = self.geo.3 - 1;
        if self.filter.is_some() {
            match k.code {
                KeyCode::Esc => {
                    let keep = self.current().map(|e| e.path.clone());
                    self.filter = None;
                    self.reload(keep.as_deref());
                }
                KeyCode::Enter => self.open(cx),
                KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                    self.list.key(&k, n, page);
                }
                _ => {
                    if self.filter.as_mut().unwrap().key(&k) {
                        self.list = List::default();
                    }
                }
            }
            return;
        }
        if self.list.key(&k, n, page) {
            return;
        }
        let ctrl = k.modifiers.contains(CTRL);
        if k.modifiers.contains(ALT) {
            return;
        }
        match k.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') if !ctrl => self.open(cx),
            KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') if !ctrl => self.up(),
            KeyCode::Char('j') => self.list.step(1, n),
            KeyCode::Char('k') => self.list.step(-1, n),
            KeyCode::Char('g') => self.list.sel = 0,
            KeyCode::Char('G') => self.list.sel = n.saturating_sub(1),
            KeyCode::Char(' ') | KeyCode::Insert => self.mark(),
            KeyCode::Char('a') => {
                if self.marks.len() == self.entries.len() {
                    self.marks.clear();
                } else {
                    self.marks = self.entries.iter().map(|e| e.path.clone()).collect();
                }
            }
            KeyCode::Char(c @ ('c' | 'x')) => {
                let t = self.targets();
                if !t.is_empty() {
                    let what = if t.len() == 1 { t[0].file_name().unwrap_or_default().to_string_lossy().into_owned() } else { format!("{} items", t.len()) };
                    self.say(cx, if c == 'c' { "Copied" } else { "Cut" }, &format!("{what}. Press V where it should go"));
                    *PASTE.lock().unwrap() = (t, c == 'x');
                    self.marks.clear();
                }
            }
            KeyCode::Char('v') => self.paste_files(cx),
            KeyCode::Delete if k.modifiers.contains(crate::keys::SHIFT) => {
                // Permanent removal is only offered inside the trash itself.
                let root = trash_dir();
                if !self.dir.starts_with(root.join("files")) {
                    return self.say(cx, "Use D to move to trash", "Only things already in the trash can be removed for good");
                }
                let t = self.targets();
                if !t.is_empty() {
                    let what = if t.len() == 1 { "this item".to_string() } else { format!("{} items", t.len()) };
                    cx.cmd(Cmd::Ask(format!("Remove {what} for good? This cannot be undone."), Box::new(Cmd::Purge(t))));
                }
            }
            KeyCode::Char('d') | KeyCode::Delete => self.trash_targets(cx),
            KeyCode::Char('u') => self.untrash(cx),
            KeyCode::Char('r') | KeyCode::F(2) => {
                if let Some(e) = self.current() {
                    let i = Input::new(&e.name);
                    self.prompt = Some((Prompt::Rename(e.path.clone()), if e.dir { i } else { i.before_extension() }));
                }
            }
            KeyCode::Char('n') => self.prompt = Some((Prompt::NewDir, Input::default())),
            KeyCode::Char('N' | 'f') => self.prompt = Some((Prompt::NewFile, Input::default())),
            KeyCode::Char(':') => self.prompt = Some((Prompt::Go, Input::new(&format!("{}/", tilde(&self.dir).trim_end_matches('/'))))),
            KeyCode::Char('/') => {
                self.filter = Some(Input::default());
                self.list = List::default();
            }
            KeyCode::Char('.') => {
                self.hidden = !self.hidden;
                self.reload(None);
            }
            KeyCode::Char('s') => {
                let (s, n) = match self.sort {
                    Sort::Name => (Sort::Time, "newest first"),
                    Sort::Time => (Sort::Size, "largest first"),
                    Sort::Size => (Sort::Name, "by name"),
                };
                self.sort = s;
                self.reload(None);
                self.say(cx, "Sorted", n);
            }
            KeyCode::Char('e') => {
                if let Some(e) = self.current().filter(|e| !e.dir) {
                    cx.cmd(Cmd::Edit(e.path.clone()));
                }
            }
            KeyCode::Char('t') => cx.cmd(Cmd::RunIn(String::new(), self.dir.clone())),
            KeyCode::Char('~') => self.go(home()),
            KeyCode::Char('-') => {
                if let Some(d) = self.back.pop() {
                    self.go(d);
                    self.back.pop();
                }
            }
            KeyCode::F(5) => self.reload(None),
            KeyCode::Esc => self.marks.clear(),
            _ => {}
        }
    }

    fn mouse(&mut self, m: Mouse, cx: &mut Cx) {
        let (side, lw, top, rows) = self.geo;
        let row = m.y - top;
        let in_list = m.x >= side && m.x < side + lw && row >= 0 && row < rows;
        let hit = in_list.then_some(self.list.top + row.max(0) as usize).filter(|&i| i < self.shown().len());
        match m.kind {
            MouseEventKind::ScrollUp => self.list.step(-3, self.shown().len()),
            MouseEventKind::ScrollDown => self.list.step(3, self.shown().len()),
            MouseEventKind::Down(MouseButton::Left) if m.x < side => {
                if let Some((_, p)) = self.places.get((m.y - 1).max(0) as usize).cloned().filter(|_| m.y > 0) {
                    self.go(p);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(i) = hit {
                    self.list.sel = i;
                    if m.mods.contains(CTRL) {
                        self.mark();
                        self.list.sel = i;
                    } else if m.clicks == 2 {
                        self.open(cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn menu(&mut self, x: i32, y: i32) -> Vec<(String, Cmd)> {
        let (side, _, top, rows) = self.geo;
        let row = y - top;
        let hit = x >= side && row >= 0 && row < rows && self.list.top + (row as usize) < self.shown().len();
        if hit {
            self.list.sel = self.list.top + row as usize;
        }
        let k = |c| Cmd::Key(KeyEvent::new(KeyCode::Char(c), crossterm::event::KeyModifiers::NONE));
        let mut v: Vec<(String, Cmd)> = vec![];
        if hit {
            v.push(("Open".into(), Cmd::Key(KeyEvent::new(KeyCode::Enter, crossterm::event::KeyModifiers::NONE))));
            v.extend([("Edit", 'e'), ("Copy", 'c'), ("Cut", 'x'), ("Rename", 'r'), ("Move to trash", 'd')].map(|(l, c)| (l.into(), k(c))));
        }
        v.extend([("Paste", 'v'), ("New folder", 'n'), ("New file", 'f'), ("Terminal here", 't')].map(|(l, c)| (l.into(), k(c))));
        v
    }

    fn paste(&mut self, s: &str, _cx: &mut Cx) {
        if let Some((_, i)) = &mut self.prompt {
            i.insert(s);
        } else if let Some(f) = &mut self.filter {
            f.insert(s);
        }
    }

    fn poll(&mut self, cx: &mut Cx) -> bool {
        let mut dirty = false;
        let done = std::mem::take(&mut *self.done.lock().unwrap());
        for d in done {
            dirty = true;
            match d {
                Done::Preview(p, v) => {
                    if self.preview_of.as_ref() == Some(&p) {
                        self.preview = v;
                    }
                }
                Done::Paste { ok, err, last } => {
                    self.busy = self.busy.saturating_sub(1);
                    if let Some(e) = err {
                        cx.alert("Some files were not pasted", &e);
                    } else if ok > 0 {
                        self.say(cx, "Pasted", &format!("{ok} {}", if ok == 1 { "item" } else { "items" }));
                    }
                    self.reload(last.as_deref());
                }
            }
        }
        // Notice changes made by other programs.
        let m = fs::metadata(&self.dir).and_then(|m| m.modified()).ok();
        if m != self.dir_mtime {
            self.reload(None);
            dirty = true;
        }
        dirty
    }

    fn fps(&self) -> u32 {
        if self.busy > 0 {
            8
        } else if matches!(&self.preview, Preview::Image(p) if p.animated()) {
            12
        } else if self.said.is_some() {
            2
        } else {
            0
        }
    }

    fn unsaved(&self) -> Option<String> {
        (self.busy > 0).then(|| "Files are still being copied. The copy will carry on in the background. Close the window?".into())
    }

    fn cwd(&self) -> Option<PathBuf> {
        Some(self.dir.clone())
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("files", Some(self.dir.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tui-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "file9", "File1", "abc"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["abc", "File1", "file9", "file10"]);
    }

    #[test]
    fn copies_never_overwrite() {
        let d = tmp("copy");
        fs::create_dir(d.join("a")).unwrap();
        fs::write(d.join("a/x.txt"), "1").unwrap();
        std::os::unix::fs::symlink("x.txt", d.join("a/l")).unwrap();
        let to = free_name(&d.join("a"));
        assert_eq!(to, d.join("a (2)"));
        copy_tree(&d.join("a"), &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("x.txt")).unwrap(), "1");
        assert!(fs::symlink_metadata(to.join("l")).unwrap().is_symlink());
        assert_eq!(free_name(&d.join("a/x.txt")), d.join("a/x (2).txt"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn trash_follows_the_spec_and_restores() {
        let d = tmp("trash");
        let f = d.join("my file.txt");
        fs::write(&f, "hi").unwrap();
        let (to, inf) = trash(&f, &d.join("Trash")).unwrap();
        assert!(!f.exists() && to.exists());
        let i = fs::read_to_string(&inf).unwrap();
        assert!(i.starts_with("[Trash Info]\nPath=/") && i.contains("my%20file.txt"), "{i}");
        move_tree(&to, &f).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "hi");
        fs::remove_dir_all(d).unwrap();
    }
}
