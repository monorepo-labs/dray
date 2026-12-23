/// Frost on the page as if it were cold glass. At rest there is a little in one
/// corner. The cursor is warm: it melts what it crosses, and behind it a thin
/// skin of ice grows back in along the path and is gone again a few seconds on.
///
/// Only the part that changed is redrawn, and at rest nothing is.
///
/// The ice is one repeating tile of fine needles crossing at 60°, as ice does,
/// over a milky haze. The tile holds how bright every spot is and when it froze,
/// so melting and freezing are one comparison in the shader.

import type { Box } from "./snowfall";

type Point = { x: number; y: number };
/// What the ice keeps clear of, and from how far off it starts to thin.
export type Keep = Box & { near: number };

const TILE = 512;
/// Tile texels to a CSS px.
const FINE = 2;
/// Crystals on the tile.
const NEEDLES = 110000;
/// CSS px to a cell of the warmth map.
const CELL = 6;
/// Seconds from melted to gone.
const COOL = 5.5;
/// Seconds the cursor lies still before it warms nothing.
const IDLE = 0.6;
/// How far the corner's ice reaches along the foot and up the side.
const REACH = { x: 215, y: 165 };

const hash = (i: number, j: number, k = 0) => {
  let h = Math.imul(i, 374761393) ^ Math.imul(j, 668265263) ^ Math.imul(k, 2147483647);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
};
const smooth = (a: number, b: number, x: number) => {
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};
function noise(x: number, y: number, k = 0) {
  const [i, j] = [Math.floor(x), Math.floor(y)];
  const [u, v] = [smooth(0, 1, x - i), smooth(0, 1, y - j)];
  const a = hash(i, j, k) + (hash(i + 1, j, k) - hash(i, j, k)) * u;
  const b = hash(i, j + 1, k) + (hash(i + 1, j + 1, k) - hash(i, j + 1, k)) * u;
  return a + (b - a) * v;
}

type Tile = Uint8Array;
let made: Tile | null = null;
let making: Generator<void, Tile> | null = null;

/// Makes the tile, once: some 400ms of drawing, `ms` of it to a call so typing
/// never waits on it. Answers the tile once it is whole.
export function makeIce(ms: number): Tile | null {
  const until = performance.now() + ms;
  while (!made && performance.now() < until) {
    const part = (making ??= drawTile()).next();
    if (part.done) {
      made = part.value;
      making = null;
    }
  }
  return made;
}

/// Laid down latest first, so what froze early lies on top of what froze late.
function* drawTile(): Generator<void, Tile> {
  const n = TILE * FINE;
  const sheet = () => {
    const c = document.createElement("canvas");
    c.width = c.height = n;
    const ctx = c.getContext("2d", { willReadFrequently: true })!;
    ctx.scale(FINE, FINE);
    ctx.lineCap = "butt";
    return ctx;
  };
  const [b, w] = [sheet(), sheet()];
  b.fillStyle = "#000";
  b.fillRect(0, 0, TILE, TILE);
  w.fillStyle = "#fff";
  w.fillRect(0, 0, TILE, TILE);
  let seed = 1;
  const rand = () => hash(seed++, 77, 3);
  for (let i = 0; i < NEEDLES; i++) {
    if (i % 200 === 0) yield;
    const late = 1 - i / NEEDLES;
    const [x, y] = [rand() * TILE, rand() * TILE];
    // Neighbours lie on one lattice, turned a little from the next patch's.
    const patch = noise(x / 64, y / 64, 11) * Math.PI;
    const angle = patch + (Math.floor(rand() * 3) * Math.PI) / 3 + (rand() - 0.5) * 0.16;
    const long = rand() < 0.05 ? 4 + 7 * rand() : 0.7 + 2.6 * rand() ** 3;
    const [dx, dy] = [(Math.cos(angle) * long) / 2, (Math.sin(angle) * long) / 2];
    const g = Math.round(late * 250);
    b.strokeStyle = `rgb(255 255 255 / ${0.08 + 0.8 * rand() ** 6})`;
    w.strokeStyle = `rgb(${g} ${g} ${g})`;
    b.lineWidth = 0.35 + rand() * 0.4;
    w.lineWidth = b.lineWidth + 0.5;
    for (const ox of [0, x < 9 ? TILE : x > TILE - 9 ? -TILE : 0])
      for (const oy of [0, y < 9 ? TILE : y > TILE - 9 ? -TILE : 0])
        for (const c of [b, w]) {
          c.beginPath();
          c.moveTo(x - dx + ox, y - dy + oy);
          c.lineTo(x + dx + ox, y + dy + oy);
          c.stroke();
        }
  }
  // How bright in red, when it froze in green.
  const pixels = new Uint8Array(n * n * 4);
  const rows = 64;
  for (let y = 0; y < n; y += rows) {
    yield;
    const [lit, when] = [b, w].map((c) => c.getImageData(0, y, n, rows).data);
    for (let i = 0; i < n * rows * 4; i += 4) {
      const at = y * n * 4 + i;
      pixels[at] = lit[i];
      pixels[at + 1] = when[i];
      pixels[at + 3] = 255;
    }
  }
  return pixels;
}

