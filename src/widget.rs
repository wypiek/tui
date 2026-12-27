//! Bar widgets: small files that say which command to run and how often. What the
//! command prints is what the bar shows. `runner` does the running.
//!
//! TUI comes with a few. Yours live in `~/.config/tui/widgets`.

use crate::cmd::Cmd;
use crate::gfx::{Style, ellipsize, text_width};
use crate::runner::Run;
use crate::theme::Theme;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    pub name: String,
    pub about: String,
    pub command: String,
    /// Programs it cannot do without.
    pub needs: Vec<String>,
    /// How long to wait before running the command again.
    pub every: Duration,
    /// The most columns it may take.
    pub width: i32,
    pub click: Option<Click>,
    pub up: Option<Cmd>,
    pub down: Option<Cmd>,
    /// One of yours, or changed by you.
    pub own: bool,
    /// Done by TUI itself, with no command.
    pub native: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    Cmd(Cmd),
    /// Copy what it shows.
    Copy,
}

/// What a running widget has to say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub line: String,
    /// Why there is nothing to show, when something went wrong.
    pub error: Option<String>,
}

const OURS: &[(&str, &str)] = &[
    ("weather", include_str!("widgets/weather.toml")),
    ("todo", include_str!("widgets/todo.toml")),
    ("disk", include_str!("widgets/disk.toml")),
    ("packages", include_str!("widgets/packages.toml")),
    ("address", include_str!("widgets/address.toml")),
    ("utc", include_str!("widgets/utc.toml")),
];

const TEMPLATE: &str = r#"# A widget for the bar. Changes show as soon as you save.
about = "What it does, for the list in Settings"

# The bar shows the last line this prints. Print nothing to hide the widget.
command = "date '+week %V'"

# How long to wait before running it again, such as "5s", "10m" or "1h". A command
# that keeps running is left alone, and each new line it prints replaces the last.
every = "10s"

# What a click does, in the same words as key bindings.
# click = "run htop"
"#;

/// Yours, as last read.
static USER: RwLock<Vec<Widget>> = RwLock::new(vec![]);
/// The ones in the bar.
static LIVE: Mutex<BTreeMap<String, (Widget, Run)>> = Mutex::new(BTreeMap::new());

fn every(v: &toml::Value) -> Option<Duration> {
    let s = match v {
        toml::Value::Integer(n) => n.to_string(),
        v => v.as_str()?.trim().to_string(),
    };
    let at = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let unit = match s[at..].trim() {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        _ => return None,
    };
    let n = s[..at].parse::<u64>().ok()?.checked_mul(unit)?;
    (1..=7 * 24 * 3600).contains(&n).then(|| Duration::from_secs(n))
}

impl Widget {
    /// Read a widget file. Problems that can be worked around come back as text.
    pub fn parse(name: &str, s: &str) -> Result<(Widget, Vec<String>), String> {
        let t: toml::Table = s.parse().map_err(|e: toml::de::Error| {
            let line = e.span().map(|r| s[..r.start.min(s.len())].lines().count().max(1)).unwrap_or(1);
            format!("line {line}: {}", e.message())
        })?;
        let mut w = Widget {
            name: name.into(),
            about: String::new(),
            command: String::new(),
            needs: vec![],
            every: Duration::from_secs(10),
            width: 30,
            click: None,
            up: None,
            down: None,
            own: true,
            native: false,
        };
        let mut errs = vec![];
        for (k, v) in &t {
            let text = v.as_str().map(str::to_string);
            let r = match (k.as_str(), text) {
                ("every", _) => every(v).map(|d| w.every = d).ok_or("every must be a time such as \"30s\", \"10m\" or \"1h\"".to_string()),
                ("width", _) => match v.as_integer() {
                    Some(n @ 1..=100) => {
                        w.width = n as i32;
                        Ok(())
                    }
                    _ => Err("width must be a number from 1 to 100".into()),
                },
                ("about", Some(s)) => {
                    w.about = s;
                    Ok(())
                }
                ("command", Some(s)) => {
                    w.command = s;
                    Ok(())
                }
                ("needs", Some(s)) => {
                    w.needs = s.split_whitespace().map(String::from).collect();
                    Ok(())
                }
                ("click", Some(s)) if s.trim() == "copy" => {
                    w.click = Some(Click::Copy);
                    Ok(())
                }
                ("click", Some(s)) => Cmd::parse(&s).map(|c| w.click = Some(Click::Cmd(c))).map_err(|e| format!("click: {e}")),
                ("up", Some(s)) => Cmd::parse(&s).map(|c| w.up = Some(c)).map_err(|e| format!("up: {e}")),
                ("down", Some(s)) => Cmd::parse(&s).map(|c| w.down = Some(c)).map_err(|e| format!("down: {e}")),
                ("about" | "command" | "needs" | "click" | "up" | "down", None) => Err(format!("{k} needs text in quotes")),
                _ => Err(format!("there is no setting called `{k}`")),
            };
            errs.extend(r.err());
        }
        if w.command.trim().is_empty() {
            return Err(errs.into_iter().next().unwrap_or_else(|| "it has no command".into()));
        }
        Ok((w, errs))
    }

