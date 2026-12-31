//! Your games: what Steam has installed, others with an entry in the system's menu,
//! ones made of text, and TUI's own.

use crate::cmd::Cmd;
use crate::steam;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, RwLock};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// One of ours.
    App(&'static str),
    /// Plays in a terminal window.
    Text(String),
    /// Has a window of its own.
    Window(String),
    /// Through a copy of Steam, which `with` starts.
    Steam { id: u32, with: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub name: String,
    /// Where it was found, in a word.
    pub from: &'static str,
    pub start: Start,
    /// Played in all, as far as anyone knows.
    pub minutes: u32,
    /// Seconds since 1970, 0 is never.
    pub last: i64,
    pub size: u64,
    pub art: Option<PathBuf>,
}

impl Game {
    fn new(name: &str, from: &'static str, start: Start) -> Game {
        Game { name: name.into(), from, start, minutes: 0, last: 0, size: 0, art: None }
    }
    /// Its number on Steam.
    pub fn id(&self) -> Option<u32> {
        if let Start::Steam { id, .. } = self.start { Some(id) } else { None }
    }
    /// Whether it needs more than text to show itself.
    pub fn graphical(&self) -> bool {
        matches!(self.start, Start::Window(_) | Start::Steam { .. })
    }
}

/// Games made of text, which rarely have a menu entry: the program and its name.
const TEXT: &[(&str, &str)] = &[
    ("2048", "2048"),
    ("adventure", "Colossal Cave Adventure"),
    ("angband", "Angband"),
    ("bastet", "Bastet"),
    ("brogue", "Brogue"),
    ("cataclysm", "Cataclysm: Dark Days Ahead"),
    ("crawl", "Dungeon Crawl Stone Soup"),
    ("gnuchess", "GNU Chess"),
    ("greed", "Greed"),
    ("moon-buggy", "Moon-Buggy"),
    ("nethack", "NetHack"),
    ("ninvaders", "nInvaders"),
    ("nudoku", "nudoku"),
    ("robotfindskitten", "robotfindskitten"),
    ("tetris-bsd", "Tetris"),
    ("ttysolitaire", "Solitaire"),
    ("vitetris", "vitetris"),
];

static ALL: RwLock<Vec<Game>> = RwLock::new(vec![]);
static SCANS: AtomicU64 = AtomicU64::new(0);

/// The library as last read, most recently played first.
pub fn all() -> Vec<Game> {
    ALL.read().unwrap().clone()
}

/// Goes up whenever the library was read again.
pub fn scans() -> u64 {
    SCANS.load(Ordering::Acquire)
}

pub fn has_steam() -> bool {
    ALL.read().unwrap().iter().any(|g| g.id().is_some())
}

fn on_path(bin: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").unwrap_or_default();
    // Some systems keep games out of the way, and off the path.
    path.split(':').chain(["/usr/games", "/usr/local/games"]).map(|d| Path::new(d).join(bin)).find(|p| p.is_file())
}

/// Whether a command from the menu starts one of the games in `TEXT`, which come with their own names.
fn known(c: &str) -> bool {
    let bin = c.split_whitespace().next().and_then(|w| w.rsplit('/').next());
    TEXT.iter().any(|(b, _)| Some(*b) == bin && on_path(b).is_some())
}

/// Read the library again. Takes a moment, so not on the main thread.
pub fn scan() {
    let mut v = steam::games();
    for (name, start) in crate::shell::launcher::games() {
        // Steam can make menu entries for its games, which are here already.
        let (Start::Window(c) | Start::Text(c)) = &start else { continue };
        if known(c) {
            continue;
        }
        let twin = c.split("steam://rungameid/").nth(1).and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
        if twin.is_none() || !v.iter().any(|g| g.id() == twin) {
            v.push(Game::new(&name, "app", start));
        }
    }
    for (bin, name) in TEXT {
        if let Some(p) = on_path(bin) {
            v.push(Game::new(name, "text", Start::Text(p.display().to_string())));
        }
    }
    v.extend([Game::new("Orbit", "TUI", Start::App("orbit")), Game::new("Snake", "TUI", Start::App("snake"))]);
    let ours = diary();
    let mut one: Vec<Game> = vec![];
    for mut g in v {
        if one.iter().any(|o| o.name.eq_ignore_ascii_case(&g.name)) {
            continue;
        }
        if let Some((last, minutes)) = ours.get(&g.name) {
            // Steam counts for itself, and in more places than here.
            (g.last, g.minutes) = (g.last.max(*last), g.minutes.max(if g.id().is_some() { 0 } else { *minutes }));
        }
        one.push(g);
    }
    one.sort_by_key(|g| (std::cmp::Reverse(g.last), g.name.to_lowercase()));
    *ALL.write().unwrap() = one;
    SCANS.fetch_add(1, Ordering::Release);
}

/// The game called `name`, or the one that sounds most like it.
pub fn find(name: &str) -> Option<Game> {
    pick(&all(), name).or_else(|| {
        // Perhaps it came after the last look.
        scan();
        pick(&all(), name)
    })
}

fn pick(all: &[Game], name: &str) -> Option<Game> {
    let near = || all.iter().filter_map(|g| Some((crate::ui::fuzzy(name, &g.name).filter(|s| *s > 20)?, g))).max_by_key(|x| x.0).map(|x| x.1);
    all.iter().find(|g| g.name.eq_ignore_ascii_case(name)).or_else(near).cloned()
}

/// Where a game with a window can go.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// There is a graphical session around us.
    Here,
    /// Where gamescope has to lend it the whole screen, such as the bare console.
    Alone,
    /// The bare console without gamescope.
    Missing,
    /// A session from the login screen that would end along with the game.
    Frail,
    Nowhere,
}

