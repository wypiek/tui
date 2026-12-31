//! What Steam has installed, read from the files it keeps, and which game it is
//! running. Steam itself is only started to play something.

use crate::games::{Game, Start};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Where Steam lives under the home folder, and what starts that copy of it.
const HOMES: [(&str, &str); 6] = [
    (".steam/steam", "steam"),
    (".steam/root", "steam"),
    (".local/share/Steam", "steam"),
    (".var/app/com.valvesoftware.Steam/.local/share/Steam", "flatpak run com.valvesoftware.Steam"),
    (".var/app/com.valvesoftware.Steam/data/Steam", "flatpak run com.valvesoftware.Steam"),
    ("snap/steam/common/.local/share/Steam", "snap run steam"),
];

/// Valve's text format: names with a text or more names inside.
#[derive(Debug, PartialEq)]
enum Vdf {
    Text(String),
    Map(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Reads what it can. A file cut short gives what came before the cut.
    fn parse(s: &str) -> Vdf {
        let mut open: Vec<(String, Vec<(String, Vdf)>)> = vec![(String::new(), vec![])];
        let mut key: Option<String> = None;
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            let word = match c {
                // Real files stay under ten deep. A broken one must not exhaust the stack.
                '{' if open.len() > 60 => break,
                '{' => {
                    open.push((key.take().unwrap_or_default(), vec![]));
                    continue;
                }
                '}' => {
                    if open.len() > 1 {
                        let (k, v) = open.pop().unwrap();
                        open.last_mut().unwrap().1.push((k, Vdf::Map(v)));
                    }
                    key = None;
                    continue;
                }
                '/' if it.peek() == Some(&'/') => {
                    it.by_ref().find(|c| *c == '\n');
                    continue;
                }
                '"' => {
                    let mut w = String::new();
                    while let Some(c) = it.next() {
                        match c {
                            '"' => break,
                            '\\' => w.extend(it.next().map(|c| match c {
                                'n' => '\n',
                                't' => '\t',
                                c => c,
                            })),
                            c => w.push(c),
                        }
                    }
                    w
                }
                c if c.is_whitespace() => continue,
                c => {
                    let mut w = String::from(c);
                    while let Some(c) = it.next_if(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '"')) {
                        w.push(c);
                    }
                    w
                }
            };
            match key.take() {
                Some(k) => open.last_mut().unwrap().1.push((k, Vdf::Text(word))),
                None => key = Some(word),
            }
        }
        while open.len() > 1 {
            let (k, v) = open.pop().unwrap();
            open.last_mut().unwrap().1.push((k, Vdf::Map(v)));
        }
        Vdf::Map(open.pop().unwrap().1)
    }

    fn inside(&self) -> &[(String, Vdf)] {
        if let Vdf::Map(v) = self { v } else { &[] }
    }
    /// Follow names inwards. Their capitals vary between versions of Steam.
    fn get(&self, path: &[&str]) -> Option<&Vdf> {
        path.iter().try_fold(self, |v, k| v.inside().iter().find(|x| x.0.eq_ignore_ascii_case(k)).map(|x| &x.1))
    }
    fn text(&self, k: &str) -> Option<&str> {
        if let Some(Vdf::Text(s)) = self.get(&[k]) { Some(s) } else { None }
    }
    fn num(&self, k: &str) -> i64 {
        self.text(k).and_then(|s| s.parse().ok()).unwrap_or(0)
    }
}

fn read(p: &Path) -> Vdf {
    Vdf::parse(&std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default())
}