    /// The first program it needs that is not on this machine.
    pub fn missing(&self) -> Option<&str> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        self.needs.iter().map(String::as_str).find(|n| !std::env::split_paths(&path).any(|d| d.join(n).is_file()))
    }
}

/// The one that is more than a line of text; see `music`.
pub const MUSIC: &str = "music";

fn ours() -> impl Iterator<Item = Widget> {
    let m = Widget::parse(MUSIC, "about = \"What is playing, with buttons for back, pause and next. Scroll over it for the volume\"\ncommand = \"-\"").expect("ours").0;
    let m = Widget { own: false, native: true, command: String::new(), ..m };
    std::iter::once(m).chain(OURS.iter().map(|(n, s)| Widget { own: false, ..Widget::parse(n, s).expect("ours").0 }))
}

/// The widgets TUI comes with, then yours.
pub fn all() -> Vec<Widget> {
    let user = USER.read().unwrap();
    let mut v: Vec<Widget> = ours().map(|w| user.iter().find(|u| u.name == w.name).cloned().unwrap_or(w)).collect();
    v.extend(user.iter().filter(|u| u.name != MUSIC && !OURS.iter().any(|o| o.0 == u.name)).cloned());
    v
}

pub fn get(name: &str) -> Option<Widget> {
    USER.read().unwrap().iter().find(|w| w.name == name).cloned().or_else(|| ours().find(|w| w.name == name))
}

pub fn dir() -> PathBuf {
    crate::config::dir().join("widgets")
}

pub fn file(name: &str) -> PathBuf {
    dir().join(format!("{name}.toml"))
}

fn files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
    v.sort();
    v
}

/// Your files and when each last changed, to notice edits.
pub fn stamp() -> Vec<(PathBuf, Option<SystemTime>)> {
    files().into_iter().map(|p| (p.clone(), std::fs::metadata(&p).and_then(|m| m.modified()).ok())).collect()
}

/// Read your files again. Returns what is wrong with them.
pub fn scan() -> Vec<String> {
    let (mut v, mut errs) = (vec![], vec![]);
    for p in files() {
        let Some(name) = p.file_stem().and_then(|n| n.to_str()).map(String::from) else { continue };
        if crate::theme::slug(&name) != name {
            errs.push(format!("Widget {name}: name the file with small letters, digits and dashes"));
            continue;
        }
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Widget::parse(&name, &s)) {
            Ok((w, e)) => {
                errs.extend(e.into_iter().map(|e| format!("Widget {name}: {e}")));
                v.push(w);
            }
            Err(e) => {
                errs.push(format!("Widget {name}: {e}"));
                // Half-typed files keep running as they were.
                v.extend(USER.read().unwrap().iter().find(|w| w.name == name).cloned());
            }
        }
    }
    *USER.write().unwrap() = v;
    errs
}

