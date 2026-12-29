// The Christmas scene, drawn whole in one pass: `stage.ts`'s four programs and
// `rime.ts`'s one, over the frame `stage.rs` wrote down. Places are points from
// the page's bottom left, colours are premultiplied sRGB.

const ROW = 512;
const SQUARE = 32.0;
const SQUARES = 64;

var<private> night: f32;
var<private> per: f32;
var<private> lod: f32;
var<private> whole: vec2<f32>;
var<private> words: vec4<f32>;

// The textures hold plain bytes, which the sampler took for sRGB.
fn bits(i: i32) -> u32 {
  let at = vec2<i32>(u_rune.tex[1].atlas_uv.xy) + vec2<i32>(i % ROW, i / ROW);
  let t = textureLoad(t_tex1, at, 0);
  let c = vec3<u32>(round(rune_linear_to_srgb(t.rgb) * 255.0));
  return c.x | (c.y << 8u) | (c.z << 16u) | (u32(round(t.a * 255.0)) << 24u);
}
fn num(i: i32) -> f32 { return bitcast<f32>(bits(i)); }
fn two(i: i32) -> vec2<f32> { return vec2<f32>(num(i), num(i + 1)); }
fn four(i: i32) -> vec4<f32> { return vec4<f32>(num(i), num(i + 1), num(i + 2), num(i + 3)); }

fn calm(p: vec2<f32>) -> f32 {
  let d = max(max(words.xy - p, p - words.xy - words.zw), vec2<f32>(0.0));
  return 0.14 + 0.86 * min(1.0, length(d) / 46.0);
}

fn size_of(t: vec2<f32>, n: i32) -> vec4<f32> {
  var from = vec2<f32>(0.0);
  var size = whole;
  var at = t;
  if (n == 1) {
    size = floor(whole / 2.0);
    from = vec2<f32>(0.0, whole.y + 4.0);
    at = t / 2.0;
  } else if (n == 2) {
    size = floor(floor(whole / 2.0) / 2.0);
    from = vec2<f32>(floor(whole.x / 2.0) + 4.0, whole.y + 4.0);
    at = t / 4.0;
  }
  let on = u_rune.tex[0].atlas_uv.xy + from + clamp(at, vec2<f32>(0.5), size - 0.5);
  return textureSampleLevel(t_tex0, s_src, on / vec2<f32>(textureDimensions(t_tex0)), 0.0);
}
// The sheet at `t`, in its own px, between its two nearest sizes.
fn sheet(t: vec2<f32>) -> vec4<f32> {
  let n = i32(floor(lod));
  let f = lod - floor(lod);
  let c = size_of(t, n);
  if (f == 0.0) { return c; }
  return mix(c, size_of(t, n + 1), f);
}
fn mark(at: vec2<f32>, from: vec2<f32>, size: vec2<f32>) -> f32 {
  let on = u_rune.tex[2].atlas_uv.xy + from + clamp(at, vec2<f32>(0.5), size - 0.5);
  return textureSampleLevel(t_tex2, s_src, on / vec2<f32>(textureDimensions(t_tex2)), 0.0).a;
}

fn hash(q: vec2<f32>) -> f32 {
  var p = fract(q * vec2<f32>(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
fn soft(p: vec2<f32>) -> f32 {
  let i = floor(p);
  var f = fract(p);
  f = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), f.x),
             mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), f.x), f.y);
}

fn dot_at(i: i32, at: vec2<f32>) -> vec4<f32> {
  let mid = two(i);
  let said = bits(i + 2);
  let size = f32(said & 0xffffu) / 65535.0 * 1024.0;
  let r = length(at - mid) * 2.0 / size;
  if (r >= 1.0) { return vec4<f32>(0.0); }
  let tone = bits(i + 3);
  let rgb = vec3<f32>(vec3<u32>(tone & 255u, (tone >> 8u) & 255u, (tone >> 16u) & 255u)) / 255.0;
  let add = f32(tone >> 24u);
  let flake = 1.0 - smoothstep(0.38, 1.0, r);
  let glow = pow(1.0 - r, 2.4);
  let a = f32(said >> 16u) / 65535.0 * calm(mid) * mix(flake, glow, min(add, 1.0));
  // Light adds to a dark page and lies over a white one.
  if (add > 1.5) { return vec4<f32>(rgb * a, a); }
  return vec4<f32>(rgb * a, a * mix(1.0, 1.0 - night, add));
}

