// The broken television, drawn in characters. The scene is an ordinary three.js scene,
// rendered small: 2 x 3 samples for every character cell. For each cell a shader then
// picks the character whose ink is spread most like those six samples.
import {
  WebGLRenderer, Scene, PerspectiveCamera, BufferGeometry, BufferAttribute, Mesh, MeshStandardMaterial, ShaderMaterial, RawShaderMaterial,
  SpotLight, PointLight, HemisphereLight, Vector2, Vector3, Quaternion, WebGLRenderTarget, HalfFloatType, NearestFilter, FloatType, DataTexture,
  RGBAFormat, CanvasTexture, TextureLoader, SRGBColorSpace, PlaneGeometry, Fog, GLSL3, PCFSoftShadowMap, LinearFilter,
} from './vendor/three.js';

const INK = ' .\'`,-_:;"~^!|/\\()<>[]{}+=*?rcvxzsLTJYiljtfCI17uneoaqdpbSZXUOQ0D8G69$&%#MWB@';

/** Six numbers per character: how much ink lies in each of the 2 x 3 parts of its cell. */
function shapes(font, w = 24, h = 48) {
  const c = new OffscreenCanvas(w, h), x = c.getContext('2d', { willReadFrequently: true }), out = new Float32Array(128 * 2 * 4);
  x.font = `${w / 0.6}px ${font}`; x.fillStyle = '#fff';
  let max = 0;
  [...INK].forEach((ch, i) => {
    x.clearRect(0, 0, w, h); x.fillText(ch, 0, h * 0.75);
    const d = x.getImageData(0, 0, w, h).data;
    for (let s = 0; s < 6; s++) {
      let sum = 0;
      const cx = (s % 2 + 0.5) * w / 2, cy = ((s >> 1) + 0.5) * h / 3;
      for (let py = Math.max(0, cy - 10) | 0; py < Math.min(h, cy + 10); py++) for (let px = Math.max(0, cx - 8) | 0; px < Math.min(w, cx + 8); px++) sum += d[(py * w + px) * 4 + 3];
      out[i * 8 + s] = sum; max = Math.max(max, sum);
    }
  });
  return out.map((v) => v / max);
}

function atlas(font, cw, ch) {
  const c = document.createElement('canvas'); c.width = cw * INK.length; c.height = ch;
  const x = c.getContext('2d'); x.fillStyle = '#fff'; x.font = `bold ${cw / 0.6}px ${font}`;
  [...INK].forEach((g, i) => x.fillText(g, i * cw, ch * 0.76));
  const t = new CanvasTexture(c); t.minFilter = t.magFilter = NearestFilter; t.generateMipmaps = false; t.flipY = false;
  return t;
}