const VERT = `attribute vec2 p; varying vec2 uv; void main(){ uv = vec2(p.x*.5+.5, .5-p.y*.5); gl_Position = vec4(p,0.,1.); }`;

const FRAG = `precision highp float;
varying vec2 uv;
uniform sampler2D ice, warm;
uniform vec2 size, cursor;
uniform vec4 keep[2];   // x, y, w, h
uniform float gap[2];
uniform float grown, near, dark;

float hash(vec2 p){ p = fract(p*vec2(123.34, 456.21)); p += dot(p, p+45.32); return fract(p.x*p.y); }
float soft(vec2 p){ vec2 i=floor(p), f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x), mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x), f.y); }

void main(){
  vec2 at = uv*size;
  vec4 t = texture2D(ice, at/${TILE}.);
  float b = t.r, born = t.g;
  float w = texture2D(warm, uv).a;

  float open = 1.;
  for (int i = 0; i < 2; i++) {
    vec2 o = max(max(keep[i].xy-at, at-keep[i].xy-keep[i].zw), 0.);
    open *= smoothstep(2., gap[i], length(o));
  }

  // Behind the words it thins as the snow does.
  vec2 off = max(max(keep[0].xy-at, at-keep[0].xy-keep[0].zw), 0.);
  float calm = .16 + .84*min(1., length(off)/46.);

  // The corner, held longest along the two edges.
  vec2 c = vec2(at.x/${REACH.x}., (size.y-at.y)/${REACH.y}.);
  float cover = 1. - pow(c.x,.56) - pow(c.y,.56) + (soft(at/19.)-.5)*.34;
  float cold = cover*grown*1.5 - w*1.7;
  float corner = smoothstep(0.,.16, cold-born*.62)*smoothstep(-.05,.6,cover);

  // The path: bare while it is warm, then the grains grow in, then they go.
  // Never an even band: it creeps out in tongues and lies thinner in places.
  float tongue = soft(at/15.)*.62 + soft(at/5.5+9.)*.38;
  float skin = smoothstep(.0,.3, w-tongue*.42)*(.4+.75*smoothstep(.25,.8,soft(at/37.+4.)));
  float rough = w + (tongue-.5)*.34*smoothstep(0.,.2,w);
  float back = 1.-smoothstep(.16,.8,rough);
  float path = smoothstep(0.,.14, back*1.15-born)*skin*open*grown;

  vec2 to = cursor-at;
  float reach = exp(-dot(to,to)/(2.*120.*120.))*near;
  // Grains tilted the right way flash as the light goes by.
  float glint = smoothstep(.62,.95,b)*reach;

  // Milk under the needles, grained as fine as the screen shows.
  float grain = .75+.5*hash(floor(at*2.));
  float melted = smoothstep(.0,.5,w);
  float mist = pow(smoothstep(-.1,1.,cover*grown),1.4)*(1.-melted)*grain;
  float breath = skin*(1.-smoothstep(.2,.7,rough))*open*grown*grain;
  mist *= calm;
  corner *= calm;
  float a = mist*(.27+.16*b) + corner*b*.5 + path*b*(.36+.3*reach) + breath*.075 + max(corner,path)*glint*.4;
  vec3 col = dark > .5 ? mix(vec3(.60,.72,.84), vec3(.95,.98,1.), clamp(b*1.1+glint,0.,1.))
                       : mix(vec3(.60,.74,.88), vec3(.36,.54,.76), clamp(b+glint*.5,0.,1.));
  a = clamp(a*(dark > .5 ? 1. : .9),0.,.9);
  gl_FragColor = vec4(col*a, a);
}`;

