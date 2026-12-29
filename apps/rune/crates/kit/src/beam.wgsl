// `border-beam`'s `line` preset (MIT, Jakub Antalik), layer for layer. Lengths are CSS
// px of the box before `stretch` widens it, y down from the box's top.
//
// params[0] opacity, width, height, second spike      (the voice beam's, live)
// params[1] stretch, light, brightness, 1 where the clock drives the travel
// params[2] the mask: solid to, gone by (shares of the height, from the edge),
//           then gone at, solid from (px in from each side); for `fs_page`, the
//           px up from the element's foot it rises from, and those hidden above that
// params[3] 1 flips it onto the top edge; empty px past the lit edge;
//           then the box `fs_page` draws the beam in before widening it
// params[4] `fs_page`: its top's height at the far left, tallest, dip and right (live)
// params[5] `fs_page`: where the tallest and the dip are, the ripple's phase and depth (live)

struct Beam { x: f32, w: f32, h: f32, spike: f32, spike2: f32, a: f32 };

fn ease(t: f32) -> f32 { return t * t * (3.0 - 2.0 * t); }
fn turn(period: f32) -> f32 { return u_rune.time / period; }

// A keyframe track played `alternate`: where in its 0..1 run it is now.
fn there_and_back(period: f32) -> f32 {
    let t = turn(period);
    let f = fract(t);
    return select(f, 1.0 - f, (i32(floor(t)) & 1) == 1);
}
fn quarters(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    let at = t * 4.0;
    let f = ease(fract(at));
    if (at < 1.0) { return mix(a, b, f); }
    if (at < 2.0) { return mix(b, c, f); }
    if (at < 3.0) { return mix(c, d, f); }
    return mix(d, a, f);
}
fn travel(t: f32) -> vec2<f32> {
    // Mirrored about the middle, so half the table is enough.
    let m = min(t, 1.0 - t) * 10.0;
    var k = array<vec2<f32>, 6>(
        vec2(0.06, 0.5), vec2(0.15, 0.8), vec2(0.25, 1.1),
        vec2(0.35, 1.3), vec2(0.44, 1.45), vec2(0.5, 1.5));
    let i = min(i32(floor(m)), 4);
    let at = mix(k[i], k[i + 1], m - f32(i));
    return vec2(select(at.x, 1.0 - at.x, t > 0.5), at.y);
}
fn breathe(t: f32) -> f32 {
    if (t < 0.25) { return mix(0.8, 1.25, ease(t / 0.25)); }
    if (t < 0.55) { return mix(1.25, 0.85, ease((t - 0.25) / 0.3)); }
    if (t < 0.8) { return mix(0.85, 1.3, ease((t - 0.55) / 0.25)); }
    return mix(1.3, 0.8, ease((t - 0.8) / 0.2));
}
fn beam_now() -> Beam {
    let p = u_rune.params[0];
    if (u_rune.params[1].w < 0.5) { return Beam(0.5, p.y, p.z, 1.0, p.w, p.x); }
    let run = there_and_back(3.1);
    let xw = travel(run);
    let edge = clamp((min(run, 1.0 - run) - 0.125) / 0.2, 0.0, 1.0);
    return Beam(
        xw.x, xw.y, breathe(there_and_back(4.0)),
        quarters(there_and_back(4.1), 0.8, 1.3, 0.9, 1.4),
        quarters(there_and_back(5.3), 1.2, 0.7, 1.4, 0.8),
        p.x * edge);
}

// How far out of an ellipse `d` lies, 1 on its rim. One thinner than a pixel is
// drawn a pixel wide and paler by as much, or it falls between two samples.
fn out(d: vec2<f32>, r: vec2<f32>) -> f32 { return length(d / max(r, vec2(0.75, 0.01))); }
fn thin(r: f32) -> f32 { return min(r / 0.75, 1.0); }

