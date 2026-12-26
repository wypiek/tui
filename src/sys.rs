//! System state read straight from /proc and /sys, plus volume and brightness.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const HISTORY: usize = 240;

#[derive(Clone, Debug, Default)]
pub struct Proc {
    pub pid: i32,
    pub user: String,
    pub name: String,
    pub cmd: String,
    pub cpu: f32,
    pub mem: u64,
    pub state: char,
}

#[derive(Clone, Debug, Default)]
pub struct Disk {
    pub mount: String,
    pub total: u64,
    /// Available to ordinary users, which is less than what is unused.
    pub free: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    /// Counts samples, so a viewer can tell when there is something new.
    pub samples: u64,
    /// 0..=1
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_hist: VecDeque<f32>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub mem_hist: VecDeque<f32>,
    /// Bytes per second.
    pub rx: f64,
    pub tx: f64,
    pub rx_hist: VecDeque<f32>,
    pub tx_hist: VecDeque<f32>,
    pub load: [f32; 3],
    pub uptime: u64,
    pub temp: Option<f32>,
    /// Percent, charging.
    pub battery: Option<(u8, bool)>,
    /// Default-route interface, with the SSID on Wi-Fi.
    pub net: Option<String>,
    pub volume: Option<(u32, bool)>,
    pub procs: Vec<Proc>,
    pub disks: Vec<Disk>,
}

#[derive(Clone)]
pub struct Sys {
    pub stats: Arc<Mutex<Stats>>,
    /// Set while something displays the process list.
    pub want_procs: Arc<AtomicBool>,
    pub refresh: Arc<AtomicBool>,
}

fn read(p: &str) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

fn push(h: &mut VecDeque<f32>, v: f32) {
    h.push_back(v);
    while h.len() > HISTORY {
        h.pop_front();
    }
}

/// (busy, total) jiffies for the aggregate line and each core.
fn cpu_times(s: &str) -> Vec<(u64, u64)> {
    s.lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|l| {
            let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            let total: u64 = v.iter().take(8).sum();
            let idle = v.get(3).unwrap_or(&0) + v.get(4).unwrap_or(&0);
            (total.saturating_sub(idle), total)
        })
        .collect()
}

fn net_bytes(s: &str) -> (u64, u64) {
    let mut r = (0, 0);
    for l in s.lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        if name.trim() == "lo" {
            continue;
        }
        let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        r.0 += v.first().unwrap_or(&0);
        r.1 += v.get(8).unwrap_or(&0);
    }
    r
}

/// Parse `/proc/<pid>/stat`, whose second field may itself contain spaces and parens.
fn parse_stat(s: &str) -> Option<(String, char, u64, u64)> {
    let (a, b) = (s.find('(')?, s.rfind(')')?);
    let name = s.get(a + 1..b)?.to_string();
    let f: Vec<&str> = s.get(b + 1..)?.split_whitespace().collect();
    let ticks = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    let rss = f.get(21)?.parse::<i64>().ok()?.max(0) as u64;
    Some((name, f.first()?.chars().next()?, ticks, rss))
}

fn users() -> HashMap<u32, String> {
    read("/etc/passwd")
        .lines()
        .filter_map(|l| {
            let mut f = l.split(':');
            Some((f.nth(1).and(f.next())?.parse().ok()?, l.split(':').next()?.to_string()))
        })
        .collect()
}

fn processes(prev: &mut HashMap<i32, u64>, dt: f64, users: &HashMap<u32, String>) -> Vec<Proc> {
    use std::os::unix::fs::MetadataExt;
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as u64;
    let mut now = HashMap::new();
    let mut out = vec![];
    for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue };
        let Some((name, state, ticks, rss)) = parse_stat(&read(&format!("/proc/{pid}/stat"))) else { continue };
        let cpu = prev.get(&pid).map(|p| ticks.saturating_sub(*p) as f64 / hz / dt * 100.0).unwrap_or(0.0);
        now.insert(pid, ticks);
        let cmd = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let cmd = String::from_utf8_lossy(&cmd).replace('\0', " ").trim().to_string();
        let uid = e.metadata().map(|m| m.uid()).unwrap_or(0);
        out.push(Proc {
            pid,
            user: users.get(&uid).cloned().unwrap_or_else(|| uid.to_string()),
            cmd: if cmd.is_empty() { format!("[{name}]") } else { cmd },
            name,
            cpu: cpu as f32,
            mem: rss * page,
            state,
        });
    }
    *prev = now;
    out
}

fn disks() -> Vec<Disk> {
    let mut seen = std::collections::HashSet::new();
    let mut v = vec![];
    for l in read("/proc/mounts").lines() {
        let f: Vec<&str> = l.split(' ').collect();
        if f.len() < 3 || !f[0].starts_with("/dev/") || f[0].starts_with("/dev/loop") || f[2] == "squashfs" || f.get(3).is_some_and(|o| o.split(',').any(|x| x == "ro")) || !seen.insert(f[0].to_string()) {
            continue;
        }
        let mount = f[1].replace("\\040", " ");
        let Ok(c) = std::ffi::CString::new(mount.clone()) else { continue };
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 && st.f_blocks > 0 {
            let fr = st.f_frsize as u64;
            v.push(Disk { mount, total: st.f_blocks as u64 * fr, free: st.f_bavail as u64 * fr });
        }
    }
    v
}

