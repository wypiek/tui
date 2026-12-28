//! Leaving the desktop running, and coming back to it.
//!
//! `tui attach` starts a small keeper in the background. The keeper owns the terminal
//! the desktop draws in and passes bytes to whoever is looking: nobody, one person, or
//! several at once. Losing a viewer, to a closed lid or a dropped connection, is
//! nothing the desktop needs to know much about.
//!
//! Messages both ways are a kind, a length and that many bytes. An updated program may
//! talk to a keeper from before the update, so kinds may be added but not changed.

use crate::ipc;
use crate::render::Depth;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Viewer to keeper: what was typed.
const TYPED: u8 = b'i';
/// Viewer to keeper: columns, rows, colours, console. The first one starts the picture.
const VIEW: u8 = b's';
/// Desktop to keeper: let everyone go.
const LEAVE: u8 = b'l';
/// Keeper to viewer: what to show.
const SHOW: u8 = b'o';
/// Keeper to viewer: it is over, and whether the desktop still runs.
const BYE: u8 = b'g';

/// A viewer that has taken nothing for this long holds up no one else.
const STALL: Duration = Duration::from_secs(4);
/// How much may wait for a viewer before the desktop is slowed down to its speed.
const AHEAD: usize = 128 << 10;

static KEPT: AtomicBool = AtomicBool::new(false);
/// How the last one looking on sees it, for the next start.
static SEEN: Mutex<String> = Mutex::new(String::new());

/// Whether this desktop is one that can be left running.
pub fn kept() -> bool {
    KEPT.load(Ordering::Relaxed)
}

pub fn set_kept(view: &str) {
    KEPT.store(true, Ordering::Relaxed);
    *SEEN.lock().unwrap() = view.into();
}

pub fn seen_by(colours: &str, console: bool) {
    let n = match colours { "true" => 0, "256" => 1, _ => 2 };
    *SEEN.lock().unwrap() = format!("{n} {}", console as u8);
}

/// What TUI_KEPT should say when starting again.
pub fn seen() -> String {
    SEEN.lock().unwrap().clone()
}

fn socket() -> PathBuf {
    // Not under XDG_RUNTIME_DIR: that goes away with the last login.
    ipc::temp_dir().join("kept")
}

/// Reach the keeper. Never through a folder someone else controls: they would get to
/// read what you type.
fn reach() -> io::Result<UnixStream> {
    let p = socket();
    if !ipc::yours(p.parent().unwrap()) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    UnixStream::connect(p)
}

/// Whether there is a desktop to come back to.
pub fn running() -> bool {
    reach().is_ok()
}

fn frame(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(data.len() + 5);
    v.push(kind);
    v.extend((data.len() as u32).to_le_bytes());
    v.extend(data);
    v
}

/// Bytes as they arrive, taken out again as whole messages.
#[derive(Default)]
struct Inbox(Vec<u8>);

impl Inbox {
    /// An error means the other side is not speaking our language.
    fn take(&mut self) -> Result<Option<(u8, Vec<u8>)>, ()> {
        let Some(h) = self.0.get(..5) else { return Ok(None) };
        let n = u32::from_le_bytes([h[1], h[2], h[3], h[4]]) as usize;
        if n > 1 << 20 {
            return Err(());
        }
        if self.0.len() < 5 + n {
            return Ok(None);
        }
        let k = self.0[0];
        let d = self.0[5..5 + n].to_vec();
        self.0.drain(..5 + n);
        Ok(Some((k, d)))
    }
}

/// What a viewer's terminal can do.
#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    w: u16,
    h: u16,
    depth: Depth,
    console: bool,
}