// Alpha along a gradient of one colour: `a` at 0, `b` at `p`, nothing from `q`.
fn stops(t: f32, a: f32, p: f32, b: f32, q: f32) -> f32 {
    if (t < p) { return mix(a, b, t / p); }
    return b * clamp((q - t) / (q - p), 0.0, 1.0);
}
// Lays a colour under what is already there. Premultiplied sRGB, as CSS blends.
fn under(top: vec4<f32>, rgb: vec3<f32>, a: f32) -> vec4<f32> {
    let k = (1.0 - top.a) * a;
    return top + vec4(rgb / 255.0 * k, k);
}
fn glow(top: vec4<f32>, d: vec2<f32>, at: vec2<f32>, r: vec2<f32>, rgb: vec3<f32>, a: f32) -> vec4<f32> {
    return under(top, rgb, a * max(1.0 - out(d - at, r), 0.0));
}

fn stroke_layer(d: vec2<f32>, b: Beam, light: bool) -> vec4<f32> {
    let s = vec2(b.w, b.h);
    var c = vec4<f32>(0.0);
    if (light) {
        c = under(c, vec3(0.0), stops(out(d - vec2(0.0, 2.0), vec2(35.0, 28.0) * s), 0.6, 0.35, 0.25, 0.7));
        c = glow(c, d, vec2(0.0, 2.0), vec2(45.0, 36.0) * s, vec3(255.0, 50.0, 100.0), 1.0);
        c = glow(c, d, vec2(65.0, 0.0), vec2(35.0, 32.0) * s, vec3(40.0, 140.0, 255.0), 1.0);
        c = glow(c, d, vec2(-60.0, 2.0), vec2(40.0, 28.0) * s, vec3(50.0, 200.0, 80.0), 1.0);
        c = glow(c, d, vec2(-90.0, 0.0), vec2(35.0, 34.0) * s, vec3(180.0, 40.0, 240.0), 1.0);
        c = glow(c, d, vec2(85.0, -1.0), vec2(38.0, 30.0) * s, vec3(30.0, 185.0, 170.0), 1.0);
        c = glow(c, d, vec2(35.0, 1.0), vec2(50.0, 24.0) * s, vec3(100.0, 70.0, 255.0), 1.0);
        c = glow(c, d, vec2(-35.0, 0.0), vec2(40.0, 22.0) * s, vec3(40.0, 140.0, 255.0), 1.0);
        c = glow(c, d, vec2(110.0, 1.0), vec2(35.0, 28.0) * s, vec3(255.0, 120.0, 40.0), 1.0);
        return glow(c, d, vec2(-110.0, -1.0), vec2(30.0, 30.0) * s, vec3(240.0, 50.0, 180.0), 1.0);
    }
    c = under(c, vec3(255.0), stops(out(d - vec2(0.0, 2.0), vec2(24.0, 28.0) * s), 0.38, 0.3, 0.12, 0.65));
    c = glow(c, d, vec2(0.0, 2.0), vec2(36.0, 36.0) * s, vec3(255.0, 50.0, 100.0), 1.0);
    c = glow(c, d, vec2(39.0, 0.0), vec2(30.0, 32.0) * s, vec3(40.0, 180.0, 220.0), 1.0);
    c = glow(c, d, vec2(-36.0, 2.0), vec2(33.0, 28.0) * s, vec3(50.0, 200.0, 80.0), 1.0);
    c = glow(c, d, vec2(-54.0, 0.0), vec2(29.0, 34.0) * s, vec3(180.0, 40.0, 240.0), 1.0);
    c = glow(c, d, vec2(51.0, -1.0), vec2(27.0, 30.0) * s, vec3(255.0, 160.0, 30.0), 1.0);
    c = glow(c, d, vec2(21.0, 1.0), vec2(36.0, 24.0) * s, vec3(100.0, 70.0, 255.0), 1.0);
    c = glow(c, d, vec2(-21.0, 0.0), vec2(30.0, 22.0) * s, vec3(40.0, 140.0, 255.0), 1.0);
    c = glow(c, d, vec2(66.0, 1.0), vec2(25.0, 28.0) * s, vec3(240.0, 50.0, 180.0), 1.0);
    return glow(c, d, vec2(-66.0, -1.0), vec2(23.0, 30.0) * s, vec3(30.0, 185.0, 170.0), 1.0);
}

// How much of a blurred edge `d` px away has been crossed: `box-shadow`'s 9px blur.
fn soft_edge(d: f32) -> f32 {
    let z = (d - 1.0) / 4.5;
    return 1.0 / (1.0 + exp(-1.7 * z));
}

