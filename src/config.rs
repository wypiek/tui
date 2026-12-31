//! User configuration at `~/.config/tui/config.toml`.
//!
//! Reading is forgiving: a bad value falls back to its default and is reported
//! as a notification. Writing goes through `toml_edit`, so comments survive.

use crate::cmd::Cmd;
use crate::keys::Chord;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct UserApp {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub description: String,
    /// Run detached instead of in a terminal window.
    #[serde(default)]
    pub detached: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub theme: String,
    pub wallpaper: String,
    pub border: String,
    pub bar: String,
    pub animations: bool,
    pub wallpaper_fps: u32,
    pub shadows: bool,
    /// Window transparency in percent, 0 is opaque.
    pub glass: u32,
    pub desktop_icons: bool,
    pub desktop_clock: bool,
    pub clock_24h: bool,
    pub splash: bool,
    /// Open what was open last time.
    pub restore: bool,
    /// Plain `tui` leaves the desktop running, and comes back to it.
    pub keep_running: bool,
    /// Say when a command that took this many seconds is done. 0 is never.
    pub notify_after: u32,
    /// Look for a new version once a day.
    pub update_check: bool,
    /// Hold the scene still while a game runs, and leave the screensaver out of it.
    pub game_mode: bool,
    pub workspaces: usize,
    pub tiling: bool,
    pub gap: i32,
    pub shell: String,
    pub scrollback: usize,
    pub copy_on_select: bool,
    /// Minutes, 0 is never.
    pub screensaver_after: u32,
    pub lock_after: u32,
    pub screensaver: String,
    pub apps: Vec<UserApp>,
    pub autostart: Vec<String>,
    /// Widgets in the bar, left to right.
    pub widgets: Vec<String>,
    pub keys: HashMap<Chord, Cmd>,
}

const DEFAULT_KEYS: &[(&str, &str)] = &[
    ("ctrl+space", "launcher"),
    ("alt+space", "launcher"),
    ("super+space", "launcher"),
    ("alt+enter", "terminal"),
    ("super+enter", "terminal"),
    ("alt+e", "files"),
    ("alt+q", "close"),
    ("super+q", "close"),
    ("alt+tab", "next"),
    ("alt+shift+tab", "prev"),
    ("alt+`", "next"),
    ("super+tab", "next"),
    ("alt+left", "focus left"),
    ("alt+right", "focus right"),
    ("alt+up", "focus up"),
    ("alt+down", "focus down"),
    ("alt+shift+left", "move left"),
    ("alt+shift+right", "move right"),
    ("alt+shift+up", "move up"),
    ("alt+shift+down", "move down"),
    ("ctrl+alt+left", "resize left"),
    ("ctrl+alt+right", "resize right"),
    ("ctrl+alt+up", "resize up"),
    ("ctrl+alt+down", "resize down"),
    ("alt+w", "window-mode"),
    ("alt+m", "maximize"),
    ("alt+n", "minimize"),
    ("f11", "fullscreen"),
    ("alt+t", "tile"),
    ("alt+o", "overview"),
    ("alt+g", "desktop"),
    ("alt+v", "paste"),
    ("alt+shift+v", "clipboard"),
    ("alt+d", "dropdown"),
    ("f12", "dropdown"),
    ("alt+shift+s", "capture"),
    ("print", "capture"),
    ("alt+shift+d", "detach"),
    ("alt+x", "power"),
    ("ctrl+alt+l", "lock"),
    ("alt+/", "keys"),
    ("alt+,", "settings"),
    ("alt+\\", "passthrough"),
    ("alt+pageup", "workspace prev"),
    ("alt+pagedown", "workspace next"),
];

pub fn default_keys() -> HashMap<Chord, Cmd> {
    let mut m = HashMap::new();
    for (k, c) in DEFAULT_KEYS {
        m.insert(Chord::parse(k).expect("default key"), Cmd::parse(c).expect("default command"));
    }
    for n in 1..=9 {
        m.insert(Chord::parse(&format!("alt+{n}")).unwrap(), Cmd::Workspace(n - 1));
        m.insert(Chord::parse(&format!("super+{n}")).unwrap(), Cmd::Workspace(n - 1));
        m.insert(Chord::parse(&format!("alt+shift+{n}")).unwrap(), Cmd::Send(n - 1));
    }
    m
}

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: "dusk".into(),
            wallpaper: "vista".into(),
            border: "rounded".into(),
            bar: "top".into(),
            animations: true,
            wallpaper_fps: 12,
            shadows: true,
            glass: 0,
            desktop_icons: false,
            desktop_clock: true,
            clock_24h: true,
            splash: true,
            restore: true,
            keep_running: false,
            notify_after: 10,
            update_check: true,
            game_mode: true,
            workspaces: 4,
            tiling: false,
            gap: 1,
            shell: String::new(),
            scrollback: 10_000,
            copy_on_select: true,
            screensaver_after: 10,
            lock_after: 0,
            screensaver: "warp".into(),
            apps: vec![],
            autostart: vec![],
            widgets: vec!["music".into()],
            keys: default_keys(),
        }
    }
}