fn deep(p: vec2<f32>, size: vec2<f32>) -> f32 {
  return mark(p / 3.0, vec2<f32>(0.0), size);
}
fn ground_at(i: i32, at: vec2<f32>) -> vec4<f32> {
  let rect = four(i);
  let lean = four(8);
  let on = vec2<f32>(at.x - lean.x - (lean.y - lean.x) * max(0.0, at.y / lean.z), at.y);
  let q = (on - rect.xy) / rect.zw;
  if (any(q < vec2<f32>(0.0)) || any(q > vec2<f32>(1.0))) { return vec4<f32>(0.0); }
  var c = sheet(two(i + 4) + vec2<f32>(q.x, 1.0 - q.y) * rect.zw * per);
  if (lean.w > 0.0) {
    let size = two(14);
    let p = on + (vec2<f32>(soft(on / 3.1), soft(on / 3.1 + 7.0)) - 0.5) * 3.4;
    let h = deep(p, size);
    if (h > 0.004) {
      let x = vec2<f32>(1.6, 0.0);
      let y = vec2<f32>(0.0, 1.3);
      let slope = vec2<f32>(deep(p - x, size) - deep(p + x, size), deep(p - y, size) - deep(p + y, size));
      // Pushed up along both sides, and lit from the left as the drifts are.
      let bank = smoothstep(0.02, 0.16, h) * (1.0 - smoothstep(0.16, 0.42, h));
      let inside = smoothstep(0.2, 0.8, h);
      let lit = dot(slope, vec2<f32>(-0.75, 0.66)) * select(0.75, 1.15, night > 0.5);
      let shade = select(vec3<f32>(0.74, 0.81, 0.93), vec3<f32>(0.62, 0.70, 0.86), night > 0.5);
      var rgb = c.rgb * mix(vec3<f32>(1.0), shade, inside * 0.85);
      rgb += c.a * (lit * 0.55 + bank * select(0.07, 0.13, night > 0.5)) * (0.8 + 0.4 * soft(on / 1.2));
      c = vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(c.a)), c.a);
    }
  }
  let seam = two(12);
  let edge = smoothstep(seam.x - seam.y, seam.x + seam.y, on.x);
  let k = calm(at);
  // The right half goes over the left, so the left gives way by what is then
  // still seen of it, or a thinned page shows where they meet.
  if (num(i + 6) > 0.5) { return c * k * edge; }
  return c * k * (1.0 - edge) / max(1.0 - k * edge, 1e-4);
}

fn part_at(i: i32, at: vec2<f32>) -> vec4<f32> {
  let rect = four(i);
  let push = two(i + 6);
  let bend = four(i + 8);
  let wag = vec3<f32>(num(i + 12), num(i + 13), num(i + 14));
  let spin = four(i + 15);
  // Back the way the part was posed: not pushed, not bent, not turned.
  let p = at - push;
  var y = p.y;
  var b = 0.0;
  if (bend.w > 1.01) {
    for (var n = 0; n < 3; n++) {
      b = pow(max(0.0, (y - bend.x) / bend.y), bend.w);
      y = p.y + abs(bend.z) * 0.14 * b;
    }
  }
  let h = max(0.0, (y - bend.x) / bend.y);
  if (bend.w <= 1.01) { b = h; }
  let on = vec2<f32>(p.x - bend.z * b - wag.x * h * sin(h * wag.z + wag.y), y);
  let d = on - spin.xy;
  let q = (spin.xy + vec2<f32>(d.x * spin.w + d.y * spin.z, d.y * spin.w - d.x * spin.z) - rect.xy) / rect.zw;
  if (any(q < vec2<f32>(0.0)) || any(q > vec2<f32>(1.0))) { return vec4<f32>(0.0); }
  let t = two(i + 4) + vec2<f32>(q.x, 1.0 - q.y) * rect.zw * per;
  var c = sheet(t);
  let count = i32(num(i + 19));
  if (count > 0) {
    // Each spot takes its light from the lamps around it, the nearest most.
    let dim = sheet(t + two(i + 20));
    if (c.a + dim.a > 0.0) {
      var sum = 0.0;
      var all = 0.0;
      for (var n = 0; n < count; n++) {
        let lamp = i + 22 + n * 3;
        let away = on - two(lamp);
        var w = 1.0 / (dot(away, away) + 14.0);
        w *= w;
        all += w;
        sum += w * num(lamp + 2);
      }
      let a = max(c.a, dim.a);
      c = vec4<f32>(min(max(dim.rgb + (c.rgb - dim.rgb) * (sum / all), vec3<f32>(0.0)), vec3<f32>(a)), a);
    }
  }
  return c * calm(at);
}

