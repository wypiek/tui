//! What is playing, and the buttons for it. Players of every kind, browsers included,
//! describe themselves on the session bus (MPRIS), so this needs no other program.

use crate::dbus::block_on;
use futures_core::Stream;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Once};
use std::task::Poll;
use std::time::Duration;
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream, OwnedVariant};

const PREFIX: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    /// Empty when there is no player worth showing.
    pub title: String,
    pub playing: bool,
    pub prev: bool,
    pub next: bool,
    pub error: Option<String>,
}

struct Shared {
    now: Now,
    /// The player last shown, which keeps its place while it is paused.
    name: String,
    conn: Option<Connection>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { now: Now { title: String::new(), playing: false, prev: false, next: false, error: None }, name: String::new(), conn: None });

pub fn now() -> Now {
    SHARED.lock().unwrap().now.clone()
}

/// Start following the players. Doing it again changes nothing.
pub fn start(wake: Arc<dyn Fn() + Send + Sync>) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(move || {
            loop {
                let e = block_on(follow(&*wake)).err();
                {
                    let mut s = SHARED.lock().unwrap();
                    s.conn = None;
                    s.now = Now { error: Some(e.map_or("The session bus went away".into(), |_| "There is no session bus here, so players cannot be reached".into())), ..Now::default() };
                }
                wake();
                std::thread::sleep(Duration::from_secs(30));
            }
        });
    });
}

async fn connect() -> zbus::Result<Connection> {
    // A player that hangs must not take the others with it.
    zbus::connection::Builder::session().method_timeout(Duration::from_secs(2)).build().await
}

async fn follow(wake: &(dyn Fn() + Send + Sync)) -> zbus::Result<()> {
    let conn = connect().await?;
    let changed = MatchRule::builder().msg_type(Type::Signal).interface("org.freedesktop.DBus.Properties").member("PropertiesChanged").path(PATH).build()?;
    let moved = MatchRule::builder().msg_type(Type::Signal).sender("org.freedesktop.DBus").interface("org.freedesktop.DBus").member("NameOwnerChanged").arg0ns(PREFIX).build()?;
    let mut changed = MessageStream::for_match_rule(changed, &conn, None).await?;
    let mut moved = MessageStream::for_match_rule(moved, &conn, None).await?;
    SHARED.lock().unwrap().conn = Some(conn.clone());
    loop {
        let (name, now) = read(&conn).await?;
        let new = {
            let mut s = SHARED.lock().unwrap();
            let new = s.now != now;
            (s.name, s.now) = (name, now);
            new
        };
        if new {
            wake();
        }
        // Players send several changes for one song. Read once for all that are here.
        let mut any = false;
        let open = std::future::poll_fn(|cx| {
            for s in [&mut changed, &mut moved] {
                loop {
                    match Pin::new(&mut *s).poll_next(cx) {
                        Poll::Ready(Some(_)) => any = true,
                        Poll::Ready(None) => return Poll::Ready(false),
                        Poll::Pending => break,
                    }
                }
            }
            if any { Poll::Ready(true) } else { Poll::Pending }
        });
        if !open.await {
            return Ok(());
        }
    }
}

/// Ask every player, and settle on one.
async fn read(conn: &Connection) -> zbus::Result<(String, Now)> {
    let names = zbus::fdo::DBusProxy::new(conn).await?.list_names().await?;
    let last = SHARED.lock().unwrap().name.clone();
    let mut best: Option<(u8, String, Now)> = None;
    // playerctld repeats what another player says.
    for n in names.iter().map(|n| n.to_string()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.") && !n.ends_with(".playerctld")) {
        let Ok(m) = conn.call_method(Some(n.as_str()), PATH, Some("org.freedesktop.DBus.Properties"), "GetAll", &PLAYER).await else { continue };
        let Ok(p) = m.body().deserialize::<HashMap<String, OwnedVariant>>() else { continue };
        let Some(now) = describe(p) else { continue };
        let rank = now.playing as u8 * 2 + (n == last) as u8;
        if best.as_ref().is_none_or(|b| rank > b.0) {
            best = Some((rank, n, now));
        }
    }
    // Remember who it was, so that a player which stops and starts keeps its place.
    Ok(best.map_or((last, Now::default()), |b| (b.1, b.2)))
}

