//! Runs one widget's command, over and over, and keeps the last line it printed.

use crate::widget::{State, Widget};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A line longer than this is not meant for a bar.
const LINE: u64 = 4096;

/// The command's process group while it runs, and whether to start no more.
#[derive(Default)]
struct Proc {
    pid: Option<i32>,
    stop: bool,
}

/// Dropping this ends the command and everything it started.
pub struct Run {
    state: Arc<Mutex<State>>,
    proc: Arc<Mutex<Proc>>,
    again: Sender<Duration>,
}

impl Run {
    pub fn start(w: &Widget, wake: Arc<dyn Fn() + Send + Sync>) -> Run {
        let (again, rx) = channel();
        let r = Run { state: Arc::default(), proc: Arc::default(), again };
        let (w, state, proc) = (w.clone(), r.state.clone(), r.proc.clone());
        std::thread::spawn(move || cycle(&w, &state, &proc, &rx, &*wake));
        r
    }
    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }
    pub fn refresh(&self, after: Duration) {
        let _ = self.again.send(after);
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let mut p = self.proc.lock().unwrap();
        p.stop = true;
        if let Some(pid) = p.pid {
            // SAFETY: plain syscall. The group still exists, since `once` clears the
            // number under this lock before it lets go of the process.
            unsafe { libc::kill(-pid, libc::SIGTERM) };
        }
    }
}

