//! System numbers for the page. There is no machine to measure, so these are made up:
//! smooth noise in believable ranges.

use crate::gfx::noise;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const HISTORY: usize = 240;

@TYPES@
#[derive(Clone)]
pub struct Sys {
    pub stats: Arc<Mutex<Stats>>,
    pub want_procs: Arc<AtomicBool>,
    pub refresh: Arc<AtomicBool>,
}

static VOLUME: Mutex<(u32, bool)> = Mutex::new((60, false));
static LIGHT: Mutex<u32> = Mutex::new(80);

fn step(cur: u32, spec: &str) -> Option<u32> {
    let n: i32 = spec.trim_start_matches('+').trim_end_matches('%').parse().ok()?;
    Some(if spec.starts_with(['+', '-']) { cur as i32 + n } else { n }.clamp(0, 100) as u32)
}

pub fn set_volume(spec: &str) -> bool {
    let mut v = VOLUME.lock().unwrap();
    if spec == "mute" {
        v.1 = !v.1;
        return true;
    }
    match step(v.0, spec) {
        Some(n) => {
            *v = (n, false);
            true
        }
        None => false,
    }
}

pub fn set_brightness(spec: &str) -> Option<u32> {
    let mut v = LIGHT.lock().unwrap();
    *v = step(*v, spec)?.max(1);
    Some(*v)
}

fn push(h: &mut VecDeque<f32>, v: f32) {
    h.push_back(v);
    while h.len() > HISTORY {
        h.pop_front();
    }
}

impl Sys {
    pub fn start(_wake: impl Fn() + Send + 'static) -> Sys {
        let s = Sys { stats: Default::default(), want_procs: Default::default(), refresh: Default::default() };
        // Start with a history, so the graphs are not empty.
        for i in 0..HISTORY as u64 {
            s.sample(i);
        }
        s
    }

    /// Called by the page every second and a half.
    pub fn sample(&self, n: u64) {
        let t = n as f32;
        let wave = |k: f32, seed: f32| noise(t * k + seed, seed);
        const G: u64 = 1 << 30;
        let mut s = self.stats.lock().unwrap();
        s.samples = n + 1;
        s.cores = (0..8).map(|i| (wave(0.21, i as f32 * 7.3) * 0.5 + wave(0.05, i as f32 * 3.1) * 0.35 - 0.12).clamp(0.01, 1.0)).collect();
        s.cpu = s.cores.iter().sum::<f32>() / 8.0;
        let c = s.cpu;
        push(&mut s.cpu_hist, c);
        s.mem_total = 16 * G;
        s.mem_used = 5 * G + (wave(0.03, 9.0) * 1.6 * G as f32) as u64;
        s.swap_total = 4 * G;
        s.swap_used = G / 9;
        let m = s.mem_used as f32 / s.mem_total as f32;
        push(&mut s.mem_hist, m);
        s.rx = (wave(0.3, 40.0).powi(4) * 4.0e6) as f64;
        s.tx = (wave(0.3, 60.0).powi(4) * 6.0e5) as f64;
        let (rx, tx) = (s.rx as f32, s.tx as f32);
        push(&mut s.rx_hist, rx);
        push(&mut s.tx_hist, tx);
        s.load = [c * 5.0, c * 4.2, c * 3.6];
        s.uptime = 1500 + n * 3 / 2;
        s.temp = Some(44.0 + c * 30.0);
        s.battery = Some((87, true));
        s.net = Some("browser".into());
        s.volume = Some(*VOLUME.lock().unwrap());
        s.disks = vec![Disk { mount: "/".into(), total: 512 * G, free: 301 * G }];
        if self.want_procs.load(Ordering::Relaxed) || s.procs.is_empty() {
            let list = [("tui", 0.9), ("sh", 0.05), ("systemd", 0.1), ("pipewire", 0.3), ("dbus-daemon", 0.05), ("NetworkManager", 0.08), ("wasm", 1.8), ("sshd", 0.02), ("wireplumber", 0.1), ("cron", 0.01)];
            s.procs = list
                .iter()
                .enumerate()
                .map(|(i, (name, w))| Proc {
                    pid: [812, 901, 1, 655, 402, 511, 1024, 730, 660, 388][i],
                    user: if [2, 5, 7, 9].contains(&i) { "root" } else { "visitor" }.into(),
                    name: name.to_string(),
                    cmd: format!("/usr/bin/{name}"),
                    cpu: noise(t * 0.4, i as f32 * 5.0) * w * 9.0,
                    mem: ((noise(i as f32 * 9.7, 2.0) * 90.0 + 4.0) as u64) << 20,
                    state: if i == 0 { 'R' } else { 'S' },
                })
                .collect();
        }
    }
}

@HUMAN@
