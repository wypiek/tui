import { Tui, Cells, FONT } from './tui.js';
import { TV } from './tv.js';

const $ = (s) => document.querySelector(s), calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x)), smooth = (x) => { x = clamp(x); return x * x * (3 - 2 * x); };

// ── what is on the disk of the desktop in the page ──
const CODE = `//! A tiny solar system.

use std::f32::consts::TAU;

/// One planet, seen from above.
struct Planet {
    name: &'static str,
    radius: f32,
    year: f32,
}

const PLANETS: [Planet; 3] = [
    Planet { name: "Mercury", radius: 0.39, year: 0.24 },
    Planet { name: "Venus", radius: 0.72, year: 0.62 },
    Planet { name: "Earth", radius: 1.00, year: 1.00 },
];

impl Planet {
    /// Where it is after \`t\` years.
    fn at(&self, t: f32) -> (f32, f32) {
        let a = TAU * t / self.year;
        (self.radius * a.cos(), self.radius * a.sin())
    }
}

fn main() {
    for p in &PLANETS {
        let (x, y) = p.at(0.5);
        println!("{:<8} {x:>6.2} {y:>6.2}", p.name);
    }
}
`;
const files = async () => {
  const pic = await fetch('media/tape.png').then((r) => (r.ok ? r.arrayBuffer() : null)).catch(() => null);
  return {
    home: { visitor: {
      'readme.txt': 'This desktop is running in a web page.\n\nIt is the program you would install, built\nfor the browser. Your files last until you\nclose the tab. The terminal is a small\nstand-in: there are no programs here to run.\n\nThings to try:\n\n  Ctrl+Space   find anything\n  Alt+T        tile the windows\n  Alt+O        see them all\n  Alt+Enter    a terminal; type help\n',
      Documents: { 'todo.md': '# Today\n\n- [x] Turn the television back on\n- [ ] Find out whose tape this is\n- [ ] Buy a new keyboard\n' },
      Projects: { orbit: { 'Cargo.toml': '[package]\nname = "orbit"\nversion = "0.1.0"\nedition = "2024"\n', 'README.md': '# orbit\n\nWhere the planets are, near enough.\n', src: { 'main.rs': CODE } } },
      Pictures: pic ? { 'tape.png': new Uint8Array(pic) } : {},
      '.config': { tui: { 'config.toml': 'splash = false\nscreensaver_after = 0\nwallpaper_fps = 15\n' } }, '.local': { state: { tui: { welcomed: '' } } },
    } }, tmp: {},
  };
};

// ── text that settles into place ──
const NOISE = '#%&$@/\\|=+*<>[]{}';
function settle(el) {
  const s = (el.dataset.text ??= el.textContent), t0 = performance.now();
  el.setAttribute('aria-label', s);
  (function f(now) {
    const k = (now - t0) / 28;
    el.textContent = [...s].map((c, i) => (c === ' ' || k > i + 9 ? c : k < i ? ' ' : NOISE[(Math.random() * NOISE.length) | 0])).join('');
    if (k < s.length + 10) requestAnimationFrame(f); else el.textContent = s;
  })(t0);
}

