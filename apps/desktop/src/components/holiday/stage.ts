/// Draws the living scene: one WebGL canvas over the page's card, every part of
/// the picture a piece of one atlas. It holds no motion of its own; `World`
/// says where each part is. All places here are CSS px from the bottom left.

/// How far past the words the scene comes back to full, in CSS px.
const CALM = 46;
export const MAX_LAMPS = 24;

const COMMON = `#version 300 es
precision highp float;
uniform vec2 page;
uniform vec4 words;
float calm(vec2 p){ vec2 d = max(max(words.xy-p, p-words.xy-words.zw), 0.); return .14 + .86*min(1., length(d)/${CALM}.); }
`;

const PART_VERT = `${COMMON}
in vec2 q;
uniform vec4 rect, uv, bend, spin;
uniform vec3 wag;
uniform vec2 push;
out vec2 t, on, at;
void main(){
  vec2 p = rect.xy + q*rect.zw;
  vec2 d = p - spin.xy;
  p = spin.xy + vec2(d.x*spin.w - d.y*spin.z, d.x*spin.z + d.y*spin.w);
  on = p;
  // Rooted at its foot, it gives more the higher up.
  float h = max(0., (p.y-bend.x)/bend.y);
  float b = pow(h, bend.w);
  p.x += bend.z*b + wag.x*h*sin(h*wag.z + wag.y);
  p.y -= abs(bend.z)*.14*b*step(1.01, bend.w);
  p += push;
  at = p;
  t = mix(uv.xy, uv.zw, vec2(q.x, 1.-q.y));
  gl_Position = vec4(p/page*2.-1., 0., 1.);
}`;

const PART_FRAG = `${COMMON}
in vec2 t, on, at;
uniform sampler2D atlas;
uniform vec2 off;                 // from the lit tree to the same one unlit
uniform vec3 lamps[${MAX_LAMPS}]; // x, y, how bright
uniform int count;
out vec4 c;
void main(){
  c = texture(atlas, t);
  if (count > 0) {
    // Each spot takes its light from the lamps around it, the nearest most.
    vec4 dim = texture(atlas, t+off);
    float sum = 0., all = 0.;
    for (int i = 0; i < count; i++) {
      vec2 d = on - lamps[i].xy;
      float w = 1./(dot(d,d)+14.); w *= w;
      all += w; sum += w*lamps[i].z;
    }
    c = vec4(max(dim.rgb + (c.rgb-dim.rgb)*(sum/all), 0.), max(c.a, dim.a));
    c.rgb = min(c.rgb, c.a);
  }
  c *= calm(at);
}`;

const HEAD_FRAG = `${COMMON}
in vec2 t, on, at;
uniform sampler2D atlas;
uniform vec4 from[4];   // each picture's box in the atlas
uniform vec3 turn[4];   // how much of it, and how far short of the turn it is
uniform vec2 mid, half_; // the head's middle, and half the box, in radii
uniform float radius, shut;
uniform vec2 eyes[2];
out vec4 c;
void main(){
  vec2 p = (on-mid)/radius;
  for (int i = 0; i < 2; i++) {
    vec2 d = p-eyes[i];
    float m = 1.-smoothstep(.13,.24,length(d));
    p.y += clamp(d.y*shut*9., -.2, .2)*m;
  }
  c = vec4(0.);
  for (int i = 0; i < 4; i++) {
    vec2 s = p;
    float r = dot(p,p);
    if (r < 1.) {
      // The face lies on a ball, so what is left of the turn is turned there.
      float z = sqrt(1.-r);
      s.x = p.x*cos(turn[i].y) - z*sin(turn[i].y);
      s.y = p.y*cos(turn[i].z) - z*sin(turn[i].z);
    }
    vec2 u = clamp(s/half_*.5+.5, .002, .998);
    c += texture(atlas, mix(from[i].xy, from[i].zw, vec2(u.x, 1.-u.y)))*turn[i].x;
  }
  c *= calm(at);
}`;