fn files(d: PathBuf) -> Vec<PathBuf> {
    std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

/// The folders games are kept in, on every drive.
fn libraries(root: &Path) -> Vec<PathBuf> {
    let list = read(&root.join("steamapps/libraryfolders.vdf"));
    let more = list.inside().first().map(|x| x.1.inside()).unwrap_or(&[]).iter().filter_map(|(_, v)| match v {
        Vdf::Text(p) => Some(p.as_str()),
        v => v.text("path"),
    });
    let mut v: Vec<PathBuf> = vec![];
    for p in std::iter::once(root.to_path_buf()).chain(more.map(PathBuf::from)) {
        if let Ok(p) = p.canonicalize()
            && !v.contains(&p) {
                v.push(p);
            }
    }
    v
}

/// When each game was last played, and for how many minutes in all.
fn history(root: &Path) -> HashMap<u32, (i64, u32)> {
    let mut all: HashMap<u32, (i64, u32)> = HashMap::new();
    for user in files(root.join("userdata")) {
        let conf = read(&user.join("config/localconfig.vdf"));
        for (id, g) in conf.get(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"]).map(Vdf::inside).unwrap_or(&[]) {
            let Ok(id) = id.parse() else { continue };
            let e = all.entry(id).or_default();
            *e = (e.0.max(g.num("LastPlayed")), e.1.max(g.num("Playtime").clamp(0, u32::MAX as i64) as u32));
        }
    }
    all
}

/// The picture on its box. Steam has moved these around over the years.
fn art(root: &Path, id: u32) -> Option<PathBuf> {
    let d = root.join("appcache/librarycache");
    let own = d.join(id.to_string());
    let mut dirs = vec![own.clone()];
    dirs.extend(files(own).into_iter().filter(|p| p.is_dir()));
    ["library_600x900.jpg", "library_capsule.jpg", "header.jpg", "library_header.jpg"]
        .iter()
        .flat_map(|n| dirs.iter().map(move |d| d.join(n)).chain([d.join(format!("{id}_{n}"))]))
        .find(|p| p.is_file())
}

fn installed(root: &Path, start: &str) -> Vec<Game> {
    let played = history(root);
    let mut v = vec![];
    for apps in libraries(root).into_iter().map(|l| l.join("steamapps")) {
        for p in files(apps.clone()) {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let all = read(&p);
            let Some(m) = all.get(&["AppState"]) else { continue };
            let (Ok(id), Some(name)) = (u32::try_from(m.num("appid")), m.text("name")) else { continue };
            // Bit 2 is set once it is all there. 228980 is parts that games share.
            if id == 0 || id == 228980 || m.num("StateFlags") & 4 == 0 {
                continue;
            }
            // What runs games is installed beside them, and says so with this file.
            if m.text("installdir").is_some_and(|d| apps.join("common").join(d).join("toolmanifest.vdf").exists()) {
                continue;
            }
            let (last, minutes) = played.get(&id).copied().unwrap_or_default();
            v.push(Game {
                name: name.trim().to_string(),
                from: "Steam",
                start: Start::Steam { id, with: start.into() },
                minutes,
                last: last.max(m.num("LastPlayed")),
                size: m.num("SizeOnDisk").max(0) as u64,
                art: art(root, id),
            });
        }
    }
    v
}

/// Every game Steam has installed for this user.
pub fn games() -> Vec<Game> {
    under(&crate::cmd::home())
}

fn under(home: &Path) -> Vec<Game> {
    let (mut seen, mut v): (Vec<PathBuf>, Vec<Game>) = (vec![], vec![]);
    for (d, start) in HOMES {
        // Most of these are links to one another.
        let Ok(root) = home.join(d).canonicalize() else { continue };
        if seen.contains(&root) || !root.join("steamapps").is_dir() {
            continue;
        }
        for g in installed(&root, start) {
            if !v.iter().any(|o| o.id() == g.id()) {
                v.push(g);
            }
        }
        seen.push(root);
    }
    v
}

/// Steam starts games through a helper: `reaper SteamLaunch AppId=620 -- …`.
fn launched(cmdline: &[u8]) -> Option<u32> {
    let mut a = cmdline.split(|b| *b == 0);
    a.find(|x| *x == b"SteamLaunch")?;
    std::str::from_utf8(a.next()?).ok()?.strip_prefix("AppId=")?.parse().ok()
}

/// The game Steam is running for you now.
pub fn now() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: takes nothing and cannot fail.
    let me = unsafe { libc::getuid() };
    std::fs::read_dir("/proc").ok()?.flatten().filter(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit()).find_map(|e| {
        let id = launched(&std::fs::read(e.path().join("cmdline")).ok()?)?;
        (e.metadata().ok()?.uid() == me).then_some(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_valves_format() {
        let v = Vdf::parse("// a note\n\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\tname \"Say \\\"hi\\\"\\\\\"\n\t\"UserConfig\" { \"language\" \"english\" }\n}\n");
        let a = v.get(&["appstate"]).unwrap();
        assert_eq!((a.num("appid"), a.text("name")), (620, Some("Say \"hi\"\\")));
        assert_eq!(a.get(&["userconfig", "Language"]), Some(&Vdf::Text("english".into())));
        // Broken files give what they can, and never a crash.
        assert_eq!(Vdf::parse("a { b { c d").get(&["a", "b", "c"]), Some(&Vdf::Text("d".into())));
        assert_eq!(Vdf::parse("} } \"x"), Vdf::Map(vec![]));
        Vdf::parse(&"a {".repeat(200_000));
    }

    #[test]
    fn finds_what_is_installed() {
        let h = std::env::temp_dir().join(format!("tui-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        let put = |p: &str, s: &str| {
            let p = h.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        let app = |id: u32, name: &str, flags: u32| format!("\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"{name}\" \"StateFlags\" \"{flags}\" \"installdir\" \"{name}\" \"SizeOnDisk\" \"1000\" \"LastPlayed\" \"5\" }}");
        let root = ".local/share/Steam";
        put(&format!("{root}/steamapps/libraryfolders.vdf"), &format!("\"libraryfolders\" {{ \"0\" {{ \"path\" \"{0}/{root}\" }} \"1\" {{ \"path\" \"{0}/drive\" }} \"2\" {{ \"path\" \"/not/there\" }} }}", h.display()));
        put(&format!("{root}/steamapps/appmanifest_620.acf"), &app(620, "Portal 2", 4));
        put(&format!("{root}/steamapps/appmanifest_7.acf"), &app(7, "Half there", 1026));
        put(&format!("{root}/steamapps/appmanifest_228980.acf"), &app(228980, "Steamworks Common Redistributables", 4));
        put(&format!("{root}/steamapps/appmanifest_9.acf"), &app(9, "Proton 9.0", 4));
        put(&format!("{root}/steamapps/common/Proton 9.0/toolmanifest.vdf"), "");
        put("drive/steamapps/appmanifest_1145360.acf", &app(1145360, "Hades", 6));
        put(&format!("{root}/userdata/42/config/localconfig.vdf"), "\"UserLocalConfigStore\" { \"Software\" { \"valve\" { \"Steam\" { \"Apps\" { \"1145360\" { \"LastPlayed\" \"1700000000\" \"Playtime\" \"754\" } } } } } }");
        put(&format!("{root}/appcache/librarycache/620/ab12/library_600x900.jpg"), "");
        std::fs::create_dir_all(h.join(".steam")).unwrap();
        std::os::unix::fs::symlink(h.join(root), h.join(".steam/steam")).unwrap();
        let mut v = under(&h);
        std::fs::remove_dir_all(&h).unwrap();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        let got: Vec<_> = v.iter().map(|g| (g.name.as_str(), g.id(), g.last, g.minutes, g.art.is_some())).collect();
        assert_eq!(got, [("Hades", Some(1145360), 1700000000, 754, false), ("Portal 2", Some(620), 5, 0, true)]);
    }

    #[test]
    fn knows_a_running_game() {
        assert_eq!(launched(b"/home/me/.local/share/Steam/ubuntu12_32/reaper\0SteamLaunch\0AppId=1145360\0--\0wine\0"), Some(1145360));
        assert_eq!(launched(b"steam\0steam://rungameid/620\0"), None);
        assert_eq!(launched(b""), None);
    }
}