pub fn dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| crate::cmd::home().join(".config")).join("tui")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::cmd::home().join(".local/state"))
        .join("tui")
}

impl Config {
    /// Load the config, returning readable problems alongside it.
    pub fn load() -> (Config, Vec<String>) {
        // Your themes and widgets first, since the settings may name them.
        let mut errs = crate::theme::scan();
        errs.extend(crate::widget::scan());
        let (c, e) = match std::fs::read_to_string(path()) {
            Ok(s) => Self::from_toml(&s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), vec![]),
            Err(e) => (Config::default(), vec![format!("cannot read config: {e}")]),
        };
        errs.extend(e);
        (c, errs)
    }

    pub fn from_toml(s: &str) -> (Config, Vec<String>) {
        let mut c = Config::default();
        let mut errs = vec![];
        let t: toml::Table = match s.parse() {
            Ok(t) => t,
            Err(e) => {
                let first = e.message().to_string();
                let line = e.span().map(|r| s[..r.start.min(s.len())].lines().count().max(1)).unwrap_or(1);
                return (c, vec![format!("config.toml line {line}: {first}")]);
            }
        };
        for (k, v) in t {
            match (k.as_str(), v) {
                ("apps", v) => match v.try_into::<Vec<UserApp>>() {
                    Ok(a) => c.apps = a,
                    Err(e) => errs.push(format!("apps: {}", e.message())),
                },
                ("autostart", v) => match v.try_into::<Vec<String>>() {
                    Ok(a) => c.autostart = a,
                    Err(e) => errs.push(format!("autostart: {}", e.message())),
                },
                ("widgets", v) => match v.try_into::<Vec<String>>() {
                    Ok(a) => {
                        c.widgets.clear();
                        errs.extend(a.iter().filter(|n| crate::widget::get(n).is_none()).map(|n| format!("widgets: there is none called {n}")));
                        // One of each. Unknown ones stay, in case the file turns up.
                        a.into_iter().for_each(|n| if !c.widgets.contains(&n) { c.widgets.push(n) });
                    }
                    Err(e) => errs.push(format!("widgets: {}", e.message())),
                },
                ("keys", toml::Value::Table(keys)) => {
                    for (k, v) in keys {
                        let Some(chord) = Chord::parse(&k) else {
                            errs.push(format!("keys: cannot read `{k}`"));
                            continue;
                        };
                        match v.as_str() {
                            Some("") | Some("none") => {
                                c.keys.remove(&chord);
                            }
                            Some(s) => match Cmd::parse(s) {
                                Ok(cmd) => {
                                    c.keys.insert(chord, cmd);
                                }
                                Err(e) => errs.push(format!("keys: {k}: {e}")),
                            },
                            None => errs.push(format!("keys: {k} needs a string")),
                        }
                    }
                }
                (k, v) => {
                    let s = match &v {
                        toml::Value::String(s) => s.clone(),
                        o => o.to_string(),
                    };
                    if let Err(e) = c.set(k, &s) {
                        errs.push(e);
                    }
                }
            }
        }
        (c, errs)
    }

    /// Change one setting from its text form.
    pub fn set(&mut self, key: &str, v: &str) -> Result<(), String> {
        fn num(k: &str, v: &str, lo: u32, hi: u32) -> Result<u32, String> {
            v.parse::<u32>().ok().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("{k} must be a number from {lo} to {hi}"))
        }
        fn flag(k: &str, v: &str) -> Result<bool, String> {
            match v {
                "true" | "on" | "yes" => Ok(true),
                "false" | "off" | "no" => Ok(false),
                _ => Err(format!("{k} must be true or false")),
            }
        }
        fn one(k: &str, v: &str, of: &[&str]) -> Result<String, String> {
            if of.contains(&v) { Ok(v.into()) } else { Err(format!("{k} must be one of {}", of.join(", "))) }
        }
        match key {
            "theme" => self.theme = one(key, v, &crate::theme::names().iter().map(String::as_str).collect::<Vec<_>>())?,
            "wallpaper" => self.wallpaper = one(key, v, crate::wallpaper::NAMES)?,
            "screensaver" => self.screensaver = one(key, v, crate::wallpaper::NAMES)?,
            "border" => self.border = one(key, v, &crate::gfx::BORDER_STYLES)?,
            "bar" => self.bar = one(key, v, &["top", "bottom"])?,
            "animations" => self.animations = flag(key, v)?,
            "wallpaper_fps" => self.wallpaper_fps = num(key, v, 0, 30)?,
            "shadows" => self.shadows = flag(key, v)?,
            "glass" => self.glass = num(key, v, 0, 60)?,
            "desktop_icons" => self.desktop_icons = flag(key, v)?,
            "desktop_clock" => self.desktop_clock = flag(key, v)?,
            "clock_24h" => self.clock_24h = flag(key, v)?,
            "splash" => self.splash = flag(key, v)?,
            "restore" => self.restore = flag(key, v)?,
            "keep_running" => self.keep_running = flag(key, v)?,
            "notify_after" => self.notify_after = num(key, v, 0, 3600)?,
            "update_check" => self.update_check = flag(key, v)?,
            "game_mode" => self.game_mode = flag(key, v)?,
            "workspaces" => self.workspaces = num(key, v, 1, 9)? as usize,
            "tiling" => self.tiling = flag(key, v)?,
            "gap" => self.gap = num(key, v, 0, 4)? as i32,
            "shell" => self.shell = v.into(),
            "scrollback" => self.scrollback = num(key, v, 0, 1_000_000)? as usize,
            "copy_on_select" => self.copy_on_select = flag(key, v)?,
            "screensaver_after" => self.screensaver_after = num(key, v, 0, 1440)?,
            "lock_after" => self.lock_after = num(key, v, 0, 1440)?,
            _ => return Err(format!("unknown setting `{key}`")),
        }
        Ok(())
    }

    /// Persist one setting without disturbing the rest of the file.
    pub fn save(key: &str, v: &str) -> Result<(), String> {
        Self::write(key, match v {
            "true" => true.into(),
            "false" => false.into(),
            _ => v.parse::<i64>().map(toml_edit::Value::from).unwrap_or_else(|_| v.into()),
        })
    }

    pub fn save_list(key: &str, v: &[String]) -> Result<(), String> {
        Self::write(key, toml_edit::Value::Array(v.iter().map(String::as_str).collect()))
    }

    fn write(key: &str, v: toml_edit::Value) -> Result<(), String> {
        let p = path();
        let old = match std::fs::read_to_string(&p) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        let new = edit_toml(&old, key, v)?;
        std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
        // Follow symlinks so dotfile managers keep working, then replace atomically.
        let real = std::fs::canonicalize(&p).unwrap_or(p);
        let tmp = real.with_extension("toml.tmp");
        std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, &real)).map_err(|e| e.to_string())
    }
}

