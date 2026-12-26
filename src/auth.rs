//! Password checks for the lock screen, through the system's PAM library.
//!
//! PAM is loaded at run time, so the binary neither links to it nor needs its
//! headers to build. As an ordinary user, `pam_unix` verifies through its own
//! setuid helper; nothing here runs with privileges.

use libc::{c_char, c_int, c_void};
use std::ffi::{CStr, CString};
use std::process::Command;

#[repr(C)]
struct Message {
    style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct Response {
    resp: *mut c_char,
    code: c_int,
}

#[repr(C)]
struct Conv {
    conv: extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

type Start = unsafe extern "C" fn(*const c_char, *const c_char, *const Conv, *mut *mut c_void) -> c_int;
type Step = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

const ECHO_OFF: c_int = 1;
const ECHO_ON: c_int = 2;
const CONV_ERR: c_int = 19;

extern "C" fn converse(n: c_int, msg: *mut *const Message, resp: *mut *mut Response, data: *mut c_void) -> c_int {
    if n <= 0 || n > 32 || msg.is_null() || resp.is_null() || data.is_null() {
        return CONV_ERR;
    }
    // SAFETY: PAM passes `n` message pointers and takes ownership of the calloc'd
    // replies. `data` is the CString that `check` keeps alive for the whole call.
    unsafe {
        let out = libc::calloc(n as usize, size_of::<Response>()) as *mut Response;
        if out.is_null() {
            return CONV_ERR;
        }
        for i in 0..n as usize {
            let m = *msg.add(i);
            if !m.is_null() && matches!((*m).style, ECHO_OFF | ECHO_ON) {
                (*out.add(i)).resp = libc::strdup(data as *const c_char);
            }
        }
        *resp = out;
    }
    0
}

struct Pam {
    start: Start,
    auth: Step,
    end: Step,
}

fn load() -> Option<Pam> {
    // SAFETY: the symbols have had these signatures for as long as Linux-PAM has existed.
    unsafe {
        let h = libc::dlopen(c"libpam.so.0".as_ptr(), libc::RTLD_NOW);
        if h.is_null() {
            return None;
        }
        let sym = |n: &CStr| Some(libc::dlsym(h, n.as_ptr())).filter(|p| !p.is_null());
        Some(Pam {
            start: std::mem::transmute::<*mut c_void, Start>(sym(c"pam_start")?),
            auth: std::mem::transmute::<*mut c_void, Step>(sym(c"pam_authenticate")?),
            end: std::mem::transmute::<*mut c_void, Step>(sym(c"pam_end")?),
        })
    }
}

fn service() -> Option<&'static str> {
    ["tui", "login"].into_iter().find(|s| ["/etc/pam.d", "/usr/lib/pam.d"].iter().any(|d| std::path::Path::new(d).join(s).exists()))
}

pub fn user() -> String {
    // SAFETY: getpwuid returns a pointer into static storage or null.
    unsafe {
        let p = libc::getpwuid(libc::getuid());
        if p.is_null() { String::new() } else { CStr::from_ptr((*p).pw_name).to_string_lossy().into_owned() }
    }
}

/// Why locking would be a trap here, if it would. Checked before every lock.
pub fn unavailable() -> Option<&'static str> {
    if load().is_none() {
        return Some("PAM is not installed, so there would be no way to check your password");
    }
    if service().is_none() {
        return Some("There is no PAM service to check your password with");
    }
    let o = Command::new("passwd").args(["-S", &user()]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).into_owned();
    match s.split_whitespace().nth(1) {
        Some("L" | "LK" | "NP") => Some("Your account has no password, so you could not unlock again"),
        _ => None,
    }
}

/// Verify the password of the current user. Slow by design on failure.
pub fn check(mut password: String) -> bool {
    let ok = (|| {
        let pam = load()?;
        let (svc, usr) = (CString::new(service()?).ok()?, CString::new(user()).ok()?);
        let pw = CString::new(password.as_str()).ok()?;
        let conv = Conv { conv: converse, data: pw.as_ptr() as *mut c_void };
        let mut h = std::ptr::null_mut();
        // SAFETY: every pointer outlives the calls, and `h` is only used after a
        // successful start.
        let r = unsafe {
            if (pam.start)(svc.as_ptr(), usr.as_ptr(), &conv, &mut h) != 0 {
                return None;
            }
            let r = (pam.auth)(h, 0);
            (pam.end)(h, r);
            r
        };
        wipe(pw.into_bytes());
        Some(r == 0)
    })();
    wipe(std::mem::take(&mut password).into_bytes());
    ok.unwrap_or(false)
}

fn wipe(mut b: Vec<u8>) {
    for x in &mut b {
        // SAFETY: plain write to an owned byte; volatile so it is not optimised out.
        unsafe { std::ptr::write_volatile(x, 0) };
    }
}
