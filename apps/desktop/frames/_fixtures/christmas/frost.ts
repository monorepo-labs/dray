/// Frost on the page as if it were a window: ice grown in from the edges, a
/// thin fog over the rest, and a cursor that is warm. Where the cursor goes the
/// ice melts back and the fog clears; once it has gone the ice grows in again,
/// the way it grew the first time.
///
/// The ice is drawn once into two pictures: how thick it is, and *when* each
/// part of it grew. A frame only compares that time with how cold each spot is
/// now, so melting runs back along the crystals and regrowth runs out along
/// them. At rest nothing is drawn at all.

type Box = { x: number; y: number; w: number; h: number };

function rng(seed: number) {
  let s = seed;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const LATTICE = (() => {
  const r = rng(5);
  return Float32Array.from({ length: 65536 }, () => r());
})();
function noise(x: number, y: number) {
  const xi = Math.floor(x);
  const yi = Math.floor(y);
  const fx = x - xi;
  const fy = y - yi;
  const u = fx * fx * (3 - 2 * fx);
  const v = fy * fy * (3 - 2 * fy);
  const at = (i: number, j: number) => LATTICE[((j & 255) << 8) | (i & 255)];
  const a = at(xi, yi);
  const b = at(xi + 1, yi);
  const c = at(xi, yi + 1);
  const d = at(xi + 1, yi + 1);
  return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
}
const fbm = (x: number, y: number) =>
  noise(x, y) * 0.5 + noise(x * 2.1 + 7, y * 2.1) * 0.25 + noise(x * 4.3, y * 4.3 + 3) * 0.15 + noise(x * 9, y * 9) * 0.1;

const smooth = (a: number, b: number, x: number) => {
  const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};

/// `pane` is a window frosted over all round. `window` is quieter: it is thin
/// down the sides and leaves the top bare where the page runs into its tab.
/// `trace` is a few ferns fanned out of the bottom left corner and nothing else.
export type Look = "pane" | "window" | "trace";
/// What the ice keeps clear of, and from how far off it starts to thin.
export type Keep = Box & { near: number };

/// How cold a spot is, about 1 at the frame and 0 well inside. Two opposite
/// corners freeze deepest, as a real pane does where the draught comes in, and
/// it leaves the middle, where the reader works, alone.
function chill(w: number, h: number, look: Look, keep: Keep[]) {
  const edge = (d: number, depth: number, much = 1) => much * Math.exp((-1.5 * d) / depth);
  return (x: number, y: number) => {
    const u = x / w;
    const v = y / h;
    let clear = 1;
    for (const k of keep) {
      const off = Math.hypot(Math.max(k.x - x, 0, x - k.x - k.w), Math.max(k.y - y, 0, y - k.y - k.h));
      clear *= smooth(4, k.near, off);
    }
    if (!clear) return 0;
    if (look === "trace") return 0;
    if (look === "window")
      return (
        clear *
        (edge(y, 14 + 58 * smooth(0.62, 1, u), smooth(0.66, 0.95, u)) +
          edge(w - x, 13 + 50 * (1 - smooth(0, 0.45, v)) + 18 * smooth(0.7, 1, v), 0.62 + 0.38 * (1 - smooth(0, 0.4, v))) +
          edge(h - y, 24 + 66 * (1 - smooth(0, 0.45, u)) + 14 * smooth(0.8, 1, u), 0.8) +
          edge(x, 10 + 52 * smooth(0.5, 1, v), (0.55 + 0.45 * smooth(0.5, 1, v)) * smooth(30, 190, y)))
      );
    return (
      clear *
      (edge(y, 16 + 120 * smooth(0.5, 1, u)) +
        edge(w - x, 22 + 120 * (1 - smooth(0, 0.62, v)) + 60 * smooth(0.6, 1, v)) +
        edge(h - y, 50 + 150 * (1 - smooth(0, 0.6, u)) + 60 * smooth(0.6, 1, u)) +
        edge(x, 16 + 130 * smooth(0.35, 1, v)))
    );
  };
}

/// Draws the ice. `thick` is white where there is ice; `born` is dark where it
/// grew first and white where it never does. A generator, so that the tenth of
/// a second it takes is spread over frames and never holds one up.
function* grow(w: number, h: number, scale: number, look: Look, keep: Keep[]): Generator<void, { thick: HTMLCanvasElement; born: HTMLCanvasElement }> {
  const cold = chill(w, h, look, keep);
  const thick = document.createElement("canvas");
  const born = document.createElement("canvas");
  thick.width = born.width = Math.round(w * scale);
  thick.height = born.height = Math.round(h * scale);
  const t = thick.getContext("2d")!;
  const b = born.getContext("2d")!;
  b.fillStyle = "#fff";
  b.fillRect(0, 0, born.width, born.height);

  // The packed ice at the frame.
  const tw = Math.ceil(w);
  const th = Math.ceil(h);
  const small = document.createElement("canvas");
  small.width = tw;
  small.height = th;
  const s = small.getContext("2d")!;
  const ice = s.createImageData(tw, th);
  const age = s.createImageData(tw, th);
  for (let y = 0; y < th; y++) {
    if (y % 12 === 0) yield;
    for (let x = 0; x < tw; x++) {
      const i = (y * tw + x) * 4;
      const c = cold(x, y);
      let when = 255;
      if (c > 0.14) {
        const v = c + (fbm(x / 46, y / 46) - 0.5) * 0.75;
        ice.data[i] = ice.data[i + 1] = ice.data[i + 2] = 255;
        const crumb = noise(x / 1.7, y / 1.7) * 0.6 + noise(x / 4.5 + 9, y / 4.5) * 0.4;
        ice.data[i + 3] = 175 * smooth(0.62, 0.86, v + (crumb - 0.5) * 0.5) * (0.45 + 0.55 * crumb) + 40 * smooth(0.95, 1.5, v);
        when = v > 0.42 ? 255 * Math.min(0.72, Math.max(0.02, 0.95 - v * 0.62)) : 255;
      }
      age.data[i] = age.data[i + 1] = age.data[i + 2] = when;
      age.data[i + 3] = 255;
    }
  }
  s.putImageData(ice, 0, 0);
  t.drawImage(small, 0, 0, thick.width, thick.height);
  s.putImageData(age, 0, 0);
  b.drawImage(small, 0, 0, born.width, born.height);

  t.scale(scale, scale);
  b.scale(scale, scale);
  t.lineCap = b.lineCap = "round";
  b.globalCompositeOperation = "darken";
  const rand = rng(19);
  const inQuiet = (x: number, y: number) =>
    keep.some((k) => x > k.x && x < k.x + k.w && y > k.y && y < k.y + k.h);

  const needle = (x0: number, y0: number, x1: number, y1: number, width: number, alpha: number, when: number) => {
    t.strokeStyle = `rgb(255 255 255 / ${alpha})`;
    t.lineWidth = look === "trace" ? width * 0.62 : width;
    t.beginPath();
    t.moveTo(x0, y0);
    t.lineTo(x1, y1);
    t.stroke();
    const g = Math.round(Math.min(0.985, when) * 255);
    b.strokeStyle = `rgb(${g} ${g} ${g})`;
    b.lineWidth = width + 1.3;
    b.beginPath();
    b.moveTo(x0, y0);
    b.lineTo(x1, y1);
    b.stroke();
  };

  /// One feather: a stem that bends a little, barbs down both sides, longest a
  /// third of the way up, and finer barbs on those.
  const feather = (x: number, y: number, angle: number, length: number, from: number, to: number, strength: number) => {
    const step = 2.7;
    const n = Math.max(3, Math.round(length / step));
    const bend = ((rand() - 0.5) * 1.1) / n;
    const lean = 0.72 + rand() * 0.24;
    const uneven = 0.75 + rand() * 0.5;
    for (let i = 0; i < n; i++) {
      const p = i / n;
      const nx = x + Math.cos(angle) * step;
      const ny = y + Math.sin(angle) * step;
      if (inQuiet(nx, ny)) return;
      const when = from + (to - from) * p;
      needle(x, y, nx, ny, 1.5 * (1 - p) + 0.45, 0.9 * strength, when);
      x = nx;
      y = ny;
      angle += bend + (rand() - 0.5) * 0.05;
      const reach = length * 0.34 * Math.sin(Math.PI * Math.min(1, 0.16 + p * 0.9)) ** 0.8 * (1 - p * 0.45);
      for (const side of [-1, 1]) {
        if (rand() < 0.14) continue;
        const l = reach * (0.45 + rand() * 0.6) * (side > 0 ? uneven : 1 / uneven);
        if (l < 1.6) continue;
        const a = angle + side * (lean + (rand() - 0.5) * 0.16);
        const ex = x + Math.cos(a) * l;
        const ey = y + Math.sin(a) * l;
        if (inQuiet(ex, ey)) continue;
        const later = Math.min(0.98, when + (to - from) * (l / length) * 0.9);
        needle(x, y, ex, ey, 0.8, (0.5 + rand() * 0.35) * strength, (when + later) / 2);
        for (let q = 3; q < l - 1; q += 2.6 + rand() * 1.6) {
          const f = q / l;
          const fine = Math.min(6.5, (l - q) * 0.5) * (0.5 + rand() * 0.6);
          if (fine < 1.1) continue;
          const bx = x + Math.cos(a) * q;
          const by = y + Math.sin(a) * q;
          for (const z of [-1, 1]) {
            const c = a + z * 0.82;
            needle(bx, by, bx + Math.cos(c) * fine, by + Math.sin(c) * fine, 0.55, 0.42 * strength, when + (later - when) * f);
          }
        }
      }
    }
  };

  if (look === "trace") {
    // Longest out along the two edges and short between them, so the corner is
    // held and the page is not.
    const fan = 8;
    for (let i = 0; i < fan; i++) {
      const u = i / (fan - 1);
      const out = Math.abs(u - 0.5) * 2;
      const length = (36 + 58 * out ** 1.4) * (0.82 + rand() * 0.36);
      const root = 5 + rand() * 9;
      const angle = -Math.PI / 2 + 0.05 + u * (Math.PI / 2 - 0.1) + (rand() - 0.5) * 0.08;
      feather(Math.cos(angle) * root - 2, h + Math.sin(angle) * root + 2, angle, length, 0.06 + rand() * 0.1, 0.42 + rand() * 0.2, 0.62 + 0.3 * rand());
      yield;
    }
    return { thick, born };
  }
  // Rooted in the packed ice and at its front, pointing in from it. Those near
  // each other lean the same way, so they read as sprays and not as twigs.
  let made = 0;
  // Two to a patch, or they pile into flat white where the cold is even.
  const crowd = new Map<number, number>();
  const wanted = Math.round((w + h) / (look === "pane" ? 2.1 : 3.4));
  for (let tries = 0; tries < 40000 && made < wanted; tries++) {
    const x = rand() * w;
    const y = rand() * h;
    const c = cold(x, y);
    const v = c + (fbm(x / 46, y / 46) - 0.5) * 0.75;
    if (v < 0.6 || (v > 1.15 && rand() < 0.45)) continue;
    const patch = Math.floor(y / 13) * 4096 + Math.floor(x / 13);
    const here = crowd.get(patch) ?? 0;
    if (here >= 2) continue;
    crowd.set(patch, here + 1);
    const e = 6;
    const dx = cold(x + e, y) - cold(x - e, y);
    const dy = cold(x, y + e) - cold(x, y - e);
    const inward = Math.atan2(-dy, -dx);
    // The gentler the slope the deeper the cold reaches, and the longer they grow.
    const depth = Math.min(1, 0.006 / (Math.hypot(dx, dy) / (2 * e) + 0.0005));
    const length = (12 + (14 + 105 * depth) * rand() ** 2.6 + 20 * depth * rand()) * (look === "window" ? 0.8 : 1);
    const lean = (noise(x / 70 + 40, y / 70) - 0.5) * 3 + (rand() - 0.5) * 0.7;
    const from = Math.min(0.62, Math.max(0.04, 0.95 - v * 0.6));
    feather(x, y, inward + lean, length, from, Math.min(0.98, from + 0.1 + length / 380), 0.6 + rand() * 0.4);
    made++;
    if (made % 3 === 0) yield;
  }
  // A few that seeded on their own, out on the open glass.
  for (let i = 0; i < (look === "window" ? 5 : 9); i++) {
    const x = rand() * w;
    const y = h * (0.45 + rand() * 0.5);
    if (inQuiet(x, y)) continue;
    yield;
    const turn = rand() * 6.3;
    const arms = 3 + Math.floor(rand() * 3);
    for (let a = 0; a < arms; a++) feather(x, y, turn + (a / arms) * 6.3 + (rand() - 0.5) * 0.5, 8 + rand() * 15, 0.8, 0.96, 0.6);
  }
  for (let i = 0; i < (w * h) / 2600; i++) {
    const x = rand() * w;
    const y = rand() * h;
    if (inQuiet(x, y)) continue;
    const a = rand() * 6.3;
    const l = rand() ** 4 * 3.2;
    needle(x, y, x + Math.cos(a) * l, y + Math.sin(a) * l, 0.5 + rand() * 0.6, 0.12 + rand() * 0.4, 0.6 + rand() * 0.36);
  }
  return { thick, born };
}

const VERT = `attribute vec2 p; varying vec2 uv; void main(){ uv = vec2(p.x*.5+.5, .5-p.y*.5); gl_Position = vec4(p,0.,1.); }`;

const FRAG = `precision highp float;
varying vec2 uv;
uniform sampler2D thick, born, warm;
uniform vec2 size;      // the page, in CSS px
uniform vec2 px;        // one texel
uniform vec2 cursor;
uniform float grown, near, dark, fade, quieter, bare;

float hash(vec2 p);
float soft(vec2 p){ vec2 i=floor(p), f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x), mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x), f.y); }
float hash(vec2 p){ p = fract(p*vec2(123.34, 456.21)); p += dot(p, p+45.32); return fract(p.x*p.y); }

float ice(vec2 at, float cold){
  float d = texture2D(thick, at).a;
  float b = texture2D(born, at).r;
  return d * smoothstep(-.012, .035, cold - b);
}

void main(){
  vec2 at = uv*size;
  float w = texture2D(warm, uv).a;
  w *= .7 + .4*soft(at/17.) + .25*soft(at/5.);
  float cold = grown*1.03 - w*1.12;

  float d = ice(uv, cold);
  // The slope of the ice, lit from above and by the cursor's own light.
  float gx = ice(uv+vec2(px.x,0.), cold) - ice(uv-vec2(px.x,0.), cold);
  float gy = ice(uv+vec2(0.,px.y), cold) - ice(uv-vec2(0.,px.y), cold);
  vec2 slope = vec2(gx, gy);
  vec2 to = cursor - at;
  float reach = exp(-dot(to,to)/(2.*150.*150.))*near;
  // Gone by the edge of what is redrawn round the cursor.
  if (quieter > .5) reach *= smoothstep(230., 90., length(to));
  float sky = dot(slope, normalize(vec2(-.5,-1.)))*-.5;
  float lamp = max(0., dot(slope, -normalize(to+.001)))*reach;
  float grit = hash(floor(at*2.));
  // A few facets catch the light as it passes.
  float glint = step(.985, hash(floor(at*.7)+3.))*reach*d;

  float body = d*(.8+.2*grit);

  // Fog on the open glass, thicker toward the frame; it clears with warmth.
  vec2 e = min(at, size-at);
  float rim = 1.-(1.-exp(-e.x/110.))*(1.-exp(-e.y/110.));
  float fog = (.035+.14*rim)*smoothstep(0.,.5,grown)*(1.-smoothstep(.04,.5,w));
  // Clear glass along the top, or the page stops matching the tab above it.
  float under = quieter > .5 ? smoothstep(0.,170.,at.y) : 1.;
  if (quieter > .5) fog = (.016+.085*(1.-(1.-exp(-e.x/110.))*(1.-exp(-(size.y-at.y)/110.))))*smoothstep(0.,.5,grown)*(1.-smoothstep(.04,.5,w))*under;
  // The wet line where the clearing ends.
  float wet = smoothstep(.05,.16,w)*(1.-smoothstep(.16,.34,w));

  wet *= under;
  vec3 iceCol, fogCol; float iceA, extra;
  if (dark > .5) {
    iceCol = mix(vec3(.42,.62,.80), vec3(.95,.985,1.), clamp(.16+d*.7+sky*1.5+lamp*1.3+glint,0.,1.));
    fogCol = vec3(.56,.72,.86);
    iceA = clamp(body*(.84+.3*reach)+lamp*.35+glint*.5,0.,.96);
    extra = wet*.045 + reach*.02;
  } else {
    iceCol = mix(vec3(.50,.66,.82), vec3(.83,.91,.97), clamp(.42+sky*1.4-lamp*.9+grit*.22,0.,1.));
    fogCol = vec3(.62,.76,.88);
    iceA = clamp(body*.82+lamp*.3,0.,.92);
    extra = wet*.07;
    fog *= 1.25;
  }
  if (quieter > .5) iceA *= .84;
  if (bare > .5) { iceA *= .5; fog = 0.; extra = 0.; }
  float fa = clamp(fog+extra*under,0.,1.);
  // Dithered, or so faint a fog falls into bands.
  fa = clamp(fa+(hash(at+.5)-.5)/90.*min(1.,fa*60.),0.,1.);
  vec3 c = iceCol*iceA + fogCol*fa*(1.-iceA);
  float a = iceA + fa*(1.-iceA);
  gl_FragColor = vec4(c, a)*fade;
}`;

/// CSS px to a cell of the warmth map.
const CELL = 6;

export type FrostOptions = {
  dark: () => boolean;
  /// How grown it is at the start, 0 to 1, and seconds from bare to full.
  grown: number;
  fill?: number;
  look?: Look;
};

export class Frost {
  private gl: WebGLRenderingContext | null;
  private plain: { thick: HTMLCanvasElement; born: HTMLCanvasElement } | null = null;
  private u: Record<string, WebGLUniformLocation | null> = {};
  private area = { w: 0, h: 0 };
  private next = { w: 0, h: 0, at: 0 };
  private job: ReturnType<typeof grow> | null = null;
  private ready = false;
  private thawing = false;
  private frames = 0;
  private full = 0;
  private warm = new Float32Array(0);
  private bytes = new Uint8Array(0);
  private cols = 0;
  private rows = 0;
  private warmTex: WebGLTexture | null = null;
  private ice: WebGLTexture[] = [];
  private grown: number;
  private at: { x: number; y: number } | null = null;
  private was: { x: number; y: number } | null = null;
  private light = { x: 0, y: 0, on: 0 };
  private leaving: number | null = null;
  private stale = true;
  private drawn = 0;

  constructor(
    private canvas: HTMLCanvasElement,
    private o: FrostOptions,
  ) {
    const gl = canvas.getContext("webgl", { premultipliedAlpha: true, antialias: false, preserveDrawingBuffer: true });
    this.gl = gl;
    this.grown = o.grown;
    // Mirror's own pictures are taken with no WebGL: a plainer still stands in.
    if (!gl) return;
    const program = gl.createProgram()!;
    for (const [type, src] of [
      [gl.VERTEX_SHADER, VERT],
      [gl.FRAGMENT_SHADER, FRAG],
    ] as const) {
      const sh = gl.createShader(type)!;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(sh) ?? "shader");
      gl.attachShader(program, sh);
    }
    gl.linkProgram(program);
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const p = gl.getAttribLocation(program, "p");
    gl.enableVertexAttribArray(p);
    gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0);
    for (const n of ["thick", "born", "warm", "size", "px", "cursor", "grown", "near", "dark", "fade", "quieter", "bare"])
      this.u[n] = gl.getUniformLocation(program, n);
    this.warmTex = this.texture(2);
  }

  private texture(unit: number) {
    const gl = this.gl!;
    const t = gl.createTexture()!;
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, t);
    for (const [k, v] of [
      [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
      [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ])
      gl.texParameteri(gl.TEXTURE_2D, k, v);
    return t;
  }

  resize(w: number, h: number, scale: number, keep: Keep[]) {
    // Nothing to freeze on a page not laid out yet.
    if (w < 60 || h < 60 || (w === this.area.w && h === this.area.h)) return;
    // Growing it takes a tenth of a second, so a sidebar sliding or a window
    // being dragged stretches the old ice until the size holds still.
    if (w !== this.next.w || h !== this.next.h) this.next = { w, h, at: performance.now() };
    if (this.area.w && performance.now() - this.next.at < 180) return;
    this.area = { w, h };
    this.job = grow(w, h, scale, this.o.look ?? "pane", keep);
    if (this.gl) return;
    let done = this.job.next();
    while (!done.done) done = this.job.next();
    this.job = null;
    this.take(done.value);
  }

  /// The ice is drawn: hand it to the glass.
  private take(ice: { thick: HTMLCanvasElement; born: HTMLCanvasElement }) {
    const { w, h } = this.area;
    this.canvas.width = ice.thick.width;
    this.canvas.height = ice.thick.height;
    this.cols = Math.ceil(w / CELL);
    this.rows = Math.ceil(h / CELL);
    this.warm = new Float32Array(this.cols * this.rows);
    this.bytes = new Uint8Array(this.cols * this.rows);
    this.stale = this.ready = true;
    const gl = this.gl;
    if (!gl) {
      this.plain = ice;
      return;
    }
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    [ice.thick, ice.born].forEach((c, i) => {
      if (this.ice[i]) gl.deleteTexture(this.ice[i]);
      this.ice[i] = this.texture(i);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, c);
    });
    gl.uniform1i(this.u.thick, 0);
    gl.uniform1i(this.u.born, 1);
    gl.uniform1i(this.u.warm, 2);
    gl.uniform2f(this.u.size, w, h);
    gl.uniform2f(this.u.px, 0.75 / w, 0.75 / h);
    gl.uniform1f(this.u.quieter, (this.o.look ?? "pane") === "pane" ? 0 : 1);
    gl.uniform1f(this.u.bare, this.o.look === "trace" ? 1 : 0);
  }

  /// The cursor over the page, in its CSS px, or null once it has left.
  point(at: { x: number; y: number } | null) {
    this.at = at;
    if (!at) this.was = null;
  }

  /// The page is going: it clears from the glass as the task opens.
  leave() {
    this.leaving ??= 0;
  }
  /// Holiday mode is going off: the ice runs back the way it came.
  thaw() {
    this.thawing = true;
  }
  reset(grown: number) {
    this.leaving = null;
    this.thawing = false;
    this.grown = grown;
    this.warm.fill(0);
    this.stale = true;
  }

  /// Runs `seconds` on and draws what changed, or nothing where nothing did.
  step(dt: number) {
    if (this.job) {
      const until = performance.now() + 5;
      let part = this.job.next();
      while (!part.done && performance.now() < until) part = this.job.next();
      if (part.done) {
        this.job = null;
        this.take(part.value);
      }
    }
    if (!this.ready) return;
    this.frames++;
    let all = this.stale;
    if (this.leaving !== null && this.leaving < 0.5) {
      this.leaving += dt;
      all = true;
    }
    if (this.thawing) {
      if (this.grown > 0) all = true;
      this.grown = Math.max(0, this.grown - dt / 0.9);
    } else if (this.grown < 1) {
      // In briskly, then so slowly that eight steps a second look the same as sixty.
      const quick = this.grown < 0.84;
      this.grown = Math.min(1, this.grown + (quick ? dt / 6 : dt / (this.o.fill ?? 90)));
      if (quick || performance.now() - this.full > 125) all = true;
    }

    // Refreezes in about twelve seconds, the bare middle last.
    let [x0, y0, x1, y1] = [this.cols, this.rows, -1, -1];
    for (let j = 0, k = 0; j < this.rows; j++)
      for (let i = 0; i < this.cols; i++, k++)
        if (this.warm[k] > 0) {
          this.warm[k] = Math.max(0, this.warm[k] - dt / 12);
          if (i < x0) x0 = i;
          if (i > x1) x1 = i;
          if (j < y0) y0 = j;
          if (j > y1) y1 = j;
        }

    const on = this.at ? 1 : 0;
    const wasLit = this.light.on > 0.004;
    const before = { ...this.light };
    this.light.on += (on - this.light.on) * Math.min(1, dt * 5);
    if (this.at) {
      const from = this.was ?? this.at;
      const far = Math.hypot(this.at.x - from.x, this.at.y - from.y);
      const n = Math.max(1, Math.ceil(far / 10));
      for (let i = 1; i <= n; i++)
        this.melt(from.x + ((this.at.x - from.x) * i) / n, from.y + ((this.at.y - from.y) * i) / n, far > 0.5 ? 0.3 : dt * 1.6);
      if (!this.was) this.light = { ...this.light, ...this.at };
      this.light.x += (this.at.x - this.light.x) * Math.min(1, dt * 14);
      this.light.y += (this.at.y - this.light.y) * Math.min(1, dt * 14);
      this.was = { ...this.at };
    }

    const trail = x1 >= 0;
    const lit = wasLit || this.light.on > 0.004;
    if (!all && !trail && !lit) return;
    if (!this.gl) {
      if (this.stale || performance.now() - this.drawn > 700) this.draw(null);
      return;
    }
    if (all || (this.o.look ?? "pane") === "pane") return this.draw(null);
    // The cursor's own patch every frame; the trail closing behind it is slow
    // enough to take every fourth.
    const patch = (b: number[], x: number, y: number, r: number) => {
      b[0] = Math.min(b[0], x - r);
      b[1] = Math.min(b[1], y - r);
      b[2] = Math.max(b[2], x + r);
      b[3] = Math.max(b[3], y + r);
    };
    const box = [1e9, 1e9, -1e9, -1e9];
    if (lit) {
      patch(box, before.x, before.y, 232);
      patch(box, this.light.x, this.light.y, 232);
      if (this.at) patch(box, this.at.x, this.at.y, 90);
    }
    if (trail && this.frames % 4 === 0) {
      patch(box, x0 * CELL, y0 * CELL, CELL * 2);
      patch(box, (x1 + 1) * CELL, (y1 + 1) * CELL, CELL * 2);
    }
    if (box[2] > box[0]) this.draw(box);
  }

  private melt(x: number, y: number, heat: number) {
    const R = 74;
    for (let j = Math.max(0, Math.floor((y - R) / CELL)); j <= Math.min(this.rows - 1, Math.ceil((y + R) / CELL)); j++)
      for (let i = Math.max(0, Math.floor((x - R) / CELL)); i <= Math.min(this.cols - 1, Math.ceil((x + R) / CELL)); i++) {
        const d = Math.hypot((i + 0.5) * CELL - x, (j + 0.5) * CELL - y) / R;
        if (d >= 1) continue;
        const k = j * this.cols + i;
        const most = (1 - d * d) ** 1.5;
        // Up to what this distance can reach, so standing still never spreads.
        if (this.warm[k] < most) this.warm[k] = Math.min(most, this.warm[k] + heat * (1 - d * d));
      }
  }

  /// `box` is the part to redraw, as left, top, right and bottom, or all of it.
  private draw(box: number[] | null) {
    this.stale = false;
    if (!box) this.full = performance.now();
    this.drawn = performance.now();
    const gl = this.gl;
    if (!gl) return this.drawPlain();
    for (let i = 0; i < this.warm.length; i++) this.bytes[i] = this.warm[i] * 255;
    gl.activeTexture(gl.TEXTURE2);
    gl.bindTexture(gl.TEXTURE_2D, this.warmTex);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.ALPHA, this.cols, this.rows, 0, gl.ALPHA, gl.UNSIGNED_BYTE, this.bytes);
    gl.uniform1f(this.u.grown, this.grown);
    gl.uniform2f(this.u.cursor, this.light.x, this.light.y);
    gl.uniform1f(this.u.near, this.light.on);
    gl.uniform1f(this.u.dark, this.o.dark() ? 1 : 0);
    gl.uniform1f(this.u.fade, this.leaving === null ? 1 : Math.max(0, 1 - this.leaving / 0.5));
    if (box) {
      const k = this.canvas.width / this.area.w;
      const [l, t] = [Math.max(0, Math.floor(box[0] * k)), Math.max(0, Math.floor(box[1] * k))];
      const [r, b] = [Math.min(this.canvas.width, Math.ceil(box[2] * k)), Math.min(this.canvas.height, Math.ceil(box[3] * k))];
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(l, this.canvas.height - b, Math.max(0, r - l), Math.max(0, b - t));
    } else gl.disable(gl.SCISSOR_TEST);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /// The same ice with a soft-edged clearing and no light on it.
  private drawPlain() {
    if (!this.plain) return;
    const { thick, born } = this.plain;
    const { width: W, height: H } = this.canvas;
    const c = this.canvas.getContext("2d")!;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.globalCompositeOperation = "source-over";
    c.globalAlpha = 1;
    const ice = thick.getContext("2d")!.getImageData(0, 0, W, H);
    const age = born.getContext("2d")!.getImageData(0, 0, W, H).data;
    const dark = this.o.dark();
    for (let i = 0; i < ice.data.length; i += 4) {
      const d = ice.data[i + 3] / 255;
      const at = i / 4;
      const x = at % W;
      const y = (at - x) / W;
      const w = this.warm[Math.min(this.rows - 1, Math.floor(((y + 0.5) / H) * this.rows)) * this.cols + Math.floor(((x + 0.5) / W) * this.cols)] ?? 0;
      const here = d * smooth(-0.012, 0.035, this.grown * 1.03 - w * 1.12 - age[i] / 255);
      const k = this.area.w / W / 110;
      const rim = 1 - (1 - Math.exp(-Math.min(x, W - x) * k)) * (1 - Math.exp(-Math.min(y, H - y) * k));
      const bare = this.o.look === "trace";
      const soft = bare || this.o.look === "window";
      const under = soft ? smooth(0, 170, y / (W / this.area.w)) * 0.6 : 1;
      const fog = bare ? 0 : Math.max(0, under * (0.035 + 0.14 * rim) * (1 - smooth(0.04, 0.5, w)) * (dark ? 1 : 1.25) + ((Math.random() - 0.5) / 90) * under);
      const a = here * (dark ? 0.78 : 0.8) * (soft ? 0.84 : 1) * (bare ? 0.5 : 1);
      const all = a + fog * (1 - a);
      const lit = 0.16 + here * 0.7;
      const from = dark ? [107, 158, 204] : [140, 176, 214];
      const to = dark ? [240, 250, 255] : [212, 232, 247];
      const mist = dark ? [143, 184, 219] : [158, 194, 224];
      for (let n = 0; n < 3; n++)
        ice.data[i + n] = all ? ((from[n] + (to[n] - from[n]) * lit) * a + mist[n] * fog * (1 - a)) / all : 0;
      ice.data[i + 3] = all * 255;
    }
    c.putImageData(ice, 0, 0);
  }

  /// The theme changed under it.
  touch() {
    this.stale = true;
  }
}