fn inner_layer(p: vec2<f32>, box: vec2<f32>, d: vec2<f32>, b: Beam, light: bool) -> vec4<f32> {
    let deep = soft_edge(p.x) * soft_edge(box.x - p.x) * soft_edge(p.y) * soft_edge(box.y - p.y);
    let inset = under(vec4<f32>(0.0), select(vec3(255.0), vec3(0.0), light), select(0.1, 0.14, light) * (1.0 - deep));
    return inner_glows(inset, d, vec2(b.w, b.h));
}
fn inner_glows(top: vec4<f32>, d: vec2<f32>, s: vec2<f32>) -> vec4<f32> {
    var c = top;
    c = glow(c, d, vec2(0.0, 0.0), vec2(33.0, 30.0) * s, vec3(255.0, 50.0, 100.0), 0.48);
    c = glow(c, d, vec2(39.0, -3.0), vec2(24.0, 26.0) * s, vec3(40.0, 180.0, 220.0), 0.42);
    c = glow(c, d, vec2(-36.0, 0.0), vec2(27.0, 24.0) * s, vec3(50.0, 200.0, 80.0), 0.48);
    c = glow(c, d, vec2(-54.0, -2.0), vec2(23.0, 28.0) * s, vec3(180.0, 40.0, 240.0), 0.42);
    c = glow(c, d, vec2(51.0, -1.0), vec2(24.0, 24.0) * s, vec3(255.0, 160.0, 30.0), 0.5);
    c = glow(c, d, vec2(21.0, 0.0), vec2(30.0, 20.0) * s, vec3(100.0, 70.0, 255.0), 0.45);
    c = glow(c, d, vec2(-21.0, -2.0), vec2(25.0, 18.0) * s, vec3(40.0, 140.0, 255.0), 0.4);
    c = glow(c, d, vec2(66.0, 0.0), vec2(21.0, 24.0) * s, vec3(240.0, 50.0, 180.0), 0.45);
    return glow(c, d, vec2(-66.0, -1.0), vec2(18.0, 26.0) * s, vec3(30.0, 185.0, 170.0), 0.52);
}

fn spike(top: vec4<f32>, d: vec2<f32>, r: vec2<f32>, rgb: vec3<f32>, a: f32, p: f32, b: f32, q: f32) -> vec4<f32> {
    return under(top, rgb, thin(r.x) * stops(out(d, r), a, p, b, q));
}

