//! A mouse for the bare Linux console, where terminals report none. Reads
//! `/dev/input/mice`, which needs membership of the `input` group.

use crate::shell::Msg;
use std::io::{Read, Write};
use std::sync::mpsc::Sender;

/// Whether something graphical has borrowed the console, such as a game.
fn lent() -> bool {
    const KDGETMODE: u32 = 0x4b3b;
    const KD_GRAPHICS: libc::c_int = 1;
    let mut mode: libc::c_int = 0;
    // SAFETY: writes one int, and fails harmlessly on anything but a console.
    unsafe { libc::ioctl(0, KDGETMODE as _, &mut mode) == 0 && mode == KD_GRAPHICS }
}

/// True while our virtual console is the one on screen, showing text.
fn active() -> bool {
    if lent() {
        return false;
    }
    let Ok(on) = std::fs::read_to_string("/sys/class/tty/tty0/active") else { return true };
    let Ok(us) = std::fs::read_link("/proc/self/fd/0") else { return true };
    us.to_string_lossy() == format!("/dev/{}", on.trim())
}

/// Start reading. Returns false when the device is missing or not ours to read.
pub fn start(tx: Sender<Msg>) -> bool {
    let test = std::env::var("TUI_MOUSE_DEV").ok();
    let path = test.clone().unwrap_or_else(|| "/dev/input/mice".into());
    let mut o = std::fs::OpenOptions::new();
    let Ok(mut f) = o.read(true).write(true).open(&path) else { return false };
    let mut size = 3;
    if test.is_none() {
        // The IntelliMouse knock: afterwards packets have a fourth byte, the wheel.
        let mut ack = [0; 1];
        for b in [0xf3, 200, 0xf3, 100, 0xf3, 80] {
            if f.write_all(&[b]).is_err() || f.read(&mut ack).is_err() {
                break;
            }
            size = 4;
        }
    }
    std::thread::spawn(move || {
        let mut p = [0u8; 4];
        while f.read_exact(&mut p[..size]).is_ok() {
            // Bit 3 is always set in a real first byte.
            if p[0] & 8 == 0 || !(test.is_some() || active()) {
                continue;
            }
            let dx = p[1] as i32 - if p[0] & 0x10 != 0 { 256 } else { 0 };
            let dy = p[2] as i32 - if p[0] & 0x20 != 0 { 256 } else { 0 };
            let wheel = if size == 4 { p[3] as i8 as i32 } else { 0 };
            if tx.send(Msg::ConMouse { dx, dy: -dy, buttons: p[0] & 7, wheel }).is_err() {
                return;
            }
        }
    });
    true
}