/// Redrawn past the warmth's own edge, for the shader reads between cells.
const EDGE = CELL * 2;
/// Where the corner's ice can lie at its furthest, in CSS px.
export const CORNER = { x: 340, y: 260 };

export class Rime {
  private gl: WebGLRenderingContext | null;
  private u: Record<string, WebGLUniformLocation | null> = {};
  private warmTex: WebGLTexture | null = null;
  private area = { w: 0, h: 0 };
  private keep = "";
  private warm = new Float32Array(0);
  private bytes = new Uint8Array(0);
  private cols = 0;
  private rows = 0;
  /// The cells that hold any warmth, as left, top, right and bottom, or null.
  private spot: number[] | null = null;
  private thawing = false;
  private at: Point | null = null;
  private was: Point | null = null;
  private light = { x: 0, y: 0, on: 0 };
  private stale = true;
  /// Seconds the cursor has not moved.
  private still = 0;

  constructor(
    readonly canvas: HTMLCanvasElement,
    private ice: Tile,
    private night: boolean,
    /// 0 to have it freeze over now, 1 for ice already there.
    private grown: number,
  ) {
    const gl = canvas.getContext("webgl", { premultipliedAlpha: true, antialias: false, preserveDrawingBuffer: true });
    this.gl = gl;
    // No WebGL on this machine: a still stands in.
    if (!gl) return;
    const program = gl.createProgram()!;
    for (const [type, src] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]] as const) {
      const sh = gl.createShader(type)!;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      gl.attachShader(program, sh);
    }
    gl.linkProgram(program);
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const p = gl.getAttribLocation(program, "p");
    gl.enableVertexAttribArray(p);
    gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0);
    for (const n of ["ice", "warm", "size", "cursor", "keep", "gap", "grown", "near", "dark"]) this.u[n] = gl.getUniformLocation(program, n);
    this.texture(0, gl.REPEAT);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, TILE * FINE, TILE * FINE, 0, gl.RGBA, gl.UNSIGNED_BYTE, ice);
    this.warmTex = this.texture(1, gl.CLAMP_TO_EDGE);
    gl.uniform1i(this.u.ice, 0);
    gl.uniform1i(this.u.warm, 1);
  }

  /// Hands the GPU's memory back now: a browser keeps only a few contexts.
  dispose() {
    this.gl?.getExtension("WEBGL_lose_context")?.loseContext();
  }

  private texture(unit: number, wrap: number) {
    const gl = this.gl!;
    const t = gl.createTexture()!;
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
    return t;
  }

  resize(w: number, h: number, scale: number) {
    if (w === this.area.w && h === this.area.h) return;
    this.area = { w, h };
    this.canvas.width = Math.round(w * scale);
    this.canvas.height = Math.round(h * scale);
    this.canvas.style.width = `${w}px`;
    this.canvas.style.height = `${h}px`;
    this.cols = Math.ceil(w / CELL);
    this.rows = Math.ceil(h / CELL);
    this.warm = new Float32Array(this.cols * this.rows);
    this.bytes = new Uint8Array(this.cols * this.rows);
    this.spot = null;
    this.stale = true;
    this.gl?.viewport(0, 0, this.canvas.width, this.canvas.height);
    this.gl?.uniform2f(this.u.size, w, h);
  }

  /// At most two: the composer and the snowflake.
  keepClear(keep: Keep[]) {
    const said = keep.map((k) => [k.x, k.y, k.w, k.h].map(Math.round)).join("|");
    if (said === this.keep) return;
    this.keep = said;
    this.stale = true;
    const two = [0, 1].map((i) => keep[i] ?? { x: -9999, y: -9999, w: 0, h: 0, near: 3 });
    this.gl?.uniform4fv(this.u.keep, two.flatMap((k) => [k.x, k.y, k.w, k.h]));
    this.gl?.uniform1fv(this.u.gap, two.map((k) => k.near));
  }

  /// The cursor over the page, in its CSS px, or null once it has left.
  point(at: Point | null) {
    this.at = at;
    if (!at) this.was = null;
  }
  /// Whether it has more to draw: the cursor is at play or has just been, or the
  /// corner is freezing over or thawing.
  busy() {
    const { at, was } = this;
    const moving = at !== null && (this.still < IDLE || !was || at.x !== was.x || at.y !== was.y);
    return moving || this.spot !== null || this.light.on > 0 || this.grown !== (this.thawing ? 0 : 1);
  }
  /// The ice runs back the way it came, or in again.
  thaw(going: boolean) {
    this.thawing = going;
  }
  theme(night: boolean) {
    this.night = night;
    this.stale = true;
  }
  /// Draws the whole of it next time.
  redraw() {
    this.stale = true;
  }

  /// Draws the ice at rest. WebKit keeps a WebGL canvas for no longer than the
  /// task that drew it, so one to be copied is drawn first.
  drawCorner() {
    const { h } = this.area;
    if (h) this.draw(this.gl ? [0, h - CORNER.y, CORNER.x, h] : null);
  }

  /// Runs `dt` seconds on and draws, or does nothing where nothing moved.
  step(dt: number) {
    if (!this.cols) return;
    const before = this.spot;
    const grown = this.grown;
    if (this.thawing) this.grown = Math.max(0, grown - dt / 0.9);
    else this.grown = Math.min(1, grown + dt / 1.8);
    this.cool(dt);

    const lit = this.light.on;
    this.still = this.at && this.was && this.at.x === this.was.x && this.at.y === this.was.y ? this.still + dt : 0;
    // Left where it is, it stops warming, and the glass goes quiet around it.
    const warms = this.at !== null && this.still < IDLE;
    this.light.on += ((warms ? 1 : 0) - lit) * Math.min(1, dt * 5);
    if (this.light.on < 0.002) this.light.on = 0;
    if (this.at && warms) {
      const from = this.was ?? this.at;
      const far = Math.hypot(this.at.x - from.x, this.at.y - from.y);
      const n = Math.max(1, Math.ceil(far / 8));
      for (let i = 1; i <= n; i++)
        this.melt(from.x + ((this.at.x - from.x) * i) / n, from.y + ((this.at.y - from.y) * i) / n, far > 0.5 ? 0.34 : dt * 2.4);
      this.light.x = this.at.x;
      this.light.y = this.at.y;
      this.was = { ...this.at };
    }

    if (this.stale) return this.draw(null);
    // The corner answers to the cursor's light and to growing; the rest of the
    // page holds ice only where it is warm.
    const corner = this.grown !== grown || this.light.on !== lit || warms;
    const box = [1e9, 1e9, -1e9, -1e9];
    const take = (l: number, t: number, r: number, b: number) => {
      box[0] = Math.min(box[0], l);
      box[1] = Math.min(box[1], t);
      box[2] = Math.max(box[2], r);
      box[3] = Math.max(box[3], b);
    };
    for (const s of [before, this.spot])
      if (s) take(s[0] * CELL - EDGE, s[1] * CELL - EDGE, (s[2] + 1) * CELL + EDGE, (s[3] + 1) * CELL + EDGE);
    if (corner) this.near(take);
    if (box[2] > box[0]) this.draw(box);
  }

  /// The corner, where the cursor's light reaches it or it is growing.
  private near(take: (l: number, t: number, r: number, b: number) => void) {
    const { h } = this.area;
    const far = Math.hypot(Math.max(0, this.light.x - CORNER.x), Math.max(0, h - CORNER.y - this.light.y));
    if (this.grown === 1 && far > 400) return;
    take(0, h - CORNER.y, CORNER.x, h);
  }

  private cool(dt: number) {
    const s = this.spot;
    if (!s) return;
    let next: number[] | null = null;
    for (let j = s[1]; j <= s[3]; j++)
      for (let i = s[0]; i <= s[2]; i++) {
        const k = j * this.cols + i;
        if (this.warm[k] <= 0) continue;
        this.warm[k] = Math.max(0, this.warm[k] - dt / COOL);
        if (this.warm[k] > 0) next = widen(next, i, j);
      }
    this.spot = next;
  }

  private melt(x: number, y: number, heat: number) {
    const R = 46;
    for (let j = Math.max(0, Math.floor((y - R) / CELL)); j <= Math.min(this.rows - 1, Math.ceil((y + R) / CELL)); j++)
      for (let i = Math.max(0, Math.floor((x - R) / CELL)); i <= Math.min(this.cols - 1, Math.ceil((x + R) / CELL)); i++) {
        const d = Math.hypot((i + 0.5) * CELL - x, (j + 0.5) * CELL - y) / R;
        if (d >= 1) continue;
        const k = j * this.cols + i;
        const most = (1 - d * d) ** 1.4;
        // Up to what this distance can reach, so standing still never spreads.
        if (this.warm[k] < most) this.warm[k] = Math.min(most, this.warm[k] + heat * (1 - d * d));
        this.spot = widen(this.spot, i, j);
      }
  }

  /// `box` is the part to redraw, as left, top, right and bottom, or all of it.
  private draw(box: number[] | null) {
    this.stale = false;
    const gl = this.gl;
    if (!gl) {
      if (!box) this.drawStill();
      return;
    }
    for (let i = 0; i < this.warm.length; i++) this.bytes[i] = this.warm[i] * 255;
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.warmTex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.ALPHA, this.cols, this.rows, 0, gl.ALPHA, gl.UNSIGNED_BYTE, this.bytes);
    gl.uniform1f(this.u.grown, this.grown);
    gl.uniform2f(this.u.cursor, this.light.x, this.light.y);
    gl.uniform1f(this.u.near, this.light.on);
    gl.uniform1f(this.u.dark, this.night ? 1 : 0);
    if (box) {
      const { width, height } = this.canvas;
      const k = width / this.area.w;
      const [l, t] = [Math.max(0, Math.floor(box[0] * k)), Math.max(0, Math.floor(box[1] * k))];
      const [r, b] = [Math.min(width, Math.ceil(box[2] * k)), Math.min(height, Math.ceil(box[3] * k))];
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(l, height - b, Math.max(0, r - l), Math.max(0, b - t));
    } else gl.disable(gl.SCISSOR_TEST);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /// The corner alone, as the shader has it at rest.
  private drawStill() {
    const c = this.canvas.getContext("2d")!;
    const k = this.canvas.width / this.area.w;
    const [W, H] = [Math.ceil(REACH.x * 1.4 * k), Math.ceil(REACH.y * 1.4 * k)];
    const img = c.createImageData(W, H);
    const n = TILE * FINE;
    const dark = this.night;
    const [lo, hi] = dark ? [[153, 184, 214], [242, 250, 255]] : [[153, 189, 224], [92, 138, 194]];
    for (let j = 0; j < H; j++)
      for (let i = 0; i < W; i++) {
        const x = (i + 0.5) / k;
        const y = this.area.h - (H - j - 0.5) / k;
        const t = ((Math.floor(y * FINE) % n) * n + (Math.floor(x * FINE) % n)) * 4;
        const [bright, born] = [this.ice[t] / 255, this.ice[t + 1] / 255];
        const cover = 1 - (x / REACH.x) ** 0.56 - ((this.area.h - y) / REACH.y) ** 0.56 + (noise(x / 19, y / 19) - 0.5) * 0.34;
        const d = smooth(0, 0.16, cover * 1.5 - born * 0.62) * smooth(-0.05, 0.6, cover);
        const mist = smooth(-0.1, 1, cover) ** 1.4 * (0.75 + 0.5 * hash(i, j, 6));
        const p = (j * W + i) * 4;
        const m = Math.min(1, bright * (dark ? 1.1 : 1));
        for (let q = 0; q < 3; q++) img.data[p + q] = lo[q] + (hi[q] - lo[q]) * m;
        img.data[p + 3] = 255 * (mist * (0.27 + 0.16 * bright) + d * bright * 0.5) * (dark ? 1 : 0.9);
      }
    c.clearRect(0, 0, this.canvas.width, this.canvas.height);
    c.putImageData(img, 0, this.canvas.height - H);
  }
}

function widen(s: number[] | null, i: number, j: number): number[] {
  if (!s) return [i, j, i, j];
  if (i < s[0]) s[0] = i;
  if (j < s[1]) s[1] = j;
  if (i > s[2]) s[2] = i;
  if (j > s[3]) s[3] = j;
  return s;
}