// `core` is how strong its middle is: white in the dark, black in the light.
fn bloom_layer(p: vec2<f32>, box: vec2<f32>, b: Beam, light: bool, core: f32) -> vec4<f32> {
    let up = box.y - p.y;
    let l = p.x - box.x * vec4(0.08, 0.22, 0.36, 0.5);
    let r = p.x - box.x * vec4(0.64, 0.78, 0.92, b.x);
    let s = b.spike;
    let s2 = b.spike2;
    let h = b.h;
    var c = vec4<f32>(0.0);
    if (light) {
        c = spike(c, vec2(l.x, 2.0 - up), vec2(0.8 * s, 92.0 * h), vec3(200.0, 30.0, 60.0), 1.0, 0.3, 0.85, 0.88);
        c = spike(c, vec2(l.y, 4.0 - up), vec2(10.0 * s2, 35.0 * h), vec3(20.0, 150.0, 140.0), 1.0, 0.5, 0.7, 0.95);
        c = spike(c, vec2(l.z, 3.0 - up), vec2(2.0 * (2.0 - s), 72.0 * h), vec3(80.0, 50.0, 200.0), 1.0, 0.4, 0.8, 0.9);
        c = spike(c, vec2(l.w, 2.0 - up), vec2(14.0 * s2, 28.0 * h), vec3(210.0, 130.0, 0.0), 0.7, 0.55, 0.46, 0.96);
        c = spike(c, vec2(r.x, 4.0 - up), vec2(1.2 * (2.0 - s2), 85.0 * h), vec3(30.0, 160.0, 70.0), 1.0, 0.35, 0.82, 0.89);
        c = spike(c, vec2(r.y, 2.0 - up), vec2(7.0 * s, 45.0 * h), vec3(160.0, 30.0, 190.0), 1.0, 0.48, 0.7, 0.94);
        c = spike(c, vec2(r.z, 3.0 - up), vec2(2.0 - s, 60.0 * h), vec3(30.0, 100.0, 200.0), 1.0, 0.42, 0.78, 0.91);
        let t = out(vec2(r.w, -up), vec2(50.0 * b.w, 32.0 * h));
        return under(c, vec3(0.0), core * halo(t, vec3(0.5, 0.18, 0.03), vec3(0.3, 0.6, 0.85)));
    }
    c = spike(c, vec2(l.x, 2.0 - up), vec2(0.8 * s, 92.0 * h), vec3(255.0, 60.0, 80.0), 1.0, 0.3, 1.0, 0.88);
    c = spike(c, vec2(l.y, 4.0 - up), vec2(10.0 * s2, 35.0 * h), vec3(40.0, 190.0, 180.0), 0.98, 0.5, 0.49, 0.95);
    c = spike(c, vec2(l.z, 3.0 - up), vec2(2.0 * (2.0 - s), 72.0 * h), vec3(100.0, 70.0, 255.0), 1.0, 0.4, 1.0, 0.9);
    c = spike(c, vec2(l.w, 2.0 - up), vec2(14.0 * s2, 28.0 * h), vec3(255.0, 170.0, 40.0), 0.59, 0.55, 0.29, 0.96);
    c = spike(c, vec2(r.x, 4.0 - up), vec2(1.2 * (2.0 - s2), 85.0 * h), vec3(50.0, 200.0, 100.0), 1.0, 0.35, 1.0, 0.89);
    c = spike(c, vec2(r.y, 2.0 - up), vec2(7.0 * s, 45.0 * h), vec3(200.0, 50.0, 240.0), 0.91, 0.48, 0.45, 0.94);
    c = spike(c, vec2(r.z, 3.0 - up), vec2(0.6 * (2.0 - s), 60.0 * h), vec3(40.0, 140.0, 255.0), 1.0, 0.42, 1.0, 0.91);
    let near = out(vec2(r.w, -up - 1.0), vec2(21.0 * s, 15.0 * s2));
    c = under(c, vec3(255.0), core * select(stops(near, 0.9, 0.5, 0.5, 1.0), mix(1.0, 0.9, near / 0.2), near < 0.2));
    let t = out(vec2(r.w, -up), vec2(42.0 * b.w, 40.0 * h));
    return under(c, vec3(255.0), core * halo(t, vec3(0.3, 0.12, 0.03), vec3(0.25, 0.55, 0.8)));
}
// Alpha `a.x` at 0, `a.y` and `a.z` at `p.x` and `p.y`, nothing from `p.z`.
fn halo(t: f32, a: vec3<f32>, p: vec3<f32>) -> f32 {
    if (t < p.x) { return mix(a.x, a.y, t / p.x); }
    if (t < p.y) { return mix(a.y, a.z, (t - p.x) / (p.y - p.x)); }
    return a.z * clamp((p.z - t) / (p.z - p.y), 0.0, 1.0);
}

// CSS `hue-rotate() brightness() saturate()`, clamped between each as a filter is.
fn filtered(c: vec4<f32>, degrees: f32, bright: f32, sat: f32) -> vec4<f32> {
    if (c.a <= 0.0) { return c; }
    let k = cos(radians(degrees));
    let s = sin(radians(degrees));
    let lum = vec3(0.213, 0.715, 0.072);
    var v = c.rgb / c.a;
    let grey = dot(v, lum);
    v = vec3(grey) + k * (v - vec3(grey)) + s * vec3(
        dot(v, vec3(-0.213, -0.715, 0.928)),
        dot(v, vec3(0.143, 0.140, -0.283)),
        dot(v, vec3(-0.787, 0.715, 0.072)));
    v = clamp(clamp(v, vec3(0.0), vec3(1.0)) * bright, vec3(0.0), vec3(1.0));
    v = clamp(mix(vec3(dot(v, lum)), v, sat), vec3(0.0), vec3(1.0));
    return vec4(v * c.a, c.a);
}
// The hue's own drift, -1 to 1 and back.
fn sway(period: f32) -> f32 { return 2.0 * ease(1.0 - abs(2.0 * fract(turn(period)) - 1.0)) - 1.0; }
fn over(top: vec4<f32>, below: vec4<f32>) -> vec4<f32> { return top + below * (1.0 - top.a); }

