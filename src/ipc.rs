//! Control socket: `tui ctl …` from any window (or script) drives the desktop.

use crate::shell::Msg;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

static PATH: OnceLock<PathBuf> = OnceLock::new();

/// This session's socket.
pub fn socket_path() -> &'static PathBuf {
    // The usual folder goes away with your last login, which a desktop left running outlives.
    PATH.get_or_init(|| if crate::keep::kept() { temp_dir() } else { runtime_dir() }.join(format!("{}.sock", std::process::id())))
}

pub fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("tui-{}", unsafe { libc::getuid() }))
}

fn runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()) {
        Some(p) => p.join("tui"),
        None => temp_dir(),
    }
}

/// Whether a folder is yours, and closed to everyone else.
pub fn yours(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == unsafe { libc::getuid() } && m.mode() & 0o077 == 0)
}

/// Make a folder that only you can use, or say why not.
pub fn private(dir: &Path) -> std::io::Result<()> {
    let _ = std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir);
    // In a shared temporary folder someone else may have got here first.
    if !yours(dir) {
        return Err(std::io::Error::other(format!("{} is not private to you", dir.display())));
    }
    Ok(())
}

pub fn serve(tx: Sender<Msg>) -> std::io::Result<()> {
    let p = socket_path();
    private(p.parent().unwrap())?;
    let _ = std::fs::remove_file(p);
    let l = UnixListener::bind(p)?;
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let _ = handle(s, tx);
            });
        }
    });
    Ok(())
}

fn handle(mut s: UnixStream, tx: Sender<Msg>) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut b = String::new();
    Read::by_ref(&mut s).take(1 << 16).read_to_string(&mut b)?;
    let args: Vec<String> = b.split('\0').map(String::from).collect();
    let (rtx, rrx) = channel();
    let _ = tx.send(Msg::Ipc(args, rtx));
    let r = rrx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| Err("the desktop did not answer".into()));
    match r {
        Ok(o) => write!(s, "ok\n{o}"),
        Err(e) => write!(s, "error\n{e}"),
    }
}

/// The desktop to talk to: the one we are in, or the newest.
pub fn running() -> Option<PathBuf> {
    std::env::var_os("TUI_SOCKET").map(PathBuf::from).or_else(|| {
        let mut dirs = vec![runtime_dir(), temp_dir()];
        dirs.dedup();
        // Never talk to a socket in a folder someone else controls.
        dirs.retain(|d| yours(d));
        let mut v: Vec<PathBuf> = dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "sock")).collect();
        v.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        v.into_iter().rev().find(|p| UnixStream::connect(p).is_ok())
    })
}

/// Send one command and return the answer as it came.
pub fn tell(path: &Path, msg: &str) -> std::io::Result<String> {
    let mut s = UnixStream::connect(path)?;
    s.write_all(msg.as_bytes())?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut r = String::new();
    s.read_to_string(&mut r)?;
    Ok(r)
}

/// Client side. Returns the process exit code.
pub fn client(mut args: Vec<String>) -> i32 {
    let path = running();
    let Some(path) = path else {
        eprintln!("tui: no desktop is running");
        return 1;
    };
    // Paths are relative to the caller, not to the desktop.
    if args.len() == 2 && matches!(args[0].as_str(), "open" | "edit") {
        let app = args[0] == "open" && (args[1] == "widgets" || crate::apps::BUILTIN.iter().any(|a| a.id == args[1])) && !std::path::Path::new(&args[1]).exists();
        if !app {
            args[1] = std::path::absolute(&args[1]).map(|p| p.display().to_string()).unwrap_or_else(|_| args[1].clone());
        }
    }
    match tell(&path, &args.join("\0")) {
        Ok(r) => {
            let (st, body) = r.split_once('\n').unwrap_or((&r, ""));
            if st == "ok" {
                if !body.is_empty() {
                    println!("{}", body.trim_end());
                }
                0
            } else {
                eprintln!("tui: {body}");
                1
            }
        }
        Err(e) => {
            eprintln!("tui: cannot reach the desktop: {e}");
            1
        }
    }
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}