/// Whether we are inside a cage that crashes when an X11 window closes, as every game
/// from Steam does in the end. 0.3.1 is the first that does not.
fn frail() -> bool {
    static FRAIL: OnceLock<bool> = OnceLock::new();
    *FRAIL.get_or_init(|| {
        // Set by tui-session, which runs cage.
        std::env::var("XDG_SESSION_DESKTOP").is_ok_and(|d| d == "tui")
            && Command::new("cage").arg("-v").output().is_ok_and(|o| {
                let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
                version(&said).is_some_and(|v| v < [0, 3, 1])
            })
    })
}

/// The first version number in a line such as "Cage version 0.3.1".
fn version(s: &str) -> Option<[u32; 3]> {
    let w = s.split_whitespace().find(|w| w.contains('.') && w.starts_with(|c: char| c.is_ascii_digit()))?;
    let mut n = w.split(|c: char| !c.is_ascii_digit()).map(|p| p.parse().unwrap_or(0));
    Some(std::array::from_fn(|_| n.next().unwrap_or(0)))
}

pub fn stage(console: bool) -> Stage {
    let here = ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()));
    match here {
        true if !frail() => Stage::Here,
        false if !console => Stage::Nowhere,
        _ if on_path("gamescope").is_some() => Stage::Alone,
        true => Stage::Frail,
        false => Stage::Missing,
    }
}

impl Stage {
    /// Why nothing with a window can start, if that is so.
    pub fn trouble(self) -> Option<&'static str> {
        match self {
            Stage::Here | Stage::Alone => None,
            Stage::Missing => Some("Install gamescope, and games can have this screen to themselves"),
            Stage::Frail => Some("This version of cage crashes when a game closes, and TUI with it. Get cage 0.3.1, or gamescope"),
            Stage::Nowhere => Some("There is no graphical session around TUI to show it in"),
        }
    }
}

/// What to run to play it.
pub fn command(g: &Game, on: Stage) -> Result<Cmd, &'static str> {
    if g.graphical()
        && let Some(why) = on.trouble() {
            return Err(why);
        }
    let alone = on == Stage::Alone;
    // Without an X11 display to find, gamescope is a Wayland window, which any cage can close.
    let scope = "env -u DISPLAY gamescope -f";
    Ok(match &g.start {
        Start::App(a) => Cmd::App(a.to_string()),
        Start::Text(c) => Cmd::Run(c.clone()),
        Start::Window(c) => Cmd::Exec(if alone { format!("{scope} -- {c}") } else { c.clone() }),
        // On its own Steam needs the mode it has for televisions, which brings its own windows.
        Start::Steam { id, with } if alone => Cmd::Exec(format!("{scope} -e -- {with} -gamepadui steam://rungameid/{id}")),
        Start::Steam { id, with } => Cmd::Exec(format!("{with} steam://rungameid/{id}")),
    })
}

// ── what was played ─────────────────────────────────────────────────────────

fn diary_path() -> PathBuf {
    crate::config::state_dir().join("games")
}

/// When each was last played here, and for how many minutes.
fn diary() -> HashMap<String, (i64, u32)> {
    std::fs::read_to_string(diary_path()).unwrap_or_default().lines().filter_map(entry).collect()
}

fn entry(l: &str) -> Option<(String, (i64, u32))> {
    let mut f = l.splitn(3, '\t');
    let (last, minutes) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?);
    Some((f.next()?.to_string(), (last, minutes)))
}