// The lit edge is always at the bottom here, whichever it is on screen.
fn local(uv: vec2<f32>, stretch: f32) -> vec2<f32> {
    let y = select(uv.y, 1.0 - uv.y, u_rune.params[3].x > 0.5);
    return vec2(uv.x * u_rune.size.x / stretch, y * u_rune.size.y);
}

// `linear-gradient(white, transparent 28px, transparent calc(100% - 28px), white)`.
// On a box under 56px the third stop falls behind the second, and CSS moves it up.
fn both_ends(at: f32, span: f32) -> f32 {
    let far = max(span - 28.0, 28.0);
    return max(1.0 - at / 28.0, clamp((at - far) / max(span - far, 0.001), 0.0, 1.0));
}

// The bloom before its blur, in an element of its own so Rune can blur it.
@fragment
fn fs_bloom(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = local(in.uv, 1.0);
    let box = u_rune.size - vec2(0.0, u_rune.params[3].y);
    if (p.y > box.y) { return vec4<f32>(0.0); }
    // Raised to a page's height, the whole core would be a grey haze over the colours.
    let light = u_rune.params[1].y > 0.5;
    let core = select(1.0, 0.0, u_rune.params[3].z > 0.0);
    let c = bloom_layer(p, box, beam_now(), light, core);
    return rune_from_srgb(vec4(c.rgb / max(c.a, 0.0001), c.a));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let how = u_rune.params[1];
    let light = how.y > 0.5;
    let stretch = how.x;
    let b = beam_now();
    let p = local(in.uv, stretch);
    let box = vec2(u_rune.size.x / stretch, u_rune.size.y - u_rune.params[3].y);
    let d = vec2(p.x - box.x * b.x, p.y - box.y);

    let near = out(d, vec2(78.0 * b.w, 60.0 * b.h));
    let spot = select(max(0.5 * (1.0 - near) / 0.55, 0.0), mix(1.0, 0.5, near / 0.45), near < 0.45);
    let ring = clamp((p.y - box.y + 1.0) * u_rune.scale + 0.5, 0.0, 1.0);
    let frame = 1.0 - (1.0 - both_ends(p.x, box.x)) * (1.0 - both_ends(p.y, box.y));
    let far = out(d, vec2(84.0 * b.w, 110.0 * b.h));
    let wide = select(max(0.5 * (1.0 - far) / 0.65, 0.0), mix(1.0, 0.5, far / 0.35), far < 0.35);

    let drift = sway(12.0);
    let drift2 = sway(8.0);
    let sat = select(1.2, 1.95, light);

    var c = filtered(inner_layer(p, box, d, b, light), 13.0 * drift, how.z, sat)
        * (spot * frame * min(b.a * select(0.7, 0.32, light), 1.0));
    let line = filtered(stroke_layer(d, b, light), 13.0 * drift, how.z, sat);
    c = over(line * (spot * ring * min(b.a * select(1.14, 0.16, light), 1.0)), c);
    let raw = rune_sample_srgb(vec2(in.uv.x / stretch, in.uv.y));
    let bloom = filtered(vec4(raw.rgb * raw.a, raw.a), 23.0 * drift2, how.z, sat);
    c = over(bloom * (wide * min(b.a * select(0.8, 0.3, light), 1.0)), c);

    let m = u_rune.params[2];
    let up = 1.0 - p.y / box.y;
    let side = min(in.uv.x, 1.0 - in.uv.x) * u_rune.size.x;
    c *= clamp((m.y - up) / (m.y - m.x), 0.0, 1.0) * clamp((side - m.z) / (m.w - m.z), 0.0, 1.0);
    return rune_from_srgb(vec4(c.rgb / max(c.a, 0.0001), c.a));
}

// How high the page's beam stands at `x`, as a share of its element.
fn crest(x: f32) -> f32 {
    let h = u_rune.params[4];
    let at = u_rune.params[5];
    var y = mix(h.x, h.y, ease(clamp(x / at.x, 0.0, 1.0)));
    if (x > at.x) { y = mix(h.y, h.z, ease(min((x - at.x) / (at.y - at.x), 1.0))); }
    if (x > at.y) { y = mix(h.z, h.w, ease((x - at.y) / (1.0 - at.y))); }
    let ripple = 0.6 * sin(x * 10.0 + at.z * 1.3) + 0.4 * sin(x * 17.0 - at.z * 1.9);
    return min(0.88 * y * (1.0 + at.w * ripple), 0.99);
}