/// Make sense of one player's properties. None when it has nothing to show.
fn describe(mut p: HashMap<String, OwnedVariant>) -> Option<Now> {
    let mut text = |k: &str| p.remove(k).and_then(|v| String::try_from(v).ok());
    let playing = match text("PlaybackStatus")?.as_str() {
        "Playing" => true,
        "Paused" => false,
        _ => return None,
    };
    let mut meta = p.remove("Metadata").and_then(|v| HashMap::<String, OwnedVariant>::try_from(v).ok()).unwrap_or_default();
    // Titles come from web pages too, so no control characters get through.
    let clean = |s: String| s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect::<String>().trim().to_string();
    let title = meta.remove("xesam:title").and_then(|v| String::try_from(v).ok()).map(clean).unwrap_or_default();
    let artist = meta.remove("xesam:artist").and_then(|v| Vec::<String>::try_from(v).ok()).map(|v| clean(v.join(", "))).unwrap_or_default();
    let title = match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} - {title}"),
        (true, true) => "Music".into(),
        _ => artist + &title,
    };
    let mut can = |k: &str| p.remove(k).and_then(|v| bool::try_from(v).ok()).unwrap_or(true);
    Some(Now { title, playing, prev: can("CanGoPrevious"), next: can("CanGoNext"), error: None })
}

/// Press a button: `play`, `next` or `prev`. Works whether or not the widget is on.
pub fn press(what: &str) -> Result<(), String> {
    let method = match what {
        "next" => "Next",
        "prev" => "Previous",
        _ => "PlayPause",
    };
    let (conn, shown) = {
        let s = SHARED.lock().unwrap();
        (s.conn.clone(), (!s.now.title.is_empty()).then(|| s.name.clone()))
    };
    block_on(async {
        let conn = match conn {
            Some(c) => c,
            None => connect().await.map_err(|_| "There is no session bus here, so players cannot be reached")?,
        };
        // The one in the bar, without asking the others: one of them may be stuck.
        let name = match shown {
            Some(n) => n,
            None => {
                let (n, now) = read(&conn).await.map_err(|e| e.to_string())?;
                if now.title.is_empty() {
                    return Err("Start something in a music player or a browser first".to_string());
                }
                n
            }
        };
        conn.call_method(Some(name.as_str()), PATH, Some(PLAYER), method, &()).await.map(drop).map_err(|e| e.to_string())
    })
}

/// One look, for `tui widget test`.
pub fn look() -> Now {
    block_on(async { read(&connect().await?).await }).map(|r| r.1).unwrap_or_else(|e: zbus::Error| Now { error: Some(e.to_string()), ..Now::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::Variant;

    fn own<'a>(v: impl Into<Variant<'a>>) -> OwnedVariant {
        OwnedVariant::try_from(&v.into()).unwrap()
    }

    fn player(status: &str, title: &str, artist: Vec<&str>) -> HashMap<String, OwnedVariant> {
        let meta: HashMap<String, Variant> = [("xesam:title".to_string(), Variant::from(title)), ("xesam:artist".to_string(), Variant::from(artist))].into();
        [("PlaybackStatus".to_string(), own(status)), ("Metadata".to_string(), own(meta)), ("CanGoNext".to_string(), own(false))].into()
    }

    #[test]
    fn players_are_described() {
        let d = |s, t, a| describe(player(s, t, a));
        let n = d("Playing", "Feeling Good", vec!["Nina Simone"]).unwrap();
        assert_eq!((n.title.as_str(), n.playing, n.prev, n.next), ("Nina Simone - Feeling Good", true, true, false));
        assert_eq!(d("Paused", "Stream", vec![]).unwrap().title, "Stream");
        assert_eq!(d("Paused", "", vec!["A", "B"]).unwrap().title, "A, B");
        assert_eq!(d("Playing", "", vec![]).unwrap().title, "Music");
        assert_eq!(d("Playing", "a\u{1b}[31mb\nc", vec![]).unwrap().title, "a[31mb c");
        assert_eq!(d("Stopped", "x", vec![]), None);
        assert_eq!(describe(HashMap::new()), None);
    }
}