fn battery() -> Option<(u8, bool)> {
    for e in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let p = e.path();
        let rd = |f: &str| fs::read_to_string(p.join(f)).unwrap_or_default().trim().to_string();
        if rd("type") == "Battery" && rd("scope") != "Device"
            && let Ok(c) = rd("capacity").parse::<u8>() {
                return Some((c.min(100), matches!(rd("status").as_str(), "Charging" | "Full" | "Not charging")));
            }
    }
    None
}

fn temperature() -> Option<f32> {
    let mut best = None;
    for e in fs::read_dir("/sys/class/thermal").ok()?.flatten() {
        let t = fs::read_to_string(e.path().join("type")).unwrap_or_default();
        let v = fs::read_to_string(e.path().join("temp")).ok().and_then(|s| s.trim().parse::<f32>().ok()).map(|v| v / 1000.0);
        if let Some(v) = v.filter(|v| (1.0..130.0).contains(v)) {
            if t.contains("pkg") || t.contains("cpu") {
                return Some(v);
            }
            best = best.or(Some(v));
        }
    }
    best
}

/// Run a helper with a deadline, so a hung daemon cannot stall the sampler.
fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let mut c = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let end = Instant::now() + Duration::from_millis(800);
    loop {
        match c.try_wait() {
            Ok(Some(s)) if s.success() => {
                let mut o = String::new();
                std::io::Read::read_to_string(&mut c.stdout.take()?, &mut o).ok()?;
                return Some(o);
            }
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                return None;
            }
        }
    }
}

fn default_iface() -> Option<String> {
    read("/proc/net/route").lines().skip(1).find_map(|l| {
        let mut f = l.split_whitespace();
        let i = f.next()?;
        (f.next()? == "00000000").then(|| i.to_string())
    })
}

fn network() -> Option<String> {
    let i = default_iface()?;
    if std::path::Path::new(&format!("/sys/class/net/{i}/wireless")).exists()
        && let Some(s) = output("iwgetid", &["-r"]).or_else(|| {
            output("nmcli", &["-t", "-f", "active,ssid", "dev", "wifi", "list", "--rescan", "no"])
                .and_then(|o| o.lines().find_map(|l| l.strip_prefix("yes:").map(String::from)))
        }) {
            let s = s.trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    Some(i)
}

fn first_percent(s: &str) -> Option<u32> {
    let i = s.find('%')?;
    let digits: String = s[..i].chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    digits.chars().rev().collect::<String>().parse().ok()
}

fn volume() -> Option<(u32, bool)> {
    if let Some(o) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        let v: f32 = o.split_whitespace().nth(1)?.parse().ok()?;
        return Some(((v * 100.0).round() as u32, o.contains("MUTED")));
    }
    if let Some(o) = output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]) {
        let m = output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"]).unwrap_or_default();
        return Some((first_percent(&o)?, m.contains("yes")));
    }
    let o = output("amixer", &["get", "Master"])?;
    Some((first_percent(&o)?, o.contains("[off]")))
}

/// Apply `+5`, `-5`, `40` or `mute`. Returns false when no mixer answered.
pub fn set_volume(spec: &str) -> bool {
    let ok = |c: &str, a: &[&str]| output(c, a).is_some();
    if spec == "mute" {
        return ok("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
            || ok("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"])
            || ok("amixer", &["set", "Master", "toggle"]);
    }
    let n = spec.trim_start_matches(['+', '-']).trim_end_matches('%');
    if n.parse::<u32>().is_err() {
        return false;
    }
    let sign = spec.chars().next().filter(|c| "+-".contains(*c)).map(String::from).unwrap_or_default();
    ok("wpctl", &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &format!("{n}%{sign}")])
        || ok("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &format!("{sign}{n}%")])
        || ok("amixer", &["set", "Master", &format!("{n}%{sign}")])
}

/// Change the backlight, returning the new percentage.
pub fn set_brightness(spec: &str) -> Option<u32> {
    let dir = fs::read_dir("/sys/class/backlight").ok()?.flatten().next()?.path();
    let rd = |f: &str| fs::read_to_string(dir.join(f)).ok()?.trim().parse::<i64>().ok();
    let (cur, max) = (rd("brightness")?, rd("max_brightness")?.max(1));
    let n: i64 = spec.trim_start_matches('+').trim_end_matches('%').parse().ok()?;
    let pct = cur * 100 / max;
    let to = if spec.starts_with(['+', '-']) { pct + n } else { n }.clamp(1, 100);
    let raw = (to * max / 100).max(1);
    if fs::write(dir.join("brightness"), raw.to_string()).is_err() {
        output("brightnessctl", &["set", &format!("{to}%")])?;
    }
    Some(to as u32)
}