// Even noise with no pattern to see, -0.5 to 0.5.
fn grain(at: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(at, vec2(0.06711056, 0.00583715)))) - 0.5;
}

// The page beam's colours at `p` in the box it is drawn in, over that box's `raw` bloom.
fn page_colours(p: vec2<f32>, b: Beam, raw: vec4<f32>) -> vec4<f32> {
    let light = u_rune.params[1].y > 0.5;
    let box = u_rune.params[3].zw;
    let d = p - vec2(box.x * 0.5, box.y);
    let sat = select(1.6, 1.95, light);
    let bright = u_rune.params[1].z;
    let c = filtered(inner_glows(vec4<f32>(0.0), d, vec2(b.w, b.h)), 13.0 * sway(12.0), bright, sat)
        * select(1.0, 0.9, light);
    let bloom = filtered(vec4(raw.rgb * raw.a, raw.a), 23.0 * sway(8.0), bright, sat);
    return over(bloom * select(0.8, 0.6, light), c);
}

// The same beam along the foot of a page: drawn in a box a composer's size, widened
// to the page and raised to `crest`. Its light is even from side to side, where the
// composer's dims away from the middle, and has no `frame`: raised this far, the dark
// between the two rows that lights would be a band of its own.
@fragment
fn fs_page(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let how = u_rune.params[1];
    let light = how.y > 0.5;
    let b = beam_now();
    let box = u_rune.params[3].zw;
    let foot = u_rune.params[2].x;
    let px = (1.0 - in.uv.y) * u_rune.size.y - foot;
    // All of it as far as it is hidden, or at rest the best of it is never seen.
    let tall = crest(in.uv.x) * (u_rune.size.y - foot);
    let under = min(u_rune.params[2].y, 0.6 * tall);
    let up = max(px - under, 0.0) / (tall - under);
    if (up >= 1.0) { return vec4<f32>(0.0); }
    let p = vec2(in.uv.x * box.x, box.y * (1.0 - 0.85 * up));
    let d = p - vec2(box.x * 0.5, box.y);
    let sat = select(1.6, 1.95, light);

    var c = page_colours(p, b, rune_sample_srgb(p / u_rune.size));
    let ring = select(clamp((1.0 - px) * u_rune.scale + 0.5, 0.0, 1.0), 0.0, foot > 0.0);
    let line = filtered(stroke_layer(d, b, light), 13.0 * sway(12.0), how.z, sat);
    c = over(line * (ring * select(1.0, 0.5, light)), c);

    // Most of the way up is a fade, slower the higher it gets, so no eye finds its end.
    let paint = b.a * c.a;
    var a = 0.8 * paint * pow(1.0 - up, 2.2);
    if (light) {
        // White swallows more of it than a dark page does, so light has more paint. A voice
        // thickens it again, by a curve that never flattens into a solid block; the steeper
        // fade there keeps its height where it was. At rest the two are one.
        let voiced = clamp((b.a - 0.35) / 0.3, 0.0, 1.0);
        let thin = min(1.3 * paint * pow(1.0 - up, 1.8), 1.0);
        let thick = min(1.3 * paint * pow(1.0 - up, 1.8 + 0.8 * voiced), 1.0);
        a = mix(thin, 1.0 - pow(1.0 - thick, 1.0 + 2.0 * voiced), 2.0 / 3.0);
    }
    // Out again below its foot, or it would end in a line where what hides that thins.
    if (px < 0.0) { a *= 1.0 + px / foot; }
    c *= a / max(c.a, 0.0001);
    // A fade this long is under a level of colour a pixel, and bands without a grain. The
    // page under it is rounded on its own, so the alpha has one too: a level of a dark
    // page is a tenth of a level's worth of its colour.
    let at = floor(in.uv * u_rune.size * u_rune.scale);
    let tint = grain(at) / 255.0 * min(c.a * 60.0, 1.0);
    let cover = grain(at.yx + 37.0) * min(select(0.04, 0.004, light), c.a);
    c = vec4(max(c.rgb + tint, vec3(0.0)), c.a + cover);
    return rune_from_srgb(vec4(c.rgb / max(c.a, 0.0001), c.a));
}