/// Write down that a game was played just now.
pub fn played(name: &str, minutes: u32) {
    let now = chrono::Local::now().timestamp();
    let mut d = diary();
    let e = d.entry(name.to_string()).or_default();
    *e = (now, e.1.saturating_add(minutes));
    let mut v: Vec<_> = d.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1.0));
    let s: String = v.iter().take(500).map(|(n, (l, m))| format!("{l}\t{m}\t{}\n", n.replace(['\n', '\t'], " "))).collect();
    let _ = std::fs::create_dir_all(crate::config::state_dir());
    let _ = std::fs::write(diary_path(), s);
    // The list follows without reading everything again.
    let mut all = ALL.write().unwrap();
    if let Some(i) = all.iter().position(|g| g.name == name) {
        let mut g = all.remove(i);
        g.last = now;
        if g.id().is_none() {
            g.minutes += minutes;
        }
        all.insert(0, g);
        SCANS.fetch_add(1, Ordering::Release);
    }
}

/// A length of time in words, short enough for a list.
pub fn span(minutes: u32) -> String {
    match minutes {
        0..60 => format!("{minutes} min"),
        60..600 if !minutes.is_multiple_of(60) => format!("{} h {} min", minutes / 60, minutes % 60),
        _ => format!("{} h", minutes / 60),
    }
}

/// A day in the past, the way people say it.
pub fn ago(last: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_opt(last, 0).single().filter(|_| last > 0) else { return "never".into() };
    match (Local::now().date_naive() - t.date_naive()).num_days() {
        ..1 => "today".into(),
        1 => "yesterday".into(),
        d @ 2..31 => format!("{d} days ago"),
        _ => t.format("%B %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steam() -> Game {
        Game::new("Portal 2", "Steam", Start::Steam { id: 620, with: "steam".into() })
    }

    #[test]
    fn starts_games_where_they_can_be_seen() {
        let c = |g: &Game, s| command(g, s).map(|c| if let Cmd::Exec(c) | Cmd::Run(c) = c { c } else { format!("{c:?}") });
        assert_eq!(c(&steam(), Stage::Here).unwrap(), "steam steam://rungameid/620");
        assert_eq!(c(&steam(), Stage::Alone).unwrap(), "env -u DISPLAY gamescope -f -e -- steam -gamepadui steam://rungameid/620");
        assert!(c(&steam(), Stage::Nowhere).is_err() && c(&steam(), Stage::Missing).unwrap_err().contains("gamescope"));
        assert!(c(&steam(), Stage::Frail).unwrap_err().contains("cage 0.3.1"));
        // Text needs no more than TUI has.
        assert_eq!(c(&Game::new("NetHack", "text", Start::Text("nethack".into())), Stage::Nowhere).unwrap(), "nethack");
    }

    #[test]
    fn finds_a_game_by_part_of_its_name() {
        let all = [Game::new("Portal", "app", Start::Window("a".into())), steam(), Game::new("Hollow Knight", "app", Start::Window("b".into()))];
        for (q, want) in [("portal", Some("Portal")), ("portal 2", Some("Portal 2")), ("hollow", Some("Hollow Knight")), ("zzz", None)] {
            assert_eq!(pick(&all, q).map(|g| g.name).as_deref(), want, "{q}");
        }
    }

    #[test]
    fn knows_an_old_cage() {
        for (s, v) in [("Cage version 0.1.5\n", Some([0, 1, 5])), ("Cage version 0.3.1-4f2c (branch 'master')", Some([0, 3, 1])), ("Cage version 1.0", Some([1, 0, 0])), ("no idea.", None)] {
            assert_eq!(version(s), v, "{s}");
        }
    }

    #[test]
    fn lists_a_game_once() {
        assert!(!known("supertux2 --fullscreen") && !known(""));
        // The same answer however the menu writes it.
        assert_eq!(known("/usr/games/bastet"), known("bastet"));
        scan();
        let mut names: Vec<_> = all().into_iter().map(|g| g.name.to_lowercase()).collect();
        names.sort();
        assert!(names.contains(&"orbit".to_string()) && names.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn says_how_long_and_when() {
        assert_eq!([5, 60, 95, 754].map(span), ["5 min", "1 h", "1 h 35 min", "12 h"]);
        let now = chrono::Local::now().timestamp();
        assert_eq!((ago(0).as_str(), ago(now).as_str(), ago(now - 5 * 86400).as_str()), ("never", "today", "5 days ago"));
        assert_eq!(entry("170\t12\tA name\twith a tab"), Some(("A name\twith a tab".into(), (170, 12))));
        assert_eq!(entry("nonsense"), None);
    }
}