/// Run exactly these: start the new, stop the gone, restart the changed.
pub fn sync(names: &[String], wake: &Arc<dyn Fn() + Send + Sync>) {
    if names.iter().filter_map(|n| get(n)).any(|w| w.native) {
        crate::music::start(wake.clone());
    }
    let want: BTreeMap<String, Widget> = names.iter().filter_map(|n| get(n)).filter(|w| !w.native).map(|w| (w.name.clone(), w)).collect();
    let mut live = LIVE.lock().unwrap();
    live.retain(|n, (w, _)| want.get(n) == Some(w));
    for (n, w) in want {
        live.entry(n).or_insert_with(|| {
            let r = Run::start(&w, wake.clone());
            (w, r)
        });
    }
}

/// Stop everything, before leaving.
pub fn stop() {
    LIVE.lock().unwrap().clear();
}

/// Run one again soon, for instance because a click changed what it shows.
pub fn refresh(name: &str, after: Duration) {
    if let Some((_, r)) = LIVE.lock().unwrap().get(name) {
        r.refresh(after);
    }
}

/// What a widget in the bar shows now.
pub fn state(name: &str) -> Option<State> {
    if get(name).is_some_and(|w| w.native) {
        let n = crate::music::now();
        return Some(State { line: n.title, error: n.error });
    }
    LIVE.lock().unwrap().get(name).map(|(_, r)| r.state())
}

/// Save a new file under a free name, and return the name.
pub fn create(name: &str, text: &str) -> Result<String, String> {
    let name = Some(crate::theme::slug(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "mine".into());
    let taken = |n: &str| file(n).exists() || get(n).is_some();
    let name = if taken(&name) { (2..).map(|i| format!("{name}-{i}")).find(|n| !taken(n)).unwrap() } else { name };
    write(&name, text)?;
    Ok(name)
}

pub fn blank(name: &str) -> Result<String, String> {
    create(name, TEMPLATE)
}

/// Your own copy of one of ours, under the same name, to change.
pub fn adopt(name: &str) -> Result<PathBuf, String> {
    let p = file(name);
    if !p.exists() {
        if name == MUSIC {
            return Err("music is part of TUI, with no file to edit".into());
        }
        let (_, s) = OURS.iter().find(|o| o.0 == name).ok_or_else(|| format!("there is no widget called {name}"))?;
        write(name, s)?;
    }
    Ok(p)
}

fn write(name: &str, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(file(name), text)).map_err(|e| e.to_string())?;
    scan();
    Ok(())
}

pub fn remove(name: &str) -> Result<(), String> {
    let p: &Path = &file(name);
    std::fs::remove_file(p).map_err(|e| e.to_string())?;
    scan();
    Ok(())
}

/// Split a line into coloured pieces, no more than `width` columns in all. It may use
/// the usual terminal colours, which follow the theme.
pub fn pieces(line: &str, width: i32, th: &Theme) -> Vec<(String, Style)> {
    let plain = Style::fg(th.text);
    let (mut st, mut left) = (plain, width);
    let mut out: Vec<(String, Style)> = vec![];
    for (i, part) in line.split('\x1b').enumerate() {
        let text = match part.strip_prefix('[').filter(|_| i > 0) {
            Some(r) => {
                let end = r.find(|c: char| ('@'..='~').contains(&c)).unwrap_or(r.len());
                if r[end..].starts_with('m') {
                    st = colour(&r[..end], st, plain, th);
                }
                r.get(end + 1..).unwrap_or("")
            }
            None => part,
        };
        let text: String = text.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        if text.is_empty() || left <= 0 {
            continue;
        }
        let text = ellipsize(&text, left);
        left -= text_width(&text);
        out.push((text, st));
    }
    // Spaces at the ends would look like uneven gaps.
    if let Some(f) = out.first_mut() {
        f.0 = f.0.trim_start().into();
    }
    if let Some(l) = out.last_mut() {
        l.0 = l.0.trim_end().into();
    }
    out.retain(|p| !p.0.is_empty());
    out
}