fn cycle(w: &Widget, state: &Mutex<State>, proc: &Mutex<Proc>, again: &Receiver<Duration>, wake: &dyn Fn()) {
    loop {
        // Requests made before this run are answered by it.
        while again.try_recv().is_ok() {}
        let mut woken = Instant::now() - Duration::from_secs(1);
        let end = once(w, true, proc, &mut |line| {
            let mut s = state.lock().unwrap();
            let new = State { line, error: None };
            if *s != new {
                *s = new;
                drop(s);
                // A chatty command does not get to redraw the screen for every line.
                if woken.elapsed() > Duration::from_millis(50) {
                    woken = Instant::now();
                    wake();
                }
            }
        });
        let Some(end) = end else { return };
        if !end.printed {
            *state.lock().unwrap() = State { line: String::new(), error: end.error };
        }
        wake();
        match again.recv_timeout(w.every) {
            Ok(d) => std::thread::sleep(d),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub struct End {
    printed: bool,
    pub error: Option<String>,
}

/// Run the command to its end, handing over each line. None when told to stop, which
/// takes a process group of its `own`.
fn once(w: &Widget, own: bool, proc: &Mutex<Proc>, line: &mut dyn FnMut(String)) -> Option<End> {
    let fail = |e: String| Some(End { printed: false, error: Some(e) });
    if let Some(m) = w.missing() {
        return if proc.lock().unwrap().stop { None } else { fail(format!("It needs {m}, which is not installed")) };
    }
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg(&w.command).current_dir(crate::cmd::home()).env("TUI_SOCKET", crate::ipc::socket_path());
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if own {
        c.process_group(0);
    }
    let mut ch = {
        let mut p = proc.lock().unwrap();
        if p.stop {
            return None;
        }
        match c.spawn() {
            Ok(ch) => {
                p.pid = Some(ch.id() as i32);
                ch
            }
            Err(e) => return fail(e.to_string()),
        }
    };
    let err = ch.stderr.take();
    // Read beside the rest, so a noisy command never blocks on a full pipe.
    let err = std::thread::spawn(move || {
        let mut last = None;
        lines(err, &mut |l| last = Some(l).filter(|l| !l.trim().is_empty()).or(last.take()));
        last
    });
    let mut printed = false;
    lines(ch.stdout.take(), &mut |l| {
        printed = true;
        line(l);
    });
    // Wait without letting go of the number, then forget it before anyone can reuse it.
    // SAFETY: a zeroed siginfo is valid, and the child is ours and not yet waited for.
    unsafe {
        let mut i: libc::siginfo_t = std::mem::zeroed();
        while libc::waitid(libc::P_PID, ch.id(), &mut i, libc::WEXITED | libc::WNOWAIT) == -1 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {}
    }
    let (ok, stop) = {
        let mut p = proc.lock().unwrap();
        p.pid = None;
        (ch.wait(), p.stop)
    };
    if stop {
        return None;
    }
    let error = match ok {
        Ok(s) if s.success() => None,
        // Something it left behind may hold the pipe open, so do not wait for that.
        Ok(s) => (0..10).any(|_| err.is_finished() || { std::thread::sleep(Duration::from_millis(20)); false }).then(|| err.join().ok().flatten()).flatten().or_else(|| Some(s.code().map_or("It was killed".into(), |c| format!("It ended with code {c}")))),
        Err(e) => Some(e.to_string()),
    };
    Some(End { printed, error })
}

fn lines(from: Option<impl Read>, f: &mut dyn FnMut(String)) {
    let Some(r) = from else { return };
    let mut r = BufReader::new(r);
    let mut b = vec![];
    loop {
        b.clear();
        match r.by_ref().take(LINE).read_until(b'\n', &mut b) {
            Ok(0) | Err(_) => return,
            Ok(_) => f(String::from_utf8_lossy(&b).trim_end_matches(['\r', '\n']).to_string()),
        }
    }
}

/// One run, for `tui widget test`. It shares our process group, so Ctrl+C ends both.
pub fn test(w: &Widget, line: &mut dyn FnMut(String)) -> End {
    once(w, false, &Mutex::default(), line).expect("nobody stops it")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(command: &str) -> Widget {
        Widget::parse("t", &toml::toml! { command = "x" }.to_string()).map(|w| Widget { command: command.into(), ..w.0 }).unwrap()
    }

    #[test]
    fn output_and_failures_are_told_apart() {
        let run = |c: &str| {
            let mut v = vec![];
            let e = test(&widget(c), &mut |l| v.push(l));
            (v, e.printed, e.error)
        };
        assert_eq!(run("echo a; printf b"), (vec!["a".into(), "b".into()], true, None));
        assert_eq!(run("true"), (vec![], false, None));
        assert_eq!(run("exit 3").2, Some("It ended with code 3".into()));
        assert!(run("no-such-program-here").2.unwrap().contains("not found"));
        assert_eq!(run("head -c 100000 /dev/zero | tr '\\0' x").0[0].len(), LINE as usize);
        let w = Widget { needs: vec!["no-such-program".into()], ..widget("echo a") };
        assert!(test(&w, &mut |_| panic!()).error.unwrap().contains("no-such-program"));
    }

    #[test]
    fn stopping_ends_what_the_command_started() {
        let r = Run::start(&widget("sleep 4321 & echo $!; wait"), Arc::new(|| {}));
        let until = |f: &dyn Fn() -> bool| (0..200).any(|_| f() || { std::thread::sleep(Duration::from_millis(20)); false });
        assert!(until(&|| !r.state().line.is_empty()));
        let pid = r.state().line;
        drop(r);
        // Gone, or dead and waiting to be collected.
        assert!(until(&|| std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |s| s.contains(") Z"))));
    }

    #[test]
    fn a_refresh_does_not_wait_for_its_turn() {
        let f = std::env::temp_dir().join(format!("tui-widget-{}", std::process::id()));
        let w = Widget { every: Duration::from_secs(3600), ..widget(&format!("echo x >> {0}; wc -l < {0}", f.display())) };
        let r = Run::start(&w, Arc::new(|| {}));
        let until = |s: &str| (0..200).any(|_| r.state().line.trim() == s || { std::thread::sleep(Duration::from_millis(20)); false });
        assert!(until("1"));
        // The first run may still be ending, so ask until it is heard.
        assert!((0..100).any(|_| { r.refresh(Duration::ZERO); std::thread::sleep(Duration::from_millis(20)); r.state().line.trim() != "1" }));
        drop(r);
        let _ = std::fs::remove_file(f);
    }
}