const FULL = 'in vec3 position; void main() { gl_Position = vec4(position.xy, 0.0, 1.0); }';
const PICK = `precision highp float;
uniform sampler2D src, shapes; uniform float gain, seed, tear; uniform vec2 grid; out vec4 o;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233)) + seed) * 43758.5453); }
vec3 tone(vec3 c) { c *= gain; return pow(c / (1.0 + c * 0.55), vec3(1.0 / 2.2)); }
void main() {
  ivec2 c = ivec2(gl_FragCoord.xy);
  // A bad tape: rows slip sideways when the page is wound fast.
  float row = hash(vec2(float(c.y / 2), 3.0));
  int dx = int((row - 0.5) * tear * 60.0 * step(0.55, hash(vec2(float(c.y / 5), 9.0))));
  float s[6]; vec3 sum = vec3(0), top = vec3(0); float hi = 0.0;
  ivec2 size = textureSize(src, 0);
  for (int i = 0; i < 6; i++) {
    ivec2 p = clamp(ivec2((c.x + dx) * 2 + i % 2, c.y * 3 + 2 - i / 2), ivec2(0), size - 1);
    vec3 v = tone(texelFetch(src, p, 0).rgb); float l = dot(v, vec3(0.3, 0.55, 0.15));
    s[i] = l; sum += v; hi = max(hi, l); top = max(top, v);
  }
  // Push the parts of a cell away from each other, so edges find a character that has one.
  for (int i = 0; i < 6; i++) s[i] = hi > 0.0 ? pow(s[i] / hi, 2.2) * hi : 0.0;
  float n = hash(vec2(c) + 7.0);
  float best = 1e9; int pick = 0;
  for (int k = 0; k < ${INK.length}; k++) {
    vec4 a = texelFetch(shapes, ivec2(k * 2, 0), 0); vec2 b = texelFetch(shapes, ivec2(k * 2 + 1, 0), 0).rg;
    float d = 0.0, e;
    e = a.r - s[0]; d += e * e; e = a.g - s[1]; d += e * e; e = a.b - s[2]; d += e * e; e = a.a - s[3]; d += e * e; e = b.r - s[4]; d += e * e; e = b.g - s[5]; d += e * e;
    if (d < best) { best = d; pick = k; }
  }
  vec3 col = sum / 6.0; float m = max(max(top.r, top.g), top.b);
  col = m > 0.001 ? mix(col, top, 0.7) : col;
  if (tear > 0.02 && n < tear * 0.12) { pick = int(hash(vec2(c) * 1.7) * ${INK.length}.0); col += tear * 0.35; }
  o = vec4(col, (float(pick) + 0.5) / 255.0);
}`;
const DRAW = `precision highp float;
uniform sampler2D cells, atlas; uniform vec2 cell, size; uniform float burst; out vec4 o;
vec2 rnd(vec2 p) { return fract(sin(vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)))) * 43758.5453); }
void main() {
  vec2 p = gl_FragCoord.xy; float shine = 0.0;
  if (burst > 0.0) {
    // Pieces grow small towards the hole in the glass, and leave outwards from it.
    vec2 hole = size * vec2(0.67, 0.64), d = (p - hole) / size.y; float t = burst * burst * 0.4 + burst * 0.6;
    float far = length(d) / (1.0 + t * 2.6); vec2 w = d / max(length(d), 1e-4) * pow(far, 0.72) * 5.5;
    vec2 g = floor(w), f = w - g, id = g; float a = 9.0, b = 9.0;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { vec2 n = vec2(x, y), r = n + rnd(g + n) - f; float l = dot(r, r); if (l < a) { b = a; a = l; id = g + n; } else if (l < b) b = l; }
    float edge = sqrt(b) - sqrt(a), gone = t * (0.75 + rnd(id).x * 0.9) - 0.02;
    if (edge < gone) { o = vec4(0); return; }
    shine = smoothstep(0.07, 0.0, edge - gone) * (1.0 - t * 0.6) * 0.9;
    vec2 spin = (rnd(id + 3.0) - 0.5) * t; p = hole + d / (1.0 + t * (1.2 + rnd(id).y * 1.6)) * size.y + spin * size.y * 0.35;
    p = clamp(p, vec2(0), size - 1.0);
  }
  ivec2 c = ivec2(p / cell); vec2 q = p - vec2(c) * cell;
  vec4 v = texelFetch(cells, c, 0); int k = int(v.a * 255.0);
  float a = texelFetch(atlas, ivec2(k * int(cell.x) + int(q.x), int(cell.y) - 1 - int(q.y)), 0).a;
  vec3 ink = min(vec3(1.0), v.rgb * 1.5 + 0.02);
  o = vec4(mix(v.rgb * 0.34 + vec3(0.026, 0.025, 0.024), ink, a) + shine * vec3(0.75, 0.84, 0.88), 1.0);
}`;
const TUBE = `uniform sampler2D pic, cracks; uniform vec4 rect; uniform vec2 view; uniform float on, flick, wide; varying vec4 clip; varying vec2 vUv;
void main() {
  // The tube shows the live desktop exactly where it will sit once the camera has arrived.
  vec2 s = (clip.xy / clip.w * 0.5 + 0.5) * view; vec2 p = (s - rect.xy) / rect.zw; p.x = 0.5 + (p.x - 0.5) * wide; p.y = 0.5 + (p.y - 0.5) * mix(0.8, 1.0, wide);
  float inside = step(0.0, p.y) * step(p.y, 1.0) * step(0.0, p.x) * step(p.x, 1.0);
  vec3 c = pow(texture2D(pic, clamp(p, 0.0, 1.0)).rgb, vec3(2.2)) * inside;
  float k = texture2D(cracks, vUv).r, v = 1.0 - dot(vUv - 0.5, vUv - 0.5) * 0.9;
  gl_FragColor = vec4((c * 1.5 * v * on + vec3(0.006)) * flick * (1.0 - k * 0.8 * (1.0 - on * 0.0)) + k * 0.05, 1.0);
}`;

