// The desktop in the page: loads tui.wasm, gives it an in-memory disk, draws its cells
// with WebGL and passes on keys and the pointer.
import { WASI, File, Directory, PreopenDirectory, OpenFile, ConsoleStdout } from './vendor/wasi.js';

const enc = new TextEncoder();
export const FONT = '"TUI Mono", "JetBrains Mono", ui-monospace, monospace';

// ── cells on a canvas ─────────────────────────────────────────────────────

const VERT = `#version 300 es
void main() { vec2 p = vec2(gl_VertexID << 1 & 2, gl_VertexID & 2); gl_Position = vec4(p * 2.0 - 1.0, 0, 1); }`;
const FRAG = `#version 300 es
precision highp float; precision highp int; precision highp usampler2D;
uniform usampler2D cells; uniform sampler2D atlas; uniform ivec2 grid, cell; uniform ivec4 cur; uniform float height; uniform vec3 curCol;
out vec4 o;
vec3 rgb(uint c) { return vec3(c & 255u, c >> 8 & 255u, c >> 16 & 255u) / 255.0; }
void main() {
  ivec2 p = ivec2(gl_FragCoord.x, height - gl_FragCoord.y), c = p / cell, q = p - c * cell;
  if (c.x >= grid.x || c.y >= grid.y) { c = min(c, grid - 1); o = vec4(rgb(texelFetch(cells, c, 0).b), 1); return; }
  uvec4 v = texelFetch(cells, c, 0);
  uint at = v.g >> 24;
  vec3 fg = rgb(v.g), bg = rgb(v.b);
  if ((at & 16u) != 0u) { vec3 t = fg; fg = bg; bg = t; }
  float a = texelFetch(atlas, ivec2(int(v.r % 64u), int(v.r / 64u)) * cell + q, 0).r;
  if ((at & 8u) != 0u && q.y == cell.y - 2) a = 1.0;
  if ((at & 32u) != 0u && q.y == cell.y / 2) a = 1.0;
  if (cur.x == c.x && cur.y == c.y && (cur.z == 0 || cur.z == 1 && q.x < 2 || cur.z == 2 && q.y >= cell.y - 2)) { if (cur.z == 0) fg = bg; else a = 0.0; bg = curCol; }
  o = vec4(mix(bg, fg, a), 1);
}`;