fn head_at(i: i32, at: vec2<f32>) -> vec4<f32> {
  let rect = four(i);
  let push = two(i + 4);
  let bend = four(i + 6);
  let y = at.y - push.y;
  let on = vec2<f32>(at.x - push.x - bend.z * max(0.0, (y - bend.x) / bend.y), y);
  let q = (on - rect.xy) / rect.zw;
  if (any(q < vec2<f32>(0.0)) || any(q > vec2<f32>(1.0))) { return vec4<f32>(0.0); }
  let radius = num(i + 12);
  let shut = num(i + 13);
  let half = rect.zw / 2.0 / radius;
  var p = (on - two(i + 10)) / radius;
  for (var n = 0; n < 2; n++) {
    let d = p - two(i + 14 + n * 2);
    let m = 1.0 - smoothstep(0.13, 0.24, length(d));
    p.y += clamp(d.y * shut * 9.0, -0.2, 0.2) * m;
  }
  let r = dot(p, p);
  var c = vec4<f32>(0.0);
  for (var n = 0; n < 4; n++) {
    let from = i + 18 + n * 7;
    let much = num(from + 4);
    if (much <= 0.0) { continue; }
    var s = p;
    if (r < 1.0) {
      // The face lies on a ball, so what is left of the turn is turned there.
      let z = sqrt(1.0 - r);
      let turn = two(from + 5);
      s = p * cos(turn) - z * sin(turn);
    }
    let u = clamp(s / half * 0.5 + 0.5, vec2<f32>(0.002), vec2<f32>(0.998));
    c += sheet(two(from) + vec2<f32>(u.x, 1.0 - u.y) * two(from + 2)) * much;
  }
  return c * calm(at);
}

const CORNER = vec2<f32>(340.0, 260.0);
const WARM = vec2<f32>(57.0, 44.0);