const GROUND_FRAG = `${COMMON}
in vec2 t, on, at;
uniform sampler2D atlas, trail;
uniform vec2 span;      // the trail's own size in CSS px
uniform vec3 seam;      // where the halves meet, how softly, and which this is
uniform float night, trod;
out vec4 c;
float hash(vec2 p){ p = fract(p*vec2(123.34, 456.21)); p += dot(p, p+45.32); return fract(p.x*p.y); }
float soft(vec2 p){ vec2 i=floor(p), f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x), mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x), f.y); }
float deep(vec2 p){ return texture(trail, p/span).r; }
void main(){
  c = texture(atlas, t);
  if (trod > 0.) {
    vec2 p = on + (vec2(soft(on/3.1), soft(on/3.1+7.))-.5)*3.4;
    float h = deep(p);
    if (h > .004) {
      vec2 slope = vec2(deep(p-vec2(1.6,0.))-deep(p+vec2(1.6,0.)), deep(p-vec2(0.,1.3))-deep(p+vec2(0.,1.3)));
      // Pushed up along both sides, and lit from the left as the drifts are.
      float bank = smoothstep(.02,.16,h)*(1.-smoothstep(.16,.42,h));
      float in_ = smoothstep(.2,.8,h);
      float lit = dot(slope, vec2(-.75,.66))*(night > .5 ? 1.15 : .75);
      vec3 shade = night > .5 ? vec3(.62,.70,.86) : vec3(.74,.81,.93);
      c.rgb *= mix(vec3(1.), shade, in_*.85);
      c.rgb += c.a*(lit*.55 + bank*(night > .5 ? .13 : .07))*(.8+.4*soft(on/1.2));
      c.rgb = clamp(c.rgb, 0., c.a);
    }
  }
  float edge = smoothstep(seam.x-seam.y, seam.x+seam.y, on.x);
  float k = calm(at);
  // The right half goes over the left, so the left gives way by what is then
  // still seen of it, or a thinned page shows where they meet.
  c *= seam.z > .5 ? k*edge : k*(1.-edge)/max(1.-k*edge, 1e-4);
}`;

const DOT_VERT = `${COMMON}
in vec4 a;   // x, y, across, how much
in vec4 tone; // colour, and 1 for light, 2 for haze
uniform float scale;
out vec4 k;
out float add;
void main(){
  gl_Position = vec4(a.xy/page*2.-1., 0., 1.);
  gl_PointSize = a.z*scale;
  k = vec4(tone.rgb, a.w*calm(a.xy));
  add = tone.a;
}`;
const DOT_FRAG = `${COMMON}
in vec4 k;
in float add;
uniform float night;
out vec4 c;
void main(){
  float r = length(gl_PointCoord-.5)*2.;
  float flake = 1.-smoothstep(.38,1.,r);
  float glow = pow(max(0.,1.-r), 2.4);
  float a = k.a*mix(flake, glow, min(add, 1.));
  // Light adds to a dark page and lies over a white one.
  c = vec4(k.rgb*a, add > 1.5 ? a : a*mix(1., 1.-night, add));
}`;

type Program = { p: WebGLProgram; u: Record<string, WebGLUniformLocation | null> };
/// A part's box in the atlas px, and its bottom left in the scene.
export type Cut = [number, number, number, number, number, number];
export type Rect = { x: number; y: number; w: number; h: number };
export type Pose = {
  push: [number, number];
  /// Its foot, its height, how far its top leans and how that grows.
  bend: [number, number, number, number];
  wag?: [number, number, number];
  /// About a point, in radians.
  spin?: [number, number, number];
};

const ROWS = 16;

export class Stage {
  private gl: WebGL2RenderingContext;
  private part: Program;
  private head: Program;
  private ground: Program;
  private dots: Program;
  private strip: WebGLVertexArrayObject;
  private cloud: WebGLVertexArrayObject;
  private cloudData: WebGLBuffer;
  private atlas: WebGLTexture;
  private trail: WebGLTexture;
  private trailSize = "";
  private now: Program | null = null;
  private w = 0;
  private h = 0;
  private scale = 1;
  private night = true;
  private sheet = { w: 1, h: 1 };
  ready = false;

