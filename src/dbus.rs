//! The desktop notification service, so `notify-send` and graphical apps reach
//! our toasts. Skipped quietly when another desktop already provides it.

use crate::shell::Msg;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use zbus::OwnedVariant;

struct Server {
    tx: Sender<Msg>,
    next: AtomicU32,
}

/// Bodies may carry simple markup, which means nothing in cells.
fn plain(s: &str) -> String {
    let (mut out, mut tag) = (String::new(), false);
    for (i, c) in s.char_indices() {
        match c {
            '<' if s[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: String, replaces_id: u32, _app_icon: String, summary: String, body: String, _actions: Vec<String>, hints: HashMap<String, OwnedVariant>, _expire_timeout: i32) -> u32 {
        let urgent = hints.get("urgency").and_then(|v| u8::try_from(v).ok()) == Some(2);
        let title = if summary.is_empty() { app_name } else { summary };
        let _ = self.tx.send(Msg::Notify { title: plain(&title), body: plain(&body), urgent });
        if replaces_id > 0 { replaces_id } else { self.next.fetch_add(1, Ordering::Relaxed) }
    }
    fn close_notification(&self, _id: u32) {}
    fn get_capabilities(&self) -> Vec<String> {
        vec!["body".into()]
    }
    fn get_server_information(&self) -> (String, String, String, String) {
        ("tui".into(), "tui".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }
}

/// Drive one future on this thread. zbus runs its own I/O elsewhere.
pub fn block_on<F: Future>(f: F) -> F::Output {
    struct Park(std::thread::Thread);
    impl std::task::Wake for Park {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }
    let w = std::sync::Arc::new(Park(std::thread::current())).into();
    let mut cx = std::task::Context::from_waker(&w);
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => return v,
            std::task::Poll::Pending => std::thread::park(),
        }
    }
}

pub fn serve(tx: Sender<Msg>) {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return;
    }
    std::thread::spawn(move || {
        let s = Server { tx, next: AtomicU32::new(1) };
        let conn = zbus::connection::Builder::session().serve_at("/org/freedesktop/Notifications", s).name("org.freedesktop.Notifications").build();
        let conn = block_on(conn);
        if let Ok(c) = conn {
            // Dropping the connection would give the name up.
            std::mem::forget(c);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn markup_is_stripped() {
        assert_eq!(super::plain("<b>hi</b> a < b &amp; c <a href=\"x\">link</a>"), "hi a < b & c link");
    }
}