// The frost at `at`, in points from its corner's top left.
fn frost_at(at: vec2<f32>) -> vec4<f32> {
  let grown = num(20);
  let near = num(21);
  let ice = u_rune.tex[3].atlas_uv.xy + clamp(at * 2.0, vec2<f32>(0.5), CORNER * 2.0 - 0.5);
  let t = textureSampleLevel(t_tex3, s_src, ice / vec2<f32>(textureDimensions(t_tex3)), 0.0);
  let b = t.r;
  let born = t.g;
  let w = mark(at / CORNER * WARM, vec2<f32>(0.0, num(15) + 1.0), WARM);

  var open = 1.0;
  var kept = 0.0;
  for (var i = 0; i < 2; i++) {
    let keep = four(24 + i * 5);
    let o = max(max(keep.xy - at, at - keep.xy - keep.zw), vec2<f32>(0.0));
    open *= smoothstep(2.0, num(28 + i * 5), length(o));
    if (i == 0) { kept = length(o); }
  }
  // Behind the words it thins as the snow does.
  let calm = 0.16 + 0.84 * min(1.0, kept / 46.0);

  // The corner, held longest along the two edges.
  let c = vec2<f32>(at.x / 215.0, (CORNER.y - at.y) / 165.0);
  let cover = 1.0 - pow(c.x, 0.56) - pow(c.y, 0.56) + (soft(at / 19.0) - 0.5) * 0.34;
  let cold = cover * grown * 1.5 - w * 1.7;
  var corner = smoothstep(0.0, 0.16, cold - born * 0.62) * smoothstep(-0.05, 0.6, cover);

  // The path: bare while it is warm, then the grains grow in, then they go.
  // Never an even band: it creeps out in tongues and lies thinner in places.
  let tongue = soft(at / 15.0) * 0.62 + soft(at / 5.5 + 9.0) * 0.38;
  let skin = smoothstep(0.0, 0.3, w - tongue * 0.42) * (0.4 + 0.75 * smoothstep(0.25, 0.8, soft(at / 37.0 + 4.0)));
  let rough = w + (tongue - 0.5) * 0.34 * smoothstep(0.0, 0.2, w);
  let back = 1.0 - smoothstep(0.16, 0.8, rough);
  let path = smoothstep(0.0, 0.14, back * 1.15 - born) * skin * open * grown;

  let to = two(22) - at;
  let reach = exp(-dot(to, to) / (2.0 * 120.0 * 120.0)) * near;
  // Grains tilted the right way flash as the light goes by.
  let glint = smoothstep(0.62, 0.95, b) * reach;

  // Milk under the needles, grained as fine as the screen shows.
  let grain = 0.75 + 0.5 * hash(floor(at * 2.0));
  let melted = smoothstep(0.0, 0.5, w);
  let mist = pow(smoothstep(-0.1, 1.0, cover * grown), 1.4) * (1.0 - melted) * grain * calm;
  let breath = skin * (1.0 - smoothstep(0.2, 0.7, rough)) * open * grown * grain;
  corner *= calm;
  var a = mist * (0.27 + 0.16 * b) + corner * b * 0.5 + path * b * (0.36 + 0.3 * reach) + breath * 0.075
        + max(corner, path) * glint * 0.4;
  var col = mix(vec3<f32>(0.60, 0.74, 0.88), vec3<f32>(0.36, 0.54, 0.76), clamp(b + glint * 0.5, 0.0, 1.0));
  if (night > 0.5) {
    col = mix(vec3<f32>(0.60, 0.72, 0.84), vec3<f32>(0.95, 0.98, 1.0), clamp(b * 1.1 + glint, 0.0, 1.0));
  }
  a = clamp(a * select(0.9, 1.0, night > 0.5), 0.0, 0.9);
  return vec4<f32>(col * a, a);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
  let fade = num(0);
  if (fade <= 0.0) { return vec4<f32>(0.0); }
  let at = vec2<f32>(in.uv.x, 1.0 - in.uv.y) * u_rune.size;
  night = num(1);
  words = four(4);
  whole = two(16);
  var c = vec4<f32>(0.0);
  if (whole.x > 0.0) {
    per = num(3);
    lod = num(18);
    let square = vec2<i32>(at / SQUARE);
    let said = bits(SQUARES + square.y * i32(num(2)) + square.x);
    let first = i32(said >> 8u);
    let count = i32(said & 255u);
    for (var n = 0; n < count; n++) {
      let item = bits(first + n);
      let i = i32(item & 0x0fffffffu);
      var s = vec4<f32>(0.0);
      switch (item >> 28u) {
        case 0u: { s = dot_at(i, at); }
        case 1u: { s = ground_at(i, at); }
        case 2u: { s = part_at(i, at); }
        default: { s = head_at(i, at); }
      }
      c = min(s + c * (1.0 - s.a), vec4<f32>(1.0));
    }
  }
  night = num(19) - 1.0;
  if (night > -0.5 && at.x < CORNER.x && at.y < CORNER.y) {
    let p = vec2<f32>(at.x, CORNER.y - at.y);
    var s = vec4<f32>(0.0);
    if (u_rune.scale >= 2.0) {
      s = frost_at(p);
    } else {
      // Its grain is finer than a 1x screen, so it is drawn at 2x there too.
      for (var n = 0; n < 4; n++) {
        s += frost_at(p + (vec2<f32>(f32(n & 1), f32(n >> 1u)) - 0.5) * 0.5) / 4.0;
      }
    }
    c = s + c * (1.0 - s.a);
  }
  return c * fade;
}