  /// Null where the machine has no WebGL2 of its own to give.
  static on(canvas: HTMLCanvasElement): Stage | null {
    const gl = canvas.getContext("webgl2", { premultipliedAlpha: true, antialias: false, alpha: true, failIfMajorPerformanceCaveat: true });
    return gl && new Stage(canvas, gl);
  }

  private constructor(
    readonly canvas: HTMLCanvasElement,
    gl: WebGL2RenderingContext,
  ) {
    this.gl = gl;
    this.part = this.program(PART_VERT, PART_FRAG, ["q"]);
    this.head = this.program(PART_VERT, HEAD_FRAG, ["q"]);
    this.ground = this.program(PART_VERT, GROUND_FRAG, ["q"]);
    this.dots = this.program(DOT_VERT, DOT_FRAG, ["a", "tone"]);

    const strip: number[] = [];
    for (let i = 0; i <= ROWS; i++) strip.push(0, i / ROWS, 1, i / ROWS);
    this.strip = gl.createVertexArray()!;
    gl.bindVertexArray(this.strip);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(strip), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    this.cloud = gl.createVertexArray()!;
    gl.bindVertexArray(this.cloud);
    this.cloudData = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.cloudData);
    for (const i of [0, 1]) {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i, 4, gl.FLOAT, false, 32, i * 16);
    }

    this.atlas = this.texture(0);
    this.trail = this.texture(1);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  }

  private program(vert: string, frag: string, names: string[]): Program {
    const { gl } = this;
    const p = gl.createProgram()!;
    for (const [type, src] of [[gl.VERTEX_SHADER, vert], [gl.FRAGMENT_SHADER, frag]] as const) {
      const sh = gl.createShader(type)!;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      gl.attachShader(p, sh);
    }
    names.forEach((name, i) => gl.bindAttribLocation(p, i, name));
    gl.linkProgram(p);
    if (import.meta.env.DEV && !gl.getProgramParameter(p, gl.LINK_STATUS))
      console.error(gl.getProgramInfoLog(p), ...(gl.getAttachedShaders(p) ?? []).map((s) => gl.getShaderInfoLog(s)));
    const u: Program["u"] = {};
    const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS) as number;
    for (let i = 0; i < n; i++) {
      const name = gl.getActiveUniform(p, i)!.name.replace("[0]", "");
      u[name] = gl.getUniformLocation(p, name);
    }
    return { p, u };
  }

  private texture(unit: number) {
    const { gl } = this;
    const t = gl.createTexture()!;
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, unit ? gl.LINEAR : gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return t;
  }

  /// The picture for the mode on screen.
  load(img: ImageBitmap | HTMLImageElement, night: boolean) {
    const { gl } = this;
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.atlas);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
    // Parts lie a few px apart: smaller than this and they would run together.
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, 2);
    gl.generateMipmap(gl.TEXTURE_2D);
    this.sheet = { w: img.width, h: img.height };
    this.night = night;
    this.ready = true;
  }

  resize(w: number, h: number, scale: number) {
    this.w = w;
    this.h = h;
    this.scale = scale;
    this.canvas.width = Math.round(w * scale);
    this.canvas.height = Math.round(h * scale);
  }

  begin(words: Rect | null) {
    const { gl } = this;
    this.now = null;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const box = words ? [words.x, words.y, words.w, words.h] : [-9999, -9999, 0, 0];
    for (const { p, u } of [this.part, this.head, this.ground, this.dots]) {
      gl.useProgram(p);
      gl.uniform2f(u.page, this.w, this.h);
      gl.uniform4fv(u.words, box);
      if (u.atlas) gl.uniform1i(u.atlas, 0);
      if (u.trail) gl.uniform1i(u.trail, 1);
      if (u.night) gl.uniform1f(u.night, this.night ? 1 : 0);
      if (u.scale) gl.uniform1f(u.scale, this.scale);
    }
  }

  private use(program: Program) {
    if (this.now === program) return program.u;
    this.now = program;
    this.gl.useProgram(program.p);
    this.gl.bindVertexArray(program === this.dots ? this.cloud : this.strip);
    return program.u;
  }

  private uv([x, y, w, h]: Cut) {
    const s = this.sheet;
    return [x / s.w, y / s.h, (x + w) / s.w, (y + h) / s.h];
  }

  private place(u: Program["u"], cut: Cut, r: Rect, pose: Pose) {
    const { gl } = this;
    gl.uniform4f(u.rect, r.x, r.y, r.w, r.h);
    gl.uniform4fv(u.uv, this.uv(cut));
    gl.uniform4fv(u.bend, pose.bend);
    gl.uniform3fv(u.wag, pose.wag ?? [0, 0, 0]);
    const [x, y, a] = pose.spin ?? [0, 0, 0];
    gl.uniform4f(u.spin, x, y, Math.sin(a), Math.cos(a));
    gl.uniform2fv(u.push, pose.push);
  }
  private go() {
    this.gl.drawArrays(this.gl.TRIANGLE_STRIP, 0, (ROWS + 1) * 2);
  }

  /// One part. `lit` is a dressed tree's lamps, with the same tree unlit.
  draw(cut: Cut, r: Rect, pose: Pose, lit?: { off: Cut; lamps: Float32Array; count: number }) {
    const { gl } = this;
    const u = this.use(this.part);
    this.place(u, cut, r, pose);
    gl.uniform1i(u.count, lit?.count ?? 0);
    if (lit) {
      gl.uniform2f(u.off, (lit.off[0] - cut[0]) / this.sheet.w, (lit.off[1] - cut[1]) / this.sheet.h);
      gl.uniform3fv(u.lamps, lit.lamps);
    }
    this.go();
  }

  /// A head part way between the four pictures nearest its turn.
  drawHead(cuts: Cut[], turns: number[], r: Rect, pose: Pose, face: { x: number; y: number; r: number; shut: number; eyes: number[] }) {
    const { gl } = this;
    const u = this.use(this.head);
    this.place(u, cuts[0], r, pose);
    gl.uniform4fv(u.from, cuts.flatMap((c) => this.uv(c)));
    gl.uniform3fv(u.turn, turns);
    gl.uniform2f(u.mid, face.x, face.y);
    gl.uniform1f(u.radius, face.r);
    gl.uniform2f(u.half_, r.w / 2 / face.r, r.h / 2 / face.r);
    gl.uniform1f(u.shut, face.shut);
    gl.uniform2fv(u.eyes, face.eyes);
    this.go();
  }

  /// Half the ground: `lean` slides it more at the front than at the back.
  drawGround(cut: Cut, r: Rect, lean: { front: number; back: number; high: number }, seam: [number, number, number], trail: { w: number; h: number; on: boolean }) {
    const { gl } = this;
    const u = this.use(this.ground);
    this.place(u, cut, r, { push: [lean.front, 0], bend: [0, lean.high, lean.back - lean.front, 1] });
    gl.uniform3fv(u.seam, seam);
    gl.uniform2f(u.span, trail.w, trail.h);
    gl.uniform1f(u.trod, trail.on ? 1 : 0);
    this.go();
  }

  /// How deep the snow is trodden, a byte a cell, bottom row first.
  tread(cells: Uint8Array, cols: number, rows: number) {
    const { gl } = this;
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.trail);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    const size = `${cols}x${rows}`;
    if (size === this.trailSize) gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, cols, rows, gl.RED, gl.UNSIGNED_BYTE, cells);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, cols, rows, 0, gl.RED, gl.UNSIGNED_BYTE, cells);
    this.trailSize = size;
  }

  /// Flakes and glows, eight numbers each.
  drawDots(data: Float32Array, count: number) {
    if (!count) return;
    const { gl } = this;
    this.use(this.dots);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.cloudData);
    gl.bufferData(gl.ARRAY_BUFFER, data.subarray(0, count * 8), gl.DYNAMIC_DRAW);
    gl.drawArrays(gl.POINTS, 0, count);
  }

  /// Hands the GPU's memory back now: a browser keeps only a few contexts.
  dispose() {
    this.gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