impl View {
    fn pack(&self) -> Vec<u8> {
        let mut v = [self.w.to_le_bytes(), self.h.to_le_bytes()].concat();
        v.extend([self.depth as u8, self.console as u8]);
        v
    }
    fn unpack(d: &[u8]) -> Option<View> {
        let d: &[u8; 6] = d.get(..6)?.try_into().ok()?;
        let n = |a, b| u16::from_le_bytes([a, b]).clamp(2, 2000);
        Some(View { w: n(d[0], d[1]), h: n(d[2], d[3]), depth: match d[4] { 0 => Depth::True, 1 => Depth::C256, _ => Depth::C16 }, console: d[5] != 0 })
    }
    /// What suits both: the smaller size, the fewer colours.
    fn meet(self, o: View) -> View {
        View { w: self.w.min(o.w), h: self.h.min(o.h), depth: if self.depth as u8 > o.depth as u8 { self.depth } else { o.depth }, console: self.console && o.console }
    }
}

struct Viewer {
    s: UnixStream,
    inbox: Inbox,
    view: Option<View>,
    out: VecDeque<Vec<u8>>,
    /// Bytes of the first message already sent, and all that wait.
    sent: usize,
    waiting: usize,
    moved: Instant,
    /// Missed something, so it needs the whole picture again once it wakes up.
    stale: bool,
    gone: bool,
}

impl Viewer {
    fn push(&mut self, m: Vec<u8>) {
        if self.out.is_empty() {
            self.moved = Instant::now();
        }
        self.waiting += m.len();
        self.out.push_back(m);
    }
    fn stalled(&self) -> bool {
        !self.out.is_empty() && self.moved.elapsed() > STALL
    }
    /// Send what it will take now.
    fn send(&mut self) {
        while let Some(m) = self.out.front() {
            match self.s.write(&m[self.sent..]) {
                Ok(0) => return self.gone = true,
                Ok(n) => {
                    self.sent += n;
                    self.moved = Instant::now();
                    if self.sent == m.len() {
                        self.waiting -= m.len();
                        self.sent = 0;
                        self.out.pop_front();
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return self.gone = true,
            }
        }
    }
    /// Forget what waits, except the message it already has the start of.
    fn skip(&mut self) {
        self.out.truncate((self.sent > 0) as usize);
        self.waiting = self.out.iter().map(Vec::len).sum();
        self.stale = true;
    }
}

fn nonblocking(fd: RawFd) {
    // SAFETY: plain syscalls on a descriptor the caller owns.
    unsafe {
        let f = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, f | libc::O_NONBLOCK);
    }
}

fn set_size(fd: RawFd, w: u16, h: u16) {
    let s = libc::winsize { ws_row: h, ws_col: w, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: the pointer is to a live winsize, which is what this request reads.
    unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &s) };
}

/// A new pseudo-terminal: our end, and the desktop's.
fn pty() -> io::Result<(File, OwnedFd)> {
    let (mut a, mut b) = (0, 0);
    // SAFETY: both pointers are live, and the rest may be null. On success the
    // descriptors are new and ours alone.
    unsafe {
        if libc::openpty(&mut a, &mut b, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error());
        }
        libc::fcntl(a, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(b, libc::F_SETFD, libc::FD_CLOEXEC);
        Ok((File::from_raw_fd(a), OwnedFd::from_raw_fd(b)))
    }
}