fn edit_toml(old: &str, key: &str, mut val: toml_edit::Value) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = old.parse().map_err(|_| "config.toml has a syntax error; fix it before changing settings".to_string())?;
    if let Some(toml_edit::Item::Value(o)) = doc.get(key) {
        *val.decor_mut() = o.decor().clone();
    }
    doc[key] = toml_edit::Item::Value(val);
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_values_do_not_sink_the_rest() {
        let (c, e) = Config::from_toml("theme = \"nord\"\ngap = 99\nnonsense = 1\n[keys]\n\"alt+z\" = \"run htop\"\n\"alt+q\" = \"\"\n\"alt+y\" = \"explode\"\n");
        assert_eq!(c.theme, "nord");
        assert_eq!(c.gap, 1);
        assert_eq!(e.len(), 3, "{e:?}");
        assert_eq!(c.keys[&Chord::parse("alt+z").unwrap()], Cmd::Run("htop".into()));
        assert!(!c.keys.contains_key(&Chord::parse("alt+q").unwrap()));
    }

    #[test]
    fn syntax_errors_report_a_line() {
        let (_, e) = Config::from_toml("theme = \"nord\"\nborder = = 3\n");
        assert!(e[0].contains("line 2"), "{e:?}");
    }

    #[test]
    fn saving_keeps_comments_and_tables() {
        let src = "# mine\ntheme = \"dusk\" # nice\n\n[keys]\n\"alt+z\" = \"lock\"\n";
        let out = edit_toml(src, "theme", "nord".into()).unwrap();
        assert!(out.contains("# mine") && out.contains("theme = \"nord\" # nice"), "{out}");
        let out = edit_toml(&out, "gap", 2.into()).unwrap();
        let out = edit_toml(&out, "widgets", toml_edit::Value::Array(["utc", "disk"].into_iter().collect())).unwrap();
        let (c, e) = Config::from_toml(&out);
        assert!(e.is_empty(), "{e:?}\n{out}");
        assert_eq!((c.gap, c.theme.as_str()), (2, "nord"));
        assert_eq!(c.widgets, ["utc", "disk"]);
        assert!(c.keys.contains_key(&Chord::parse("alt+z").unwrap()));
    }

    #[test]
    fn apps_parse() {
        let (c, e) = Config::from_toml("[[apps]]\nname = \"Mail\"\ncommand = \"aerc\"\n");
        assert!(e.is_empty());
        assert_eq!(c.apps[0].command, "aerc");
    }
}