export class Cells {
  constructor(canvas, size = 15) {
    this.canvas = canvas;
    const gl = (this.gl = canvas.getContext('webgl2', { alpha: false, antialias: false, preserveDrawingBuffer: true }));
    if (!gl) throw new Error('This needs WebGL 2');
    const p = gl.createProgram();
    for (const [t, s] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]]) {
      const sh = gl.createShader(t);
      gl.shaderSource(sh, s); gl.compileShader(sh); gl.attachShader(p, sh);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
    gl.useProgram(p);
    this.u = Object.fromEntries(['cells', 'atlas', 'grid', 'cell', 'cur', 'height', 'curCol'].map((n) => [n, gl.getUniformLocation(p, n)]));
    gl.uniform1i(this.u.cells, 0); gl.uniform1i(this.u.atlas, 1);
    this.tex = [0, 1].map((i) => {
      const t = gl.createTexture();
      gl.activeTexture(gl.TEXTURE0 + i); gl.bindTexture(gl.TEXTURE_2D, t);
      for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST);
      for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
      return t;
    });
    this.setFont(size);
  }

  /** `size` is the letter size in canvas pixels; the cell follows from it. */
  setFont(size) {
    this.size = size;
    this.cw = Math.max(4, Math.round(size * 0.6));
    this.ch = Math.round(size * 1.3);
    this.slots = new Map();
    const a = (this.pad = new OffscreenCanvas(this.cw * 64, this.ch * 32));
    this.ctx = a.getContext('2d', { willReadFrequently: true });
    this.ctx.fillStyle = '#fff';
    this.stale = true;
  }

  glyph(ch, bold) {
    const key = ch * 4 + bold;
    let i = this.slots.get(key);
    if (i !== undefined) return i;
    i = this.slots.size;
    if (i >= 2048) { this.slots.clear(); this.ctx.clearRect(0, 0, this.pad.width, this.pad.height); i = 0; }
    this.slots.set(key, i);
    this.stale = true;
    const { ctx, cw, ch: h } = this, x = (i % 64) * cw, y = (i >> 6) * h;
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, cw, h); ctx.clip();
    const R = (a, b, c, d) => ctx.fillRect(x + a, y + b, c, d);
    if (ch >= 0x2580 && ch <= 0x259f) {
      // Blocks are drawn, not typed, so that they meet without seams.
      const n = ch - 0x2580, W = cw / 2, H = h / 2;
      if (n === 0) R(0, 0, cw, H);
      else if (n <= 8) R(0, Math.round(h - (h * n) / 8), cw, h);
      else if (n <= 15) R(0, 0, Math.round((cw * (16 - n)) / 8), h);
      else if (n === 16) R(W, 0, W, h);
      else if (n <= 19) { ctx.globalAlpha = (n - 16) / 4; R(0, 0, cw, h); }
      else if (n === 20) R(0, 0, cw, h / 8);
      else if (n === 21) R(cw - cw / 8, 0, cw / 8, h);
      else { const q = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][n - 22]; if (q & 1) R(0, 0, W, H); if (q & 2) R(W, 0, W, H); if (q & 4) R(0, H, W, H); if (q & 8) R(W, H, W, H); }
    } else {
      ctx.font = `${bold & 1 ? 'bold ' : ''}${this.size}px ${FONT}`;
      ctx.textBaseline = 'alphabetic';
      const s = String.fromCodePoint(ch), box = ch >= 0x2500 && ch < 0x2580, w = ctx.measureText(s).width || cw;
      // Lines reach the edges of the cell whatever the rounding did.
      const sx = box ? cw / (this.size * 0.6) : Math.min(1, cw / w), sy = box ? h / (this.size * 1.32) : 1;
      ctx.translate(x, y + h * 0.773); ctx.scale(sx, sy); ctx.fillText(s, box ? 0 : (cw / sx - w) / 2, 0);
    }
    ctx.restore();
    return i;
  }

  resize(w, h) {
    this.w = w; this.h = h;
    this.data = new Uint32Array(w * h * 4);
    this.canvas.width = this.vw ?? w * this.cw;
    this.canvas.height = this.vh ?? h * this.ch;
  }

  /** `src` holds three numbers per cell: character, foreground and attributes, background. */
  draw(src, w, h, cursor = -1, ink = 0xffffff) {
    const { gl, u } = this;
    if (w !== this.w || h !== this.h) this.resize(w, h);
    const d = this.data;
    for (let i = 0, j = 0; j < d.length; i += 3, j += 4) {
      const c = src[i];
      d[j] = this.glyph(c < 32 ? 32 : c, (src[i + 1] >>> 24) & 1);
      d[j + 1] = src[i + 1];
      d[j + 2] = src[i + 2];
    }
    gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, this.tex[0]);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32UI, w, h, 0, gl.RGBA_INTEGER, gl.UNSIGNED_INT, d);
    if (this.stale) {
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, this.tex[1]);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.pad);
      this.stale = false;
    }
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.uniform2i(u.grid, w, h); gl.uniform2i(u.cell, this.cw, this.ch); gl.uniform1f(u.height, this.canvas.height);
    if (cursor < 0) gl.uniform4i(u.cur, -1, -1, 0, 0);
    else gl.uniform4i(u.cur, cursor & 4095, (cursor >> 12) & 4095, cursor >> 24, 0);
    gl.uniform3f(u.curCol, (ink & 255) / 255, ((ink >> 8) & 255) / 255, ((ink >> 16) & 255) / 255);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}

// ── the desktop ───────────────────────────────────────────────────────────

let module; // compiled once, however many desktops there are

// The library puts the three times at the wrong offsets, over the end of the size.
const born = BigInt(Date.now()) * 1000000n;
function writeStat(v, p) {
  v.setBigUint64(p, 1n, true); v.setBigUint64(p + 8, this.ino ?? 0n, true); v.setUint8(p + 16, this.filetype); v.setBigUint64(p + 24, 1n, true); v.setBigUint64(p + 32, this.size, true);
  for (const o of [40, 48, 56]) v.setBigUint64(p + o, born, true);
}

function disk(files) {
  const stamp = (n) => { const s = n.stat.bind(n); n.stat = () => { const r = s(); r.write_bytes = writeStat; return r; }; return n; };
  const dir = (o) => stamp(new Directory(new Map(Object.entries(o).map(([k, v]) => [k, typeof v === 'string' ? stamp(new File(enc.encode(v))) : v instanceof Uint8Array ? stamp(new File(v)) : dir(v)]))));
  return dir(files);
}

