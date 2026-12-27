//! A pretend player, so the buttons in the bar have something to do. It makes no sound.

use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub title: String,
    pub playing: bool,
    pub prev: bool,
    pub next: bool,
    pub error: Option<String>,
}

const SONGS: [&str; 4] = ["Erik Satie - Gymnopédie No. 1", "Claude Debussy - Clair de lune", "Scott Joplin - The Entertainer", "Edvard Grieg - Morning Mood"];
static AT: Mutex<(usize, bool)> = Mutex::new((0, true));
type Wake = Arc<dyn Fn() + Send + Sync>;
static WAKE: Mutex<Option<Wake>> = Mutex::new(None);

pub fn now() -> Now {
    let (i, playing) = *AT.lock().unwrap();
    Now { title: SONGS[i].into(), playing, prev: true, next: true, error: None }
}

pub fn start(wake: Wake) {
    *WAKE.lock().unwrap() = Some(wake);
}

pub fn press(what: &str) -> Result<(), String> {
    {
        let mut at = AT.lock().unwrap();
        match what {
            "next" => at.0 = (at.0 + 1) % SONGS.len(),
            "prev" => at.0 = (at.0 + SONGS.len() - 1) % SONGS.len(),
            _ => at.1 = !at.1,
        }
    }
    let wake = WAKE.lock().unwrap().clone();
    if let Some(w) = wake {
        w();
    }
    Ok(())
}