impl Sys {
    /// Start the sampling thread. `wake` runs after every sample.
    pub fn start(wake: impl Fn() + Send + 'static) -> Sys {
        let s = Sys { stats: Default::default(), want_procs: Default::default(), refresh: Default::default() };
        let me = s.clone();
        std::thread::spawn(move || {
            let users = users();
            let mut cpu_prev = cpu_times(&read("/proc/stat"));
            let mut net_prev = net_bytes(&read("/proc/net/dev"));
            let mut proc_prev = HashMap::new();
            let mut last = Instant::now();
            let mut tick = 0u32;
            std::thread::sleep(Duration::from_millis(200));
            loop {
                let dt = last.elapsed().as_secs_f64().max(0.05);
                last = Instant::now();
                let cpu_now = cpu_times(&read("/proc/stat"));
                let use_: Vec<f32> = cpu_now
                    .iter()
                    .zip(&cpu_prev)
                    .map(|(n, p)| {
                        let t = n.1.saturating_sub(p.1);
                        if t == 0 { 0.0 } else { (n.0.saturating_sub(p.0) as f32 / t as f32).min(1.0) }
                    })
                    .collect();
                cpu_prev = cpu_now;
                let net = net_bytes(&read("/proc/net/dev"));
                let (rx, tx) = (net.0.saturating_sub(net_prev.0) as f64 / dt, net.1.saturating_sub(net_prev.1) as f64 / dt);
                net_prev = net;
                let mi: HashMap<String, u64> = read("/proc/meminfo")
                    .lines()
                    .filter_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        Some((k.to_string(), v.split_whitespace().next()?.parse::<u64>().ok()? * 1024))
                    })
                    .collect();
                let g = |k: &str| *mi.get(k).unwrap_or(&0);
                let load: Vec<f32> = read("/proc/loadavg").split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
                let uptime = read("/proc/uptime").split('.').next().and_then(|s| s.parse().ok()).unwrap_or(0);
                let slow = tick.is_multiple_of(5);
                let refresh = me.refresh.swap(false, Ordering::Relaxed);
                let procs = me.want_procs.load(Ordering::Relaxed).then(|| processes(&mut proc_prev, dt, &users));
                let slow_data = slow.then(|| (disks(), battery(), temperature(), network()));
                let vol = (slow || refresh).then(volume);
                {
                    let mut s = me.stats.lock().unwrap();
                    s.samples += 1;
                    s.cpu = use_.first().copied().unwrap_or(0.0);
                    s.cores = use_.get(1..).unwrap_or(&[]).to_vec();
                    let c = s.cpu;
                    push(&mut s.cpu_hist, c);
                    s.mem_total = g("MemTotal");
                    s.mem_used = s.mem_total.saturating_sub(g("MemAvailable"));
                    s.swap_total = g("SwapTotal");
                    s.swap_used = s.swap_total.saturating_sub(g("SwapFree"));
                    let m = s.mem_used as f32 / s.mem_total.max(1) as f32;
                    push(&mut s.mem_hist, m);
                    (s.rx, s.tx) = (rx, tx);
                    push(&mut s.rx_hist, rx as f32);
                    push(&mut s.tx_hist, tx as f32);
                    if load.len() == 3 {
                        s.load = [load[0], load[1], load[2]];
                    }
                    s.uptime = uptime;
                    if let Some(p) = procs {
                        s.procs = p;
                    }
                    if let Some((d, b, t, n)) = slow_data {
                        (s.disks, s.battery, s.temp, s.net) = (d, b, t, n);
                    }
                    if let Some(v) = vol {
                        s.volume = v;
                    }
                }
                wake();
                tick += 1;
                for _ in 0..15 {
                    std::thread::sleep(Duration::from_millis(100));
                    if me.refresh.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
        });
        s
    }
}

pub fn human(n: u64) -> String {
    const U: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1000.0 && i < 5 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n}B")
    } else if v < 10.0 {
        format!("{v:.1}{}", U[i])
    } else {
        format!("{v:.0}{}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_names_with_parens() {
        let s = "42 (a (b) c) S 1 42 42 0 -1 4194560 100 0 0 0 7 3 0 0 20 0 1 0 100 1000 250 18446744073709551615";
        assert_eq!(parse_stat(s), Some(("a (b) c".into(), 'S', 10, 250)));
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(12), "12B");
        assert_eq!(human(1536), "1.5K");
        assert_eq!(human(16 << 30), "16G");
        assert_eq!(human(1000 * 1024), "1.0M");
    }

    #[test]
    fn percent_scan() {
        assert_eq!(first_percent("Volume: front-left: 26214 /  40% / -23 dB"), Some(40));
        assert_eq!(first_percent("Mono: Playback 52 [60%] [on]"), Some(60));
    }
}