const KEYS = ['Enter', 'Escape', 'Backspace', 'Tab', 'BackTab', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown', 'Delete'];

export class Tui {
  /** `files` is the disk; folders are objects, files are strings or bytes. */
  static async load(files, onProgress) {
    if (!module) {
      const r = await fetch(new URL('./tui.wasm', import.meta.url));
      if (!r.ok) throw new Error(`tui.wasm: ${r.status}`);
      const parts = [], rd = r.body.getReader();
      for (let n = 0; ; ) { const { done, value } = await rd.read(); if (done) break; parts.push(value); onProgress?.((n += value.length)); }
      module = await WebAssembly.compile(await new Blob(parts).arrayBuffer());
    }
    const t = new Tui(), root = disk(files);
    const say = ConsoleStdout.lineBuffered((l) => console.log('[tui]', l));
    const wasi = new WASI([], ['HOME=/home/visitor', 'TERM=xterm-256color', 'PATH='], [new OpenFile(new File([])), say, say, new PreopenDirectory('/', root.contents)], { debug: false });
    // Local time: the clock is shifted, since the desktop has no time zone files.
    const im = { ...wasi.wasiImport }, now = im.clock_time_get, off = BigInt(new Date().getTimezoneOffset()) * 60000000000n;
    im.clock_time_get = (id, p, ptr) => {
      const r = now(id, p, ptr);
      if (id === 0) { const v = new DataView(t.x.memory.buffer); v.setBigUint64(ptr, v.getBigUint64(ptr, true) - off, true); }
      return r;
    };
    const inst = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: im });
    t.x = inst.exports;
    wasi.initialize(inst);
    return t;
  }

  #put(s) {
    const b = enc.encode(s), p = this.x.text_buf(b.length);
    new Uint8Array(this.x.memory.buffer, p, b.length).set(b);
  }
  start(w, h) { this.w = w; this.h = h; this.x.start(w, h); }
  resize(w, h) { if (w !== this.w || h !== this.h) { this.w = w; this.h = h; this.x.resize(w, h); } }
  /** Returns true when there is a new picture. */
  turn() { const n = this.x.turn(), c = n !== this.n; this.n = n; return c; }
  get ended() { return !!this.x.ended(); }
  cells() { return new Uint32Array(this.x.memory.buffer, this.x.cells(), this.w * this.h * 3); }
  palette() { return [...new Uint32Array(this.x.memory.buffer, this.x.palette(), 12)]; }
  ctl(...words) { this.#put(words.join('\x1f')); return !!this.x.ctl(); }
  paste(s) { this.#put(s); this.x.paste(); }
  key(code, mods = 0) { this.x.key(typeof code === 'string' ? code.codePointAt(0) : code, mods); }
  scene(theme, name, w, h, t, pan = 0) {
    this.#put(`${theme} ${name}`);
    const p = this.x.scene(w, h, t, pan);
    return new Uint32Array(this.x.memory.buffer, p, w * h * 3);
  }

  /** Take keys and the pointer from `el`. `at` turns a pointer event into a cell. */
  attach(el, at) {
    const mods = (e) => e.shiftKey | (e.ctrlKey << 1) | (e.altKey << 2);
    let down = -1, last = '', acc = 0;
    el.addEventListener('keydown', (e) => {
      if (e.metaKey || e.isComposing) return;
      let c = -1;
      const k = e.key === 'Tab' && e.shiftKey ? 'BackTab' : e.key, i = KEYS.indexOf(k);
      if (i >= 0) c = 0x110000 + i;
      else if (/^F\d+$/.test(k)) { if (k === 'F5' || k === 'F12') return; c = 0x120000 + +k.slice(1); }
      else if ([...k].length === 1) {
        // The browser keeps these to itself.
        if (e.ctrlKey && !e.altKey && /^[rtwn]$/i.test(k)) return;
        if (e.ctrlKey && k.toLowerCase() === 'v') return;
        // With Alt, some layouts type a symbol; the desktop wants the key.
        c = (e.altKey && /^Key[A-Z]$/.test(e.code) ? e.code[3].toLowerCase() : e.altKey && /^Digit\d$/.test(e.code) ? e.code[5] : k).codePointAt(0);
      }
      if (c < 0) return;
      e.preventDefault(); e.stopPropagation();
      this.x.key(c, mods(e));
    });
    el.addEventListener('paste', (e) => { e.preventDefault(); this.paste(e.clipboardData.getData('text')); });
    const send = (kind, e, b = 0) => {
      const [x, y] = at(e);
      if ((kind === 0 || kind === 3) && last === `${x},${y},${kind}`) return;
      last = `${x},${y},${kind}`;
      this.x.mouse(kind, b, Math.max(0, Math.min(this.w - 1, x)), Math.max(0, Math.min(this.h - 1, y)), mods(e));
    };
    let tap = null;
    el.addEventListener('pointerdown', (e) => { if (e.pointerType === 'touch') { tap = e; return; } el.focus({ preventScroll: true }); el.setPointerCapture(e.pointerId); down = e.button; send(1, e, e.button); });
    el.addEventListener('pointermove', (e) => {
      if (tap && down < 0) { if (Math.abs(e.clientX - tap.clientX) < 10) return; down = 0; send(1, tap); }
      send(down >= 0 ? 3 : 0, e, Math.max(0, down));
    });
    for (const n of ['pointerup', 'pointercancel']) el.addEventListener(n, (e) => {
      if (tap && down < 0 && n === 'pointerup') { send(0, tap); send(1, tap); down = 0; }
      if (down >= 0) send(2, e, down);
      down = -1; tap = null;
    });
    el.addEventListener('contextmenu', (e) => e.preventDefault());
    el.addEventListener('wheel', (e) => {
      if (document.activeElement !== el) return; // let the page scroll until it is in use
      e.preventDefault();
      acc += e.deltaMode ? e.deltaY * 30 : e.deltaY;
      for (; Math.abs(acc) >= 40; acc -= Math.sign(acc) * 40) send(acc > 0 ? 5 : 4, e);
    }, { passive: false });
  }
}