fn colour(codes: &str, mut st: Style, plain: Style, th: &Theme) -> Style {
    let n: Vec<u16> = codes.split([';', ':']).map(|c| if c.is_empty() { 0 } else { c.parse().unwrap_or(999) }).collect();
    let mut i = 0;
    while i < n.len() {
        st = match n[i] {
            0 => plain,
            1 => st.bold(),
            2 => Style { fg: th.muted, ..st },
            3 => st.italic(),
            c @ 30..=37 => Style { fg: th.ansi[c as usize - 30], ..st },
            c @ 90..=97 => Style { fg: th.ansi[c as usize - 82], ..st },
            39 => Style { fg: plain.fg, ..st },
            38 if n.get(i + 1) == Some(&5) => {
                let c = n.get(i + 2).map(|c| th.indexed((*c).min(255) as u8));
                i += 2;
                c.map_or(st, |c| Style { fg: c, ..st })
            }
            38 if n.get(i + 1) == Some(&2) => {
                let c = n.get(i + 2..i + 5).map(|c| crate::gfx::Rgb(c[0].min(255) as u8, c[1].min(255) as u8, c[2].min(255) as u8));
                i += 4;
                c.map_or(st, |c| Style { fg: c, ..st })
            }
            _ => st,
        };
        i += 1;
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ours_are_in_order() {
        for (n, s) in OURS {
            let (w, e) = Widget::parse(n, s).unwrap();
            assert!(e.is_empty(), "{n}: {e:?}");
            assert!(!w.about.is_empty() && crate::theme::slug(n) == *n, "{n}");
        }
        assert!(Widget::parse("x", TEMPLATE).unwrap().1.is_empty());
    }

    #[test]
    fn mistakes_are_named_and_skipped() {
        let (w, e) = Widget::parse("x", "command = \"date\"\nevery = \"soon\"\nclick = \"explode\"\ncolour = 1\nwidth = 0").unwrap();
        assert_eq!((w.every.as_secs(), w.width, w.click.is_none(), e.len()), (10, 30, true, 4), "{e:?}");
        assert!(Widget::parse("x", "about = \"y\"").unwrap_err().contains("no command"));
        assert!(Widget::parse("x", "\n\ncommand = ").unwrap_err().contains("line 3"));
    }

    #[test]
    fn times_read_the_way_people_write_them() {
        let t = |s: &str| Widget::parse("x", &format!("command = \"a\"\nevery = {s}")).unwrap();
        for (s, n) in [("5", 5), ("\"5\"", 5), ("\"90s\"", 90), ("\"10m\"", 600), ("\"2 h\"", 7200)] {
            assert_eq!(t(s).0.every.as_secs(), n, "{s}");
        }
        for s in ["0", "-1", "\"99999999999999999999h\"", "\"1d\"", "true"] {
            assert_eq!(t(s).1.len(), 1, "{s}");
        }
    }

    #[test]
    fn colours_follow_the_theme_and_the_rest_is_dropped() {
        let th = crate::theme::get("nord");
        let p = pieces("  a\x1b[31mred\x1b[0;1mb\x1b[2K\x07c\x1b[38;5;196md \x1b", 30, &th);
        let s: Vec<&str> = p.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(s, ["a", "red", "b", "c", "d"]);
        assert_eq!((p[1].1.fg, p[3].1.fg, p[4].1.fg), (th.ansi[1], th.text, crate::gfx::Rgb(255, 0, 0)));
        assert_eq!(pieces("", 9, &th).len(), 0);
        assert_eq!(pieces("\x1b[38;2;1m\x1b[é\x1b[", 9, &th).len(), 0);
    }

    #[test]
    fn long_lines_are_cut_across_colours() {
        let th = crate::theme::get("dusk");
        let p = pieces("\x1b[32m12345\x1b[33m6789", 7, &th);
        assert_eq!(p.iter().map(|p| p.0.as_str()).collect::<String>(), "123456…");
    }
}