// ── the tape: its counter, its transport, and noise when it is wound fast ──
let clock = 0, speed = 0, lastY = scrollY, tv, tui;
const mode = $('#mode'), count = $('#count'), strips = [...document.querySelectorAll('[data-static]')].map((el) => ({ el, on: false, y: 0 }));
function deck(dt) {
  const y = scrollY, v = (y - lastY) / Math.max(dt, 0.004); lastY = y;
  speed += (v - speed) * Math.min(1, dt * 10);
  const s = Math.floor(clock + (y / innerHeight) * 60);
  const c = `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
  if (count.textContent !== c) count.textContent = c;
  const m = speed > 1400 ? 'FF ▶▶' : speed < -1400 ? 'REW ◀◀' : 'PLAY ▶';
  if (mode.textContent !== m) mode.textContent = m;
  if (tv && !calm && Math.abs(speed) > 2600) tv.tear = Math.min(0.8, Math.max(tv.tear, (Math.abs(speed) - 2600) / 9000));
}
function noise(now) {
  for (const s of strips) {
    if (!s.on || (now - s.y < 90 && s.y)) continue;
    s.y = now;
    const w = Math.ceil(innerWidth / 7.2), k = clamp(Math.abs(speed) / 4000), rows = [];
    for (let r = 0; r < 4; r++) {
      let l = '';
      for (let x = 0; x < w; x++) {
        // A tracking band drifts along; winding the tape makes all of it break up.
        const b = Math.exp(-60 * (((x / w + now / 9000 + r * 0.02) % 1) - 0.5) ** 2), a = Math.random();
        l += a < b * 0.55 + k * 0.6 ? ' .:-=+*#%@'[(Math.random() * 10) | 0] : a < 0.02 ? '.' : ' ';
      }
      rows.push(l);
    }
    s.el.textContent = rows.join('\n');
  }
}

// ── start ──
const seen = new IntersectionObserver((es) => es.forEach((e) => {
  if (e.target.dataset.static !== undefined) { strips.find((s) => s.el === e.target).on = e.isIntersecting; return; }
  if (e.isIntersecting) { seen.unobserve(e.target); if (!calm) settle(e.target); }
}), { rootMargin: '0px 0px -12% 0px' });
document.querySelectorAll('h2').forEach((h) => seen.observe(h));
strips.forEach((s) => seen.observe(s.el));

install();
let last = performance.now();
const tick = [];
(function frame(now) {
  const dt = Math.min(0.1, (now - last) / 1000); last = now;
  deck(dt); if (!calm) noise(now);
  for (const f of tick) f(now / 1000, dt);
  requestAnimationFrame(frame);
})(last);

try { await stage(); await scenes(); } catch (e) { console.error(e); document.documentElement.classList.add('plain'); }

async function stage() {
  await Promise.all(['15px "TUI Mono"', 'bold 15px "TUI Mono"'].map((f) => document.fonts.load(f)));
  const view = $('#view'), box = $('#live'), desk = $('#desk'), sec = $('#stage'), intro = $('#intro'), skip_ = $('#skip'), bar = $('#deskbar');
  const cells = new Cells(desk, 15);
  tui = await Tui.load(await files());
  let started = false;
  const fit = () => {
    const w = view.clientWidth, h = view.clientHeight, dpr = Math.min(2, devicePixelRatio), b = { x: box.offsetLeft, y: box.offsetTop, w: box.clientWidth, h: box.clientHeight };
    const css = w < 560 ? 11.5 : w < 1000 ? 13 : w > 2200 ? 19 : 15;
    if (cells.size !== css * dpr) cells.setFont(css * dpr);
    const cols = Math.floor((b.w * dpr) / cells.cw), rows = Math.floor((b.h * dpr) / cells.ch);
    desk.style.width = `${b.w}px`; desk.style.height = `${b.h}px`; cells.vw = Math.round(b.w * dpr); cells.vh = Math.round(b.h * dpr); cells.w = 0;
    if (started) tui.resize(cols, rows); else { tui.start(cols, rows); started = true; }
    tv?.resize(w, h, b); force = true;
  };
  let force = true, visible = true, live = false, opened = false;
  const at = (e) => { const r = desk.getBoundingClientRect(), d = desk.width / r.width; return [Math.floor(((e.clientX - r.left) * d) / cells.cw), Math.floor(((e.clientY - r.top) * d) / cells.ch)]; };
  fit(); tui.attach(desk, at);
  if (tui.turn() || true) cells.draw(tui.cells(), tui.w, tui.h);
  tv = await TV.load($('#tv'), desk, FONT); fit();
  new ResizeObserver(fit).observe(view);
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; }).observe(sec);

  addEventListener('pointermove', (e) => { if (e.pointerType === 'mouse') { tv.hold = true; tv.want.set((e.clientX / innerWidth) * 2 - 1, 1 - (e.clientY / innerHeight) * 2); } }, { passive: true });
  document.addEventListener('pointerleave', () => { tv.hold = false; });
  // Leaving the desktop with the pointer hands the wheel back to the page.
  desk.addEventListener('pointerleave', (e) => { if (!document.fullscreenElement && e.pointerType === 'mouse' && !e.buttons) desk.blur(); });
  let esc = 0;
  desk.addEventListener('keydown', (e) => { if (e.key === 'Escape') { if (performance.now() - esc < 400) desk.blur(); esc = performance.now(); } }, true);
  document.querySelectorAll('[data-ctl]').forEach((b) => b.addEventListener('click', () => { tui.ctl(b.dataset.ctl); desk.focus({ preventScroll: true }); }));
  $('#full').addEventListener('click', () => { if (document.fullscreenElement) document.exitFullscreen(); else view.requestFullscreen?.().then(() => desk.focus()); });
  if (!view.requestFullscreen) $('#full').hidden = true;

  // Phones: a hidden text box brings up the keyboard and passes on what is typed.
  const ghost = $('#ghost'), touch = matchMedia('(pointer: coarse)').matches;
  $('#type').hidden = !touch; $('#type').addEventListener('click', () => ghost.focus({ preventScroll: true }));
  ghost.addEventListener('beforeinput', (e) => {
    if (e.isComposing) return;
    e.preventDefault();
    if (e.inputType === 'deleteContentBackward') tui.key(0x110002); else if (e.inputType === 'insertLineBreak') tui.key(0x110000); else for (const c of e.data ?? '') tui.key(c);
  });
  ghost.addEventListener('compositionend', (e) => { for (const c of e.data) tui.key(c); ghost.value = ''; });

  // The way in, by itself: dark, torch, towards the set, through the glass.
  const HOLD = 2.4, FLY = 3.9, BURST = 1.1;
  let t = calm || location.hash.length > 1 || scrollY > innerHeight / 2 ? 99 : 0, slow = 0, skip = 0;
  skip_.addEventListener('click', () => { t = Math.max(t, HOLD + FLY); });
  $('#again').addEventListener('click', () => { t = 0; tv.lit = 0; clock = 0; $('#tv').style.display = ''; });
  tick.push((now, dt) => {
    const full = !!document.fullscreenElement;
    if (!visible && !full) return;
    // A slow first frame should not eat the opening.
    t += Math.min(dt, 0.05); if (t < 9) clock = t;
    const u = clamp((t - HOLD) / FLY), p = u ** 1.45, b = full ? 1 : clamp((t - HOLD - FLY) / BURST), gone = b >= 1;
    intro.style.opacity = smooth((t - 0.5) / 0.6) * (1 - smooth((u - 0.12) / 0.25)); intro.style.visibility = u > 0.4 ? 'hidden' : ''; skip_.hidden = u >= 1;
    if (b > 0 !== live) {
      live = b > 0; box.classList.toggle('on', live); bar.classList.toggle('on', live); desk.tabIndex = live ? 0 : -1; if (!live) desk.blur();
      if (live && !opened) { opened = true; if (tui.w > 100) tui.ctl('monitor'); setTimeout(() => tui.ctl('edit', '/home/visitor/readme.txt'), 350); }
    }
    if (tui.ended) { tui.start(tui.w, tui.h); force = true; }
    if (tui.turn() || force) { force = false; const c = tui.palette(); cells.draw(tui.cells(), tui.w, tui.h, tui.x.cursor(), c[3]); tv.tint = [c[11] & 255, (c[11] >> 8) & 255, (c[11] >> 16) & 255].map((v) => 0.25 + v / 255); }
    if (gone) { $('#tv').style.display = 'none'; return; }
    // Weak machines get fewer frames rather than a slow page.
    if (skip-- > 0) return;
    const a = performance.now(); if (u >= 1 && b < 0.12) tv.tear = 0.7;
    tv.render(p, now, dt, b); slow += (performance.now() - a - slow) * 0.1; skip = slow > 24 ? 2 : slow > 14 ? 1 : 0;
  });
}

async function scenes() {
  const cv = $('#scene'), box = cv.parentElement, cells = new Cells(cv, 14), names = ['vista', 'aquarium', 'city', 'ocean', 'aurora', 'warp', 'matrix', 'donut', 'ember', 'life', 'plain'], themes = ['dusk', 'tokyo-night', 'catppuccin', 'nord', 'gruvbox', 'rose-pine', 'forest', 'phosphor', 'amber', 'paper'];
  let name = 'aquarium', theme = 'tokyo-night', on = false, next = 0, w = 0, h = 0;
  const fit = () => {
    const dpr = Math.min(2, devicePixelRatio); cells.setFont((innerWidth < 560 ? 10 : innerWidth > 2200 ? 18 : 14) * dpr);
    w = Math.ceil((box.clientWidth * dpr) / cells.cw); h = Math.ceil((box.clientHeight * dpr) / cells.ch); cv.style.width = `${(w * cells.cw) / dpr}px`; next = 0;
  };
  const pick = (box, list, get, set) => {
    const bs = list.map((n) => { const b = document.createElement('button'); b.textContent = n; b.onclick = () => { set(n); mark(); next = 0; }; box.append(b); return b; });
    const mark = () => bs.forEach((b) => b.setAttribute('aria-pressed', b.textContent === get())); mark();
  };
  pick($('#pick-scene'), names, () => name, (n) => (name = n)); pick($('#pick-theme'), themes, () => theme, (n) => (theme = n));
  fit(); new ResizeObserver(fit).observe(box);
  new IntersectionObserver(([e]) => { on = e.isIntersecting; }, { rootMargin: '100px' }).observe(box);
  tick.push((now) => {
    if (!on || now < next || (calm && next)) return;
    next = now + 1 / 24;
    const b = box.getBoundingClientRect(), pan = calm ? 0 : (b.top + b.height / 2 - innerHeight / 2) / innerHeight;
    cells.draw(tui.scene(theme, name, w, h, now + 20, pan), w, h);
  });
}

function install() {
  const here = location.protocol === 'https:' && !/usercontent|localhost/.test(location.hostname), url = here ? new URL('install.sh', location.href.split(/[?#]/)[0]).href : 'https://raw.githubusercontent.com/wypiek/tui/HEAD/site/install.sh';
  const cmd = $('#cmd'), set = () => { const o = document.querySelector('[name=opt]:checked').value; cmd.textContent = `curl -fsSL ${url} | sh${o ? ` -s -- ${o}` : ''}`; };
  document.querySelectorAll('[name=opt]').forEach((i) => i.addEventListener('change', set)); set();
  const b = $('#copy');
  b.addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(cmd.textContent); b.textContent = 'Copied'; }
    catch { getSelection().selectAllChildren(cmd); b.textContent = 'Press Ctrl+C'; }
    setTimeout(() => (b.textContent = 'Copy'), 1800);
  });
  if (matchMedia('(pointer: coarse) and (max-width: 900px)').matches) {
    const s = $('#share'), link = location.href.split('#')[0]; $('#away').hidden = false;
    s.addEventListener('click', async () => {
      if (navigator.share) return navigator.share({ title: document.title, url: link }).catch(() => {});
      try { await navigator.clipboard.writeText(link); s.textContent = 'Link copied'; } catch { location.href = `mailto:?subject=${encodeURIComponent(document.title)}&body=${encodeURIComponent(link)}`; }
    });
  }
  document.querySelector('details').addEventListener('toggle', async (e) => {
    const s = $('#script'); if (!e.target.open || s.dataset.ok) return;
    try { const r = await fetch('install.sh'); if (r.ok) { s.textContent = await r.text(); s.dataset.ok = 1; } } catch { /* the link stays */ }
  });
}