const smooth = (x) => { x = Math.min(1, Math.max(0, x)); return x * x * (3 - 2 * x); };

export class TV {
  static async load(canvas, picture, font) {
    const base = new URL('./media/', import.meta.url), tex = new TextureLoader();
    const [bin, path, floor, cracks] = await Promise.all([
      fetch(new URL('tv.bin', base)).then((r) => r.arrayBuffer()), fetch(new URL('path.json', base)).then((r) => r.json()),
      tex.loadAsync(new URL('floor.webp', base).href), tex.loadAsync(new URL('cracks.webp', base).href)]);
    return new TV(canvas, picture, font, bin, path, floor, cracks);
  }

  constructor(canvas, picture, font, bin, path, floor, cracks) {
    this.font = font; this.path = path; this.canvas = canvas;
    const r = (this.r = new WebGLRenderer({ canvas, antialias: false, alpha: true, powerPreference: 'high-performance' }));
    r.shadowMap.enabled = true; r.shadowMap.type = PCFSoftShadowMap; r.shadowMap.autoUpdate = false; r.shadowMap.needsUpdate = true;
    const sc = (this.scene = new Scene()); sc.fog = new Fog(0x000000, 14, 30);
    this.cam = new PerspectiveCamera(28, 1, 0.05, 80);

    // One buffer holds everything; see head for what is where.
    const n = new DataView(bin).getUint32(0, true), head = JSON.parse(new TextDecoder().decode(new Uint8Array(bin, 4, n)));
    let at = 4 + n; const take = (T, len, pad = 0) => { const a = new T(bin, at, len); at += a.byteLength + pad; return a; };
    const q = take(Uint16Array, head.v * 3, head.v % 2 * 2), nor = take(Int8Array, head.v * 4), col = take(Uint8Array, head.v * 4), idx = take(Uint32Array, head.i);
    const pos = new Float32Array(head.v * 3); for (let i = 0; i < pos.length; i++) { const k = i % 3; pos[i] = head.lo[k] + (q[i] / 65535) * (head.hi[k] - head.lo[k]); }
    const rgb = new Float32Array(head.v * 3); for (let i = 0; i < head.v; i++) for (let k = 0; k < 3; k++) rgb[i * 3 + k] = (col[i * 4 + k] / 255) ** 2.2 * (col[i * 4 + 3] ? 60 : 1.6);
    const g = new BufferGeometry(); g.setAttribute('position', new BufferAttribute(pos, 3)); g.setAttribute('normal', new BufferAttribute(nor, 4, true)); g.setAttribute('color', new BufferAttribute(rgb, 3)); g.setIndex(new BufferAttribute(idx, 1));
    const body = new Mesh(g, new MeshStandardMaterial({ vertexColors: true, roughness: 0.42 })); body.castShadow = body.receiveShadow = true; sc.add(body);

    floor.colorSpace = SRGBColorSpace;
    const ground = new Mesh(new PlaneGeometry(16, 16), new MeshStandardMaterial({ map: floor, roughness: 0.8 })); ground.receiveShadow = true; sc.add(ground);
    const wall = new Mesh(new PlaneGeometry(34, 14), new MeshStandardMaterial({ color: 0x3a3934, roughness: 0.95 })); wall.rotation.x = Math.PI / 2; wall.position.set(0, 6.5, 6); wall.receiveShadow = true; sc.add(wall);

    const sp = new Float32Array(take(Float32Array, head.sv * 3)), su = new Float32Array(take(Float32Array, head.sv * 2)), si = take(Uint32Array, head.si);
    const sg = new BufferGeometry(); sg.setAttribute('position', new BufferAttribute(sp, 3)); sg.setAttribute('uv', new BufferAttribute(su, 2)); sg.setIndex(new BufferAttribute(si, 1));
    this.pic = new CanvasTexture(picture); this.pic.generateMipmaps = false; this.pic.minFilter = LinearFilter;
    this.end = { value: null };
    this.tube = new ShaderMaterial({
      uniforms: { pic: { value: this.pic }, cracks: { value: cracks }, rect: { value: [0, 0, 1, 1] }, view: { value: new Vector2(1, 1) }, endMat: this.end, on: { value: 0 }, wide: { value: 1 }, flick: { value: 1 } },
      vertexShader: 'uniform mat4 endMat; varying vec4 clip; varying vec2 vUv; void main() { vUv = uv; clip = endMat * vec4(position, 1.0); gl_Position = projectionMatrix * viewMatrix * modelMatrix * vec4(position, 1.0); }',
      fragmentShader: TUBE,
    });
    sc.add(new Mesh(sg, this.tube));

    // Light: the torch on the floor, the tube itself, and the one in the reader's hand.
    sc.add(new HemisphereLight(0x8fa0c0, 0x201a14, 0.35));
    const fl = (this.floorTorch = new SpotLight(0xffd9a0, 260, 26, 0.42, 0.7, 1.7)); fl.position.fromArray(head.lens); fl.target.position.fromArray(head.torch[1]); fl.castShadow = true; fl.shadow.mapSize.set(1024, 1024); fl.shadow.camera.near = 0.3; fl.shadow.bias = -0.002;
    const hand = (this.hand = new SpotLight(0xfff0d8, 520, 40, 0.15, 0.85, 1.6));
    const glow = (this.glow = new PointLight(0xffffff, 0, 12, 1.6)); glow.position.set(-0.55, -1.2, 2.5);
    sc.add(fl, fl.target, hand, hand.target, glow);
    this.aim = new Vector2(0.1, -0.1); this.want = new Vector2(0.1, -0.1); this.lit = 0; this.hold = false;

    this.quad = new Mesh(new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array([-1, -1, 0, 3, -1, 0, -1, 3, 0]), 3))); this.quad.frustumCulled = false;
    this.flat = new Scene(); this.flat.add(this.quad);
    const st = new DataTexture(shapes(font), 256, 1, RGBAFormat, FloatType); st.needsUpdate = true;
    const raw = (f, u) => new RawShaderMaterial({ glslVersion: GLSL3, vertexShader: FULL, fragmentShader: f, uniforms: u, depthTest: false, depthWrite: false });
    this.pick = raw(PICK, { src: { value: null }, shapes: { value: st }, gain: { value: 3 }, seed: { value: 0 }, tear: { value: 0 }, grid: { value: new Vector2() } });
    this.draw = raw(DRAW, { cells: { value: null }, atlas: { value: null }, cell: { value: new Vector2(8, 16) }, size: { value: new Vector2() }, burst: { value: 0 } });
    this.big = new WebGLRenderTarget(4, 4, { type: HalfFloatType, minFilter: NearestFilter, magFilter: NearestFilter, samples: 4 });
    this.small = new WebGLRenderTarget(2, 2, { minFilter: NearestFilter, magFilter: NearestFilter, depthBuffer: false });
    this.atlases = new Map(); this.tear = 0; this.p = -1;
  }

  /** `rect`: where the live desktop sits in the view, in CSS pixels from the top left. */
  resize(w, h, rect, dpr = Math.min(2, devicePixelRatio)) {
    this.w = w; this.h = h; this.dpr = dpr; this.cw = 0;
    this.r.setPixelRatio(1); this.r.setSize(Math.round(w * dpr), Math.round(h * dpr), false); this.draw.uniforms.size.value.set(Math.round(w * dpr), Math.round(h * dpr));
    const u = this.tube.uniforms; u.view.value.set(w, h); u.rect.value = [rect.x, h - rect.y - rect.h, rect.w, rect.h];
    this.cam.aspect = w / h;
    this.pose(1); this.cam.updateMatrixWorld(); this.end.value = this.cam.projectionMatrix.clone().multiply(this.cam.matrixWorldInverse);
  }

  pose(p) {
    const f = p * (this.path.length - 1), i = Math.min(this.path.length - 2, Math.floor(f)), t = f - i, a = this.path[i], b = this.path[i + 1], c = this.cam;
    c.position.set(...[0, 1, 2].map((k) => a[k] + (b[k] - a[k]) * t));
    c.quaternion.set(a[3], a[4], a[5], a[6]).slerp(new Quaternion(b[3], b[4], b[5], b[6]), t);
    // Narrow screens stand further back at first, so the whole set still fits.
    const near = 28.36, wide = 2 * Math.atan(Math.tan((near * Math.PI) / 360) * Math.max(1, 0.85 / c.aspect)) * (180 / Math.PI);
    c.fov = wide + (near - wide) * smooth(p); c.updateProjectionMatrix();
  }

  cell(px) {
    const cw = Math.max(3, Math.round(px * this.dpr)), ch = cw * 2;
    if (cw === this.cw) return;
    this.cw = cw;
    const gw = Math.ceil(this.r.domElement.width / cw), gh = Math.ceil(this.r.domElement.height / ch);
    this.big.setSize(gw * 2, gh * 3); this.small.setSize(gw, gh);
    if (!this.atlases.has(cw)) this.atlases.set(cw, atlas(this.font, cw, ch));
    this.draw.uniforms.atlas.value = this.atlases.get(cw); this.draw.uniforms.cell.value.set(cw, ch);
  }

  /** p: 0 far away, 1 inside the tube. `now` in seconds. */
  render(p, now, dt, burst = 0) {
    this.draw.uniforms.burst.value = burst;
    const u = this.tube.uniforms, k = 1 - Math.exp(-dt * 7);
    this.pose(p);
    this.cam.position.x += Math.sin(now * 0.7) * 0.05 * (1 - p); this.cam.position.z += Math.sin(now * 0.53 + 1) * 0.035 * (1 - p); this.cam.updateMatrixWorld();
    if (!this.hold) this.want.set(Math.sin(now * 0.31) * 0.55, Math.sin(now * 0.47 + 2) * 0.35 - 0.15);
    this.aim.lerp(this.want, k);
    const o = this.cam.position, d = new Vector3(this.aim.x, this.aim.y, 0.5).unproject(this.cam).sub(o).normalize();
    this.hand.position.copy(o).add(new Vector3(0.35, 0, -0.45).applyQuaternion(this.cam.quaternion)); this.hand.target.position.copy(o).addScaledVector(d, 12); this.hand.target.updateMatrixWorld();
    // Everything stutters on once, in the order it would.
    this.lit += dt; const L = this.lit, fl = (t, s) => (L < t ? 0 : L < t + 0.5 ? (Math.sin(L * 61 + s) > 0.1 ? 1 : 0.1) : 1);
    this.floorTorch.intensity = 260 * fl(0.25, 0); this.hand.intensity = 520 * fl(0.9, 2) * (1 - smooth((p - 0.72) / 0.2));
    u.on.value = fl(1.5, 4); u.flick.value = 0.96 + 0.04 * Math.sin(now * 47);
    this.glow.intensity = 9 * u.on.value; if (this.tint) this.glow.color.setRGB(...this.tint);
    // A tall screen would leave most of the tube empty from afar.
    const k0 = Math.min(1, (this.w / this.h) * 0.56); u.wide.value = k0 + (1 - k0) * smooth((p - 0.55) / 0.4);
    this.pic.needsUpdate = true;
    this.tear += (0 - this.tear) * (1 - Math.exp(-dt * 6));

    const w = this.w; this.cell(p < 0.62 ? (w < 700 ? 4.5 : 6) : p < 0.82 ? 4 : 3);
    this.pick.uniforms.gain.value = 2.6; this.pick.uniforms.seed.value = (now * 12 | 0) * 0.37; this.pick.uniforms.tear.value = this.tear;
    const r = this.r;
    r.setRenderTarget(this.big); r.render(this.scene, this.cam);
    this.quad.material = this.pick; this.pick.uniforms.src.value = this.big.texture; r.setRenderTarget(this.small); r.render(this.flat, this.cam);
    this.quad.material = this.draw; this.draw.uniforms.cells.value = this.small.texture; r.setRenderTarget(null); r.render(this.flat, this.cam);
  }
}