/// Tell the desktop who is looking, in order, without holding up the keeper.
fn herald(path: PathBuf, rx: Receiver<Option<View>>) {
    while let Ok(mut v) = rx.recv() {
        while let Ok(n) = rx.try_recv() {
            v = n;
        }
        let msg = match v {
            Some(v) => format!("attached\0{}\0{}", match v.depth { Depth::True => "true", Depth::C256 => "256", Depth::C16 => "16" }, v.console),
            None => "unattached".into(),
        };
        // It may still be starting, or be restarting after an update.
        for _ in 0..100 {
            if ipc::tell(&path, &msg).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// `tui --keeper W H DEPTH CONSOLE`, started by `attach`. Returns when the desktop ends.
pub fn keeper(args: &[String]) -> i32 {
    match keep(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tui: {e}");
            1
        }
    }
}

fn keep(args: &[String]) -> io::Result<()> {
    let n = |i: usize| args.get(i).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
    let size = |i: usize| args.get(i).and_then(|s| s.parse::<u16>().ok()).unwrap_or(80).clamp(2, 2000);
    let path = socket();
    ipc::private(path.parent().unwrap())?;
    if running() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&path);
    let l = UnixListener::bind(&path)?;
    l.set_nonblocking(true)?;
    let (mut term, theirs) = pty()?;
    set_size(term.as_raw_fd(), size(0), size(1));
    let mut c = Command::new(crate::update::program());
    c.env("TUI_KEPT", format!("{} {}", n(2), n(3))).stdin(theirs.try_clone()?).stdout(theirs.try_clone()?).stderr(theirs);
    // SAFETY: both calls are async-signal-safe and touch nothing shared.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            if libc::ioctl(0, libc::TIOCSCTTY, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = c.spawn()?;
    // Our copies of the desktop's end must close, or its end would never be seen.
    drop(c);
    nonblocking(term.as_raw_fd());
    let (tx, rx) = channel();
    let to = ipc::temp_dir().join(format!("{}.sock", child.id()));
    std::thread::spawn(move || herald(to, rx));
    let r = relay(&l, &mut term, &tx);
    let _ = std::fs::remove_file(&path);
    drop(term);
    let _ = child.wait();
    r
}

fn relay(l: &UnixListener, term: &mut File, tx: &Sender<Option<View>>) -> io::Result<()> {
    let mut all: Vec<Viewer> = vec![];
    let mut typed: Vec<u8> = vec![];
    let mut seen: Option<View> = None;
    let mut buf = vec![0; 64 << 10];
    loop {
        // Read on only as fast as the slowest viewer that is still awake.
        let room = all.iter().all(|v| v.view.is_none() || v.stale || v.stalled() || v.waiting < AHEAD);
        let ask = |fd: RawFd, read: bool, write: bool| libc::pollfd { fd, events: if read { libc::POLLIN } else { 0 } | if write { libc::POLLOUT } else { 0 }, revents: 0 };
        let mut fds = vec![ask(l.as_raw_fd(), true, false), ask(term.as_raw_fd(), room, !typed.is_empty())];
        fds.extend(all.iter().map(|v| ask(v.s.as_raw_fd(), typed.len() < 64 << 10, !v.out.is_empty())));
        let wait = if all.iter().any(|v| !v.out.is_empty()) { 500 } else { -1 };
        // SAFETY: the pointer and length describe a live vector.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        // Someone new to show things to, or an old one back.
        let mut fresh = false;
        let mut leave = false;
        for (v, f) in all.iter_mut().zip(&fds[2..]) {
            if f.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                match v.s.read(&mut buf) {
                    Ok(0) => v.gone = true,
                    Ok(n) => v.inbox.0.extend(&buf[..n]),
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                    Err(_) => v.gone = true,
                }
                loop {
                    match v.inbox.take() {
                        Ok(Some((TYPED, d))) if v.view.is_some() => typed.extend(d),
                        Ok(Some((VIEW, d))) => {
                            fresh |= v.view.is_none();
                            v.view = View::unpack(&d).or(v.view);
                        }
                        Ok(Some((LEAVE, _))) => leave = true,
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(()) => {
                            v.gone = true;
                            break;
                        }
                    }
                }
            }
            if v.stalled() && !v.stale {
                v.skip();
            }
            v.send();
            if v.stale && v.out.is_empty() {
                v.stale = false;
                fresh = true;
            }
        }
        if leave {
            for v in &mut all {
                if v.view.take().is_some() {
                    v.push(frame(BYE, b"left"));
                    v.send();
                }
            }
        }
        all.retain(|v| !v.gone);
        let now = all.iter().filter_map(|v| v.view).reduce(View::meet);
        if now != seen || fresh {
            if let Some(v) = now {
                set_size(term.as_raw_fd(), v.w, v.h);
            }
            let _ = tx.send(now);
            seen = now;
        }
        if fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            match term.read(&mut buf) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                // The desktop has ended.
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for v in all.iter_mut().filter(|v| v.view.is_some() && !v.stale) {
                        v.push(frame(SHOW, &buf[..n]));
                        v.send();
                    }
                }
            }
        }
        if !typed.is_empty() {
            match term.write(&typed) {
                Ok(n) => drop(typed.drain(..n)),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(_) => break,
            }
        }
        if fds[0].revents & libc::POLLIN != 0
            && let Ok((s, _)) = l.accept()
            && s.set_nonblocking(true).is_ok() {
                all.push(Viewer { s, inbox: Inbox::default(), view: None, out: VecDeque::new(), sent: 0, waiting: 0, moved: Instant::now(), stale: false, gone: false });
            }
    }
    for v in all.iter_mut().filter(|v| v.view.is_some()) {
        v.push(frame(BYE, b"over"));
        let _ = v.s.set_nonblocking(false);
        let _ = v.s.set_write_timeout(Some(Duration::from_secs(1)));
        v.send();
    }
    Ok(())
}

