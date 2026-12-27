//! Remembering what was open, so a restart, an update or a crash costs nothing.
//!
//! Windows are written down as apps and places, never as running programs: a
//! terminal comes back as a shell in the folder it was in.

use crate::cmd::Dir;
use crate::gfx::Rect;
use crate::shell::wm::Mode;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub workspace: usize,
    pub tiled: Vec<bool>,
    pub windows: Vec<Saved>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub app: String,
    pub path: Option<PathBuf>,
    /// What a `run` window was running.
    pub command: Option<String>,
    pub workspace: usize,
    /// x, y, width, height when floating.
    pub place: [i32; 4],
    pub mode: String,
    pub minimized: bool,
    /// Higher is nearer the front.
    pub order: u64,
}

const MODES: [(&str, Mode); 11] = [
    ("float", Mode::Float),
    ("left", Mode::Snap(Dir::Left)),
    ("right", Mode::Snap(Dir::Right)),
    ("top", Mode::Snap(Dir::Up)),
    ("bottom", Mode::Snap(Dir::Down)),
    ("top-left", Mode::Corner(false, false)),
    ("top-right", Mode::Corner(true, false)),
    ("bottom-left", Mode::Corner(false, true)),
    ("bottom-right", Mode::Corner(true, true)),
    ("max", Mode::Max),
    ("full", Mode::Full),
];

impl Saved {
    pub fn new(app: &str, path: Option<PathBuf>) -> Saved {
        Saved { app: app.into(), path, ..Default::default() }
    }
    pub fn set_mode(&mut self, m: Mode) {
        self.mode = MODES.iter().find(|x| x.1 == m).map(|x| x.0).unwrap_or("float").into();
    }
    pub fn get_mode(&self) -> Mode {
        MODES.iter().find(|x| x.0 == self.mode).map(|x| x.1).unwrap_or(Mode::Float)
    }
    pub fn rect(&self) -> Option<Rect> {
        let [x, y, w, h] = self.place;
        (w > 0 && h > 0).then(|| Rect::new(x, y, w, h))
    }
}

fn path() -> PathBuf {
    crate::config::state_dir().join("session.toml")
}

/// Held by the one desktop that saves and restores. A second one starts empty.
pub struct Claim(#[allow(dead_code)] File);

pub fn claim() -> Option<Claim> {
    let d = crate::config::state_dir();
    std::fs::create_dir_all(&d).ok()?;
    let f = File::create(d.join("session.lock")).ok()?;
    // SAFETY: plain syscall on a descriptor we own. The lock goes when it closes.
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(Claim(f))
}

pub fn load() -> Session {
    std::fs::read_to_string(path()).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(s: &Session) {
    let Ok(t) = toml::to_string(s) else { return };
    let tmp = path().with_extension("tmp");
    let _ = std::fs::write(&tmp, t).and_then(|_| std::fs::rename(&tmp, path()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_survives_the_trip_to_disk() {
        let mut w = Saved::new("terminal", Some("/tmp/a \"b\"".into()));
        w.set_mode(Mode::Corner(true, false));
        w.place = [3, -2, 80, 24];
        let s = Session { workspace: 2, tiled: vec![false, true], windows: vec![w, Saved::new("calendar", None)] };
        let back: Session = toml::from_str(&toml::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.windows[0].get_mode(), Mode::Corner(true, false));
        assert_eq!(back.windows[1].rect(), None);
    }

    #[test]
    fn files_from_other_versions_still_load() {
        let s: Session = toml::from_str("future = 1\n[[windows]]\napp = \"files\"\nmode = \"sideways\"\n").unwrap();
        assert_eq!(s.windows[0].get_mode(), Mode::Float);
    }
}
