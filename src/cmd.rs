//! The command language shared by key bindings, the launcher, `tui ctl` and apps.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn parse(s: &str) -> Option<Dir> {
        Some(match s {
            "left" => Dir::Left,
            "right" => Dir::Right,
            "up" => Dir::Up,
            "down" => Dir::Down,
            _ => return None,
        })
    }
    pub fn delta(self) -> (i32, i32) {
        match self {
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Logout,
    Suspend,
    Reboot,
    Shutdown,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Cmd {
    /// Open a built-in app.
    App(String),
    /// Open a path in whichever app suits it.
    OpenPath(PathBuf),
    /// Open a path in the editor regardless of type.
    Edit(PathBuf),
    /// Run a shell command in a terminal window.
    Run(String),
    /// Run in a terminal, starting in a directory. An empty command is a shell.
    RunIn(String, PathBuf),
    /// Spawn a detached (graphical or background) process.
    Exec(String),
    Launcher,
    /// The terminal that slides down over everything.
    Dropdown,
    /// What was copied before.
    Clipboard,
    /// Make this the clipboard and paste it.
    PasteThis(String),
    /// Pick part of the screen to copy or save.
    Capture,
    /// Start or stop recording the screen.
    Record,
    /// Leave the desktop running and go.
    Detach,
    Close,
    Minimize,
    Maximize,
    Fullscreen,
    Tile,
    Overview,
    ShowDesktop,
    Next,
    Prev,
    Focus(Dir),
    Move(Dir),
    Resize(Dir),
    WindowMode,
    Workspace(usize),
    WorkspaceRel(i32),
    Send(usize),
    Theme(String),
    /// Theme files changed: read them and redraw.
    Retheme,
    /// Delete one of your own themes.
    DropTheme(String),
    Wallpaper(String),
    /// Put a widget in the bar, or take it out.
    Widget(String, bool),
    WidgetMove(String, i32),
    WidgetRefresh(String),
    /// Start a widget of your own.
    WidgetNew,
    /// Open a widget's file, on a copy when it is one of ours.
    WidgetEdit(String),
    WidgetDrop(String),
    /// play, next or prev
    Music(String),
    Set(String, String),
    Lock,
    Screensaver,
    PowerMenu,
    Power(Power),
    Volume(String),
    Brightness(String),
    Notify { title: String, body: String, urgent: bool },
    /// Play the game with this name.
    Game(String),
    /// Say so after this many seconds, and what it was for. None stops them all.
    Timer(Option<(u64, String)>),
    /// A notification that does something when clicked.
    Tell { title: String, body: String, then: Box<Cmd> },
    /// Focus the window with this id.
    Activate(u32),
    Paste,
    Copy(String),
    Passthrough,
    ClearNotifications,
    Reload,
    /// Start again in place, with the same windows.
    Restart,
    /// The same, without asking about unsaved work.
    RestartNow,
    Update,
    /// Look for a new version now and say what was found.
    CheckUpdate,
    /// Send a key to the focused app (menus use this, so they teach the shortcut).
    Key(crossterm::event::KeyEvent),
    /// Ask first, then run the command.
    Ask(String, Box<Cmd>),
    /// Remove files from the trash for good.
    Purge(Vec<PathBuf>),
    Kill(i32, i32),
    /// Close without asking.
    ForceClose(u32),
    PowerNow(Power),
}

impl Cmd {
    pub fn parse(s: &str) -> Result<Cmd, String> {
        let s = s.trim();
        let (verb, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
        let rest = rest.trim();
        let need = |what: &str| if rest.is_empty() { Err(format!("`{verb}` needs {what}")) } else { Ok(rest.to_string()) };
        let dir = || Dir::parse(rest).ok_or_else(|| format!("`{verb}` needs left, right, up or down"));
        let num = || match rest.parse::<usize>() {
            Ok(n) if (1..=9).contains(&n) => Ok(n - 1),
            _ => Err(format!("`{verb}` needs a workspace number from 1 to 9")),
        };
        Ok(match verb {
            "open" | "app" => {
                let r = need("an app name or a path")?;
                if r == "widgets" || crate::apps::BUILTIN.iter().any(|a| a.id == r) { Cmd::App(r) } else { Cmd::OpenPath(expand(&r)) }
            }
            "edit" => Cmd::Edit(expand(&need("a path")?)),
            "run" => Cmd::Run(need("a command")?),
            "exec" => Cmd::Exec(need("a command")?),
            "files" if !rest.is_empty() => Cmd::OpenPath(expand(rest)),
            "editor" if !rest.is_empty() => Cmd::Edit(expand(rest)),
            "terminal" | "files" | "editor" | "monitor" | "settings" | "themes" | "widgets" | "calendar" | "calculator" | "help" | "keys" | "games" | "orbit" | "snake" => {
                Cmd::App(verb.into())
            }
            "launcher" => Cmd::Launcher,
            "dropdown" => Cmd::Dropdown,
            "clipboard" => Cmd::Clipboard,
            "capture" => Cmd::Capture,
            "record" => Cmd::Record,
            "detach" => Cmd::Detach,
            "close" => Cmd::Close,
            "minimize" => Cmd::Minimize,
            "maximize" => Cmd::Maximize,
            "fullscreen" => Cmd::Fullscreen,
            "tile" => Cmd::Tile,
            "overview" => Cmd::Overview,
            "desktop" => Cmd::ShowDesktop,
            "next" => Cmd::Next,
            "prev" => Cmd::Prev,
            "focus" => Cmd::Focus(dir()?),
            "move" => Cmd::Move(dir()?),
            "resize" => Cmd::Resize(dir()?),
            "window-mode" => Cmd::WindowMode,
            "workspace" if rest == "next" => Cmd::WorkspaceRel(1),
            "workspace" if rest == "prev" => Cmd::WorkspaceRel(-1),
            "workspace" => Cmd::Workspace(num()?),
            "send" => Cmd::Send(num()?),
            "theme" => {
                let t = need("a theme name, `next` or `prev`")?;
                if !matches!(t.as_str(), "next" | "prev") && !crate::theme::exists(&t) && { crate::theme::scan(); !crate::theme::exists(&t) } {
                    return Err(format!("no theme `{t}`; try {}", crate::theme::names().join(", ")));
                }
                Cmd::Theme(t)
            }
            "wallpaper" => {
                let t = need("a wallpaper name, `next` or `prev`")?;
                if !matches!(t.as_str(), "next" | "prev") && !crate::wallpaper::NAMES.contains(&t.as_str()) {
                    return Err(format!("no wallpaper `{t}`; try {}", crate::wallpaper::NAMES.join(", ")));
                }
                Cmd::Wallpaper(t)
            }
            "widget" => {
                let (what, n) = rest.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).ok_or("`widget` needs on, off or refresh, and a name")?;
                if what == "on" && crate::widget::get(n).is_none() && { crate::widget::scan(); crate::widget::get(n).is_none() } {
                    return Err(format!("no widget `{n}`; tui widget lists them"));
                }
                match what {
                    "on" | "off" => Cmd::Widget(n.into(), what == "on"),
                    "refresh" => Cmd::WidgetRefresh(n.into()),
                    _ => return Err("`widget` needs on, off or refresh, and a name".into()),
                }
            }
            "music" => match rest {
                "play" | "next" | "prev" => Cmd::Music(rest.into()),
                _ => return Err("`music` needs play, next or prev".into()),
            },
            "set" => {
                let (k, v) = rest.split_once(char::is_whitespace).ok_or("`set` needs a key and a value")?;
                Cmd::Set(k.into(), v.trim().into())
            }
            "lock" => Cmd::Lock,
            "screensaver" => Cmd::Screensaver,
            "power" => Cmd::PowerMenu,
            "logout" => Cmd::Power(Power::Logout),
            "suspend" => Cmd::Power(Power::Suspend),
            "reboot" => Cmd::Power(Power::Reboot),
            "shutdown" => Cmd::Power(Power::Shutdown),
            "volume" => Cmd::Volume(need("+N, -N or `mute`")?),
            "brightness" => Cmd::Brightness(need("+N or -N")?),
            "notify" => {
                let (t, b) = need("a title")?.split_once('\n').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((rest.into(), String::new()));
                Cmd::Notify { title: t, body: b, urgent: false }
            }
            "game" => Cmd::Game(need("the name of a game")?),
            "timer" if matches!(rest, "off" | "stop") => Cmd::Timer(None),
            "timer" => {
                let (t, what) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let t = seconds(t).ok_or("`timer` needs a time such as 10m, 1h30m or 45s, or off")?;
                Cmd::Timer(Some((t, what.trim().into())))
            }
            "paste" => Cmd::Paste,
            "passthrough" => Cmd::Passthrough,
            "clear-notifications" => Cmd::ClearNotifications,
            "reload" => Cmd::Reload,
            "restart" => Cmd::Restart,
            "update" => Cmd::Update,
            _ => return Err(format!("unknown command `{verb}`")),
        })
    }
}

/// Read `10m`, `1h30m` or `45s`. A bare number is minutes. Up to a day.
fn seconds(s: &str) -> Option<u64> {
    if let Ok(m) = s.parse::<u64>() {
        return Some(m).filter(|m| (1..=1440).contains(m)).map(|m| m * 60);
    }
    let (mut all, mut n) = (0u64, String::new());
    for c in s.chars() {
        match c {
            '0'..='9' if n.len() < 6 => n.push(c),
            'h' | 'm' | 's' => all += std::mem::take(&mut n).parse::<u64>().ok()? * [3600, 60, 1]["hms".find(c)?],
            _ => return None,
        }
    }
    Some(all).filter(|t| n.is_empty() && (1..=86400).contains(t))
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

/// Expand a leading `~`.
pub fn expand(p: &str) -> PathBuf {
    if p == "~" {
        home()
    } else if let Some(r) = p.strip_prefix("~/") {
        home().join(r)
    } else {
        PathBuf::from(p)
    }
}

/// Shorten a path under the home directory to `~/…`.
pub fn tilde(p: &std::path::Path) -> String {
    match p.strip_prefix(home()) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        assert_eq!(Cmd::parse("workspace 3"), Ok(Cmd::Workspace(2)));
        assert_eq!(Cmd::parse("workspace next"), Ok(Cmd::WorkspaceRel(1)));
        assert_eq!(Cmd::parse("  run htop -d 5 "), Ok(Cmd::Run("htop -d 5".into())));
        assert_eq!(Cmd::parse("open files"), Ok(Cmd::App("files".into())));
        assert_eq!(Cmd::parse("open /etc/hosts"), Ok(Cmd::OpenPath("/etc/hosts".into())));
        assert_eq!(Cmd::parse("focus left"), Ok(Cmd::Focus(Dir::Left)));
        assert_eq!(Cmd::parse("game  Portal 2"), Ok(Cmd::Game("Portal 2".into())));
        assert_eq!(Cmd::parse("timer 10m  green tea"), Ok(Cmd::Timer(Some((600, "green tea".into())))));
        assert_eq!(Cmd::parse("timer off"), Ok(Cmd::Timer(None)));
        for (s, t) in [("25", Some(1500)), ("1h30m", Some(5400)), ("45s", Some(45)), ("", None), ("0", None), ("5x", None), ("m", None), ("1h5", None), ("99999999999h", None), ("25h", None)] {
            assert_eq!(seconds(s), t, "{s}");
        }
        assert!(Cmd::parse("workspace 0").is_err());
        assert!(Cmd::parse("theme nope").is_err());
        assert!(Cmd::parse("run").is_err());
        assert!(Cmd::parse("frobnicate").is_err());
    }
}