/// Ask our keeper to let everyone looking go. The desktop carries on.
pub fn detach() -> Result<(), String> {
    if !kept() {
        return Err("Start it with tui attach, and you can".into());
    }
    reach().and_then(|mut s| s.write_all(&frame(LEAVE, b""))).map_err(|e| e.to_string())
}

fn look(console: bool) -> View {
    let (w, h) = crossterm::terminal::size().unwrap_or((80, 24));
    View { w, h, depth: crate::render::detect_depth(), console }
}

/// Connect to the desktop that was left running, or start one that can be.
fn connect(v: View) -> io::Result<UnixStream> {
    if let Ok(s) = reach() {
        return Ok(s);
    }
    let mut c = Command::new(crate::update::program());
    c.arg("--keeper").args([v.w.to_string(), v.h.to_string(), (v.depth as u8).to_string(), (v.console as u8).to_string()]);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    // A session of its own, so that closing this terminal does not reach it.
    // SAFETY: setsid is async-signal-safe and touches nothing shared.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut k = c.spawn()?;
    for _ in 0..250 {
        if let Ok(s) = reach() {
            return Ok(s);
        }
        if k.try_wait()?.is_some() {
            let mut why = String::new();
            let _ = k.stderr.take().map(|mut e| e.read_to_string(&mut why));
            return Err(io::Error::other(why.trim().trim_start_matches("tui: ").to_string()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(io::Error::other("the desktop did not start"))
}

/// `tui attach`. Returns the exit code.
pub fn attach() -> i32 {
    match view() {
        Ok(Some(end)) if end == b"left" => {
            println!("The desktop is still running. Come back to it with: tui attach");
            0
        }
        Ok(Some(_)) => 0,
        Ok(None) => {
            eprintln!("tui: lost the desktop");
            1
        }
        Err(e) => {
            eprintln!("tui: {e}");
            1
        }
    }
}

/// Show the desktop here until one side leaves. Returns what the keeper said last.
fn view() -> io::Result<Option<Vec<u8>>> {
    let console = std::env::var("TERM").as_deref() == Ok("linux");
    let mut s = connect(look(console))?;
    let out = Arc::new(Mutex::new(s.try_clone()?));
    let send = |out: &Mutex<UnixStream>, k: u8, d: &[u8]| out.lock().unwrap().write_all(&frame(k, d));
    let mut sig = signal_hook::iterator::Signals::new([libc::SIGWINCH, libc::SIGTERM, libc::SIGHUP, libc::SIGINT])?;
    if let Err(e) = crate::enter(console) {
        crate::leave();
        return Err(e);
    }
    send(&out, VIEW, &look(console).pack())?;
    let o = out.clone();
    std::thread::spawn(move || {
        for x in sig.forever() {
            if x != libc::SIGWINCH {
                crate::leave();
                std::process::exit(0);
            }
            let _ = send(&o, VIEW, &look(console).pack());
        }
    });
    std::thread::spawn(move || {
        // Not std's stdin, whose buffer would hold on to what is typed.
        // SAFETY: descriptor 0 stays open, since the file is never dropped.
        let mut tty = std::mem::ManuallyDrop::new(unsafe { File::from_raw_fd(0) });
        let mut b = [0; 4096];
        loop {
            match tty.read(&mut b) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                // The terminal went away. The desktop stays.
                Ok(0) | Err(_) => std::process::exit(0),
                Ok(n) => {
                    if send(&out, TYPED, &b[..n]).is_err() {
                        return;
                    }
                }
            }
        }
    });
    let mut inbox = Inbox::default();
    let mut b = vec![0; 64 << 10];
    let end = 'on: loop {
        match s.read(&mut b) {
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Ok(0) | Err(_) => break None,
            Ok(n) => {
                inbox.0.extend(&b[..n]);
                let mut o = io::stdout().lock();
                while let Ok(Some((k, d))) = inbox.take() {
                    match k {
                        SHOW => {
                            if o.write_all(&d).is_err() {
                                std::process::exit(0);
                            }
                        }
                        BYE => break 'on Some(d),
                        _ => {}
                    }
                }
                let _ = o.flush();
            }
        }
    };
    crate::leave();
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_being_cut_up() {
        let all = [frame(SHOW, b"hello"), frame(BYE, b""), frame(TYPED, &[7; 300])].concat();
        let mut i = Inbox::default();
        let mut got = vec![];
        for c in all.chunks(3) {
            i.0.extend(c);
            while let Ok(Some(m)) = i.take() {
                got.push(m);
            }
        }
        assert_eq!(got, [(SHOW, b"hello".to_vec()), (BYE, vec![]), (TYPED, vec![7; 300])]);
        i.0.extend([SHOW, 255, 255, 255, 255]);
        assert!(i.take().is_err());
    }

    #[test]
    fn two_viewers_share_what_both_can_show() {
        let a = View { w: 200, h: 40, depth: Depth::True, console: false };
        let b = View { w: 100, h: 60, depth: Depth::C16, console: true };
        assert_eq!(a.meet(b), View { w: 100, h: 40, depth: Depth::C16, console: false });
        assert_eq!(View::unpack(&b.pack()), Some(b));
        assert_eq!(View::unpack(b"x"), None);
    }

    #[test]
    fn a_viewer_that_sleeps_is_not_waited_for() {
        let (a, mut b) = UnixStream::pair().unwrap();
        a.set_nonblocking(true).unwrap();
        let mut v = Viewer { s: a, inbox: Inbox::default(), view: None, out: VecDeque::new(), sent: 0, waiting: 0, moved: Instant::now(), stale: false, gone: false };
        for _ in 0..40 {
            v.push(frame(SHOW, &[b'x'; 50_000]));
            v.send();
        }
        assert!(v.waiting > 0 && !v.stalled());
        v.moved = Instant::now() - STALL * 2;
        assert!(v.stalled());
        v.skip();
        assert!(v.out.len() <= 1 && v.stale);
        // It wakes up, and what it reads is still whole messages.
        b.set_nonblocking(true).unwrap();
        let (mut i, mut buf, mut n) = (Inbox::default(), vec![0; 1 << 16], 0);
        for _ in 0..200 {
            while let Ok(k) = b.read(&mut buf) {
                i.0.extend(&buf[..k]);
            }
            v.send();
            while let Some((k, d)) = i.take().unwrap() {
                assert_eq!((k, d.len()), (SHOW, 50_000));
                n += 1;
            }
        }
        assert!(n > 0 && v.out.is_empty() && i.0.is_empty());
    }
}
