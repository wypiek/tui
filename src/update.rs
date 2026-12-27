//! Finding out about new versions, and `tui update`.
//!
//! The work itself is done by the install script, which is built in, so updating
//! and installing can never drift apart.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 24 * 60 * 60;

fn repo() -> String {
    std::env::var("TUI_REPO").unwrap_or_else(|_| "https://github.com/wypiek/tui".into())
}

/// A published version and what is new in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
}

impl Release {
    fn parse(s: &str) -> Option<Release> {
        let (v, notes) = s.trim().split_once('\n').unwrap_or((s.trim(), ""));
        number(v).map(|_| Release { version: v.trim().into(), notes: notes.trim().into() })
    }
    pub fn is_new(&self) -> bool {
        number(&self.version) > number(VERSION)
    }
}

fn number(v: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = v.trim().split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}

/// This program's own file, even after an update has replaced it.
pub fn program() -> PathBuf {
    let p = std::env::current_exe().unwrap_or_else(|_| "tui".into());
    match p.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(s) => s.into(),
        None => p,
    }
}

/// How the install script put this copy here, or None if something else did.
fn installed() -> Option<&'static [&'static str]> {
    let p = program();
    if p == crate::cmd::home().join(".local/bin/tui") {
        Some(&[])
    } else if p == std::path::Path::new("/usr/local/bin/tui") {
        Some(&["--system"])
    } else {
        None
    }
}

pub fn managed() -> bool {
    installed().is_some()
}

/// Read a page with whichever program is here to do it.
pub fn fetch(url: &str) -> Result<String, String> {
    let tries: [(&str, &[&str]); 2] = [("curl", &["-fsSL", "--max-time", "20", "--max-filesize", "1000000", "--"]), ("wget", &["-qO-", "--timeout=20", "--"])];
    for (p, args) in tries {
        match Command::new(p).args(args).arg(url).stdin(Stdio::null()).stderr(Stdio::null()).output() {
            Ok(o) if o.status.success() => return String::from_utf8(o.stdout).map_err(|_| "that is not text".into()),
            Ok(_) => return Err(format!("could not read {url}")),
            Err(_) => {}
        }
    }
    Err("curl or wget is needed for that".into())
}

fn note() -> PathBuf {
    crate::config::state_dir().join("release")
}

/// What the last look found.
pub fn known() -> Option<Release> {
    std::fs::read_to_string(note()).ok().and_then(|s| Release::parse(&s)).filter(Release::is_new)
}

pub fn look() -> Result<Release, String> {
    let s = fetch(&format!("{}/releases/latest/download/version.txt", repo()))?;
    let r = Release::parse(&s).ok_or("the answer makes no sense")?;
    let _ = std::fs::create_dir_all(crate::config::state_dir());
    let _ = std::fs::write(note(), &s);
    Ok(r)
}

/// Look at most once a day, and mention each new version once.
pub fn daily(tx: Sender<crate::shell::Msg>) {
    if !managed() {
        return;
    }
    std::thread::spawn(move || {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let p = crate::config::state_dir().join("release-seen");
        let old = std::fs::read_to_string(&p).unwrap_or_default();
        let (at, told) = old.split_once(' ').unwrap_or(("0", ""));
        // A clock that went backwards must not stop this for good.
        if at.parse::<u64>().is_ok_and(|at| at <= now && now - at < DAY) {
            return;
        }
        let r = look();
        let v = r.as_ref().map(|r| r.version.clone()).unwrap_or_else(|_| told.into());
        let _ = std::fs::create_dir_all(crate::config::state_dir());
        let _ = std::fs::write(&p, format!("{now} {v}"));
        if let Ok(r) = r
            && r.is_new() && r.version != told {
                let _ = tx.send(crate::shell::Msg::Notify { title: format!("TUI {} is out", r.version), body: "Ctrl+Space, then type update".into(), urgent: false });
            }
    });
}

/// `tui update` and `tui update --check`. Returns the exit code.
pub fn cli(args: &[String]) -> i32 {
    let check = match args {
        [] => false,
        [a] if a == "--check" => true,
        _ => {
            eprintln!("tui: use tui update, or tui update --check");
            return 2;
        }
    };
    let r = match look() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tui: {e}");
            return 1;
        }
    };
    if !r.is_new() {
        println!("TUI {VERSION} is the newest version.");
        return 0;
    }
    println!("TUI {} is out. You have {VERSION}.", r.version);
    if !r.notes.is_empty() {
        println!("\n{}\n", r.notes);
    }
    if check {
        return 0;
    }
    let Some(how) = installed() else {
        eprintln!("tui: {} was not put there by the TUI installer, so update it the way you got it.", program().display());
        return 1;
    };
    let done = Command::new("sh").arg("-c").arg(include_str!("../site/install.sh")).arg("install.sh").args(how).status().is_ok_and(|s| s.success());
    if !done {
        eprintln!("\ntui: the update did not finish. The version you had is still there.");
        return 1;
    }
    if std::env::var_os("TUI_SOCKET").is_some() {
        print!("\nRestart TUI to use it? Your windows come back; programs in them stop. [y/N] ");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
        if s.trim().eq_ignore_ascii_case("y") || s.trim().eq_ignore_ascii_case("yes") {
            return crate::ipc::client(vec!["restart".into()]);
        }
        println!("Later, pick \"Restart TUI\" from Ctrl+Space.");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(number("0.10.0") > number("0.9.9"));
        assert!(Release::parse("99.0.0\n- things\n").unwrap().is_new());
        assert!(!Release::parse(VERSION).unwrap().is_new());
        assert_eq!(Release::parse("<html>"), None);
        assert_eq!(Release::parse("1.2.3\n\nA\nB\n").unwrap().notes, "A\nB");
    }
}
