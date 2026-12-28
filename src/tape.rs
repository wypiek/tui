//! Recording the screen, and playing it back.
//!
//! A recording is an asciicast, version 2: a line of JSON about the screen, then one per
//! change. It stays text, so it is small, sharp at any size, and asciinema plays it too.

use std::fs::File;
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct Tape {
    out: BufWriter<File>,
    start: Instant,
    size: (i32, i32),
}

fn quoted(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 16);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c < ' ' || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl Tape {
    pub fn new(p: &Path, w: i32, h: i32) -> io::Result<Tape> {
        let mut out = BufWriter::new(File::create_new(p)?);
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        writeln!(out, r#"{{"version": 2, "width": {w}, "height": {h}, "timestamp": {at}, "title": "TUI", "env": {{"TERM": "xterm-256color"}}}}"#)?;
        Ok(Tape { out, start: Instant::now(), size: (w, h) })
    }

    pub fn add(&mut self, b: &[u8], w: i32, h: i32) -> io::Result<()> {
        let t = self.start.elapsed().as_secs_f64();
        if self.size != (w, h) {
            self.size = (w, h);
            writeln!(self.out, r#"[{t:.4}, "r", "{w}x{h}"]"#)?;
        }
        writeln!(self.out, r#"[{t:.4}, "o", {}]"#, quoted(&String::from_utf8_lossy(b)))
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Read a JSON string from the start of `s`.
fn string(s: &str) -> Option<String> {
    let mut o = String::new();
    let mut it = s.strip_prefix('"')?.chars();
    let hex = |it: &mut std::str::Chars| u32::from_str_radix(&it.by_ref().take(4).collect::<String>(), 16).ok();
    loop {
        match it.next()? {
            '"' => return Some(o),
            '\\' => match it.next()? {
                'n' => o.push('\n'),
                'r' => o.push('\r'),
                't' => o.push('\t'),
                'b' => o.push('\u{8}'),
                'f' => o.push('\u{c}'),
                'u' => {
                    let mut c = hex(&mut it)?;
                    if (0xd800..0xdc00).contains(&c) && it.as_str().starts_with("\\u") {
                        it.nth(1);
                        c = 0x10000 + ((c - 0xd800) << 10) + (hex(&mut it)?.wrapping_sub(0xdc00) & 0x3ff);
                    }
                    o.push(char::from_u32(c).unwrap_or('\u{fffd}'));
                }
                c => o.push(c),
            },
            c => o.push(c),
        }
    }
}

/// One line of a recording: when, what kind, and the text.
fn event(l: &str) -> Option<(f64, char, String)> {
    let (t, rest) = l.trim().strip_prefix('[')?.split_once(',')?;
    let k = string(rest.trim_start())?;
    let (_, d) = rest.trim_start()[k.len() + 2..].split_once(',')?;
    Some((t.trim().parse().ok()?, k.chars().next()?, string(d.trim_start())?))
}

/// A number in the first line. Enough JSON for what is asked of it.
fn field(head: &str, name: &str) -> Option<u32> {
    let s = head.split_once(&format!("\"{name}\""))?.1.trim_start().strip_prefix(':')?.trim_start();
    s[..s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len())].parse().ok()
}

/// `tui play FILE`. Returns the exit code.
pub fn play(p: &str) -> i32 {
    match show(p) {
        Ok(()) => 0,
        Err(e) => {
            crate::leave();
            eprintln!("tui: {p}: {e}");
            1
        }
    }
}

fn show(p: &str) -> io::Result<()> {
    let mut lines = io::BufReader::new(File::open(p)?).lines();
    let head = lines.next().transpose()?.unwrap_or_default();
    if field(&head, "version") != Some(2) {
        return Err(io::Error::other("not a recording TUI can play"));
    }
    let need = (field(&head, "width").unwrap_or(80), field(&head, "height").unwrap_or(24));
    let (w, h) = crossterm::terminal::size()?;
    if need.0 > w as u32 || need.1 > h as u32 {
        return Err(io::Error::other(format!("needs a terminal of {} by {}, and this one is {w} by {h}", need.0, need.1)));
    }
    crate::enter(true)?;
    let (tx, stop) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut b = [0; 64];
        while let Ok(n) = io::stdin().lock().read(&mut b) {
            // Escape, Ctrl+C or q. Longer sequences are other keys and the like.
            if n == 0 || matches!(b[..n], [27 | 3 | b'q']) {
                let _ = tx.send(());
                return;
            }
        }
    });
    let (start, mut skip) = (Instant::now(), 0.0);
    let mut last = 0.0;
    for l in lines {
        let Some((t, k, d)) = event(&l?) else { continue };
        // Nobody wants to sit through a long pause.
        skip += (t - last - 3.0_f64).max(0.0);
        last = t;
        let due = Duration::try_from_secs_f64((t - skip).max(0.0)).unwrap_or_default();
        if stop.recv_timeout(due.saturating_sub(start.elapsed())).is_ok() {
            break;
        }
        if k == 'o' {
            let mut o = io::stdout().lock();
            o.write_all(d.as_bytes())?;
            o.flush()?;
        }
    }
    crate::leave();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_recorded_can_be_read_back() {
        let p = std::env::temp_dir().join(format!("tui-tape-{}.cast", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let what = "\x1b[1;2H\"żółw\" \\ 🦀\r\n\u{7f}";
        let mut t = Tape::new(&p, 80, 24).unwrap();
        t.add(what.as_bytes(), 80, 24).unwrap();
        t.add(b"x", 100, 30).unwrap();
        t.finish().unwrap();
        let s = std::fs::read_to_string(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        let l: Vec<&str> = s.lines().collect();
        assert_eq!((field(l[0], "version"), field(l[0], "width"), field(l[0], "height")), (Some(2), Some(80), Some(24)));
        let e: Vec<_> = l[1..].iter().map(|l| event(l).unwrap()).map(|e| (e.1, e.2)).collect();
        assert_eq!(e, [('o', what.to_string()), ('r', "100x30".into()), ('o', "x".into())]);
    }

    #[test]
    fn recordings_from_elsewhere_are_understood() {
        assert_eq!(event(r#"[1.5,"o","a\n\ud83e\udd80\/"]"#), Some((1.5, 'o', "a\n🦀/".into())));
        assert_eq!(event("[1.5]"), None);
        assert_eq!(event("nonsense"), None);
    }
}
