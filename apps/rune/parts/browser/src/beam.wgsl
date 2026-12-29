// The `line` preset of border-beam 1.4.1 (MIT, © Jakub Antalik), as
// AgentBeam.tsx lays it over a tab: its keyframes, gradients and masks worked
// out per pixel. rune_param(0) is 1 in dark, rune_param(1) is 1 where the beam
// runs along the top edge.

const DURATION: f32 = 3.1;

// Back and forth, as `animation-direction: alternate` plays it.
fn swing(period: f32) -> f32 {
    let t = u_rune.time / period;
    let m = t - 2.0 * floor(t / 2.0);
    return select(m, 2.0 - m, m > 1.0);
}

fn ease(t: f32) -> f32 {
    return smoothstep(0.0, 1.0, t);
}

fn span(t: f32, from_t: f32, to_t: f32, a: f32, b: f32) -> f32 {
    return mix(a, b, ease(clamp((t - from_t) / (to_t - from_t), 0.0, 1.0)));
}

fn quarter(t: f32, v: vec4<f32>) -> f32 {
    if (t < 0.25) { return span(t, 0.0, 0.25, v.x, v.y); }
    if (t < 0.5) { return span(t, 0.25, 0.5, v.y, v.z); }
    if (t < 0.75) { return span(t, 0.5, 0.75, v.z, v.w); }
    return span(t, 0.75, 1.0, v.w, v.x);
}

fn over(top: vec4<f32>, under: vec4<f32>) -> vec4<f32> {
    return top + under * (1.0 - top.a);
}

// How far `p` is out from an ellipse's centre, 1 at its edge.
fn out(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>) -> f32 {
    return length((p - c) / r);
}

fn wash(rgb: vec3<f32>, a: f32) -> vec4<f32> {
    let k = clamp(a, 0.0, 1.0);
    return vec4<f32>(rgb / 255.0 * k, k);
}

fn petal(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>, rgb: vec3<f32>, a: f32) -> vec4<f32> {
    return wash(rgb, a * (1.0 - min(out(p, c, r), 1.0)));
}

// Three stops: `a0` at the centre, `a1` at `s1`, nothing at `s2`.
fn fall(d: f32, a0: f32, a1: f32, s1: f32, s2: f32) -> f32 {
    if (d < s1) { return mix(a0, a1, d / s1); }
    return mix(a1, 0.0, clamp((d - s1) / (s2 - s1), 0.0, 1.0));
}

// Four stops, the last of them nothing.
fn fall4(d: f32, a: vec3<f32>, s: vec3<f32>) -> f32 {
    if (d < s.x) { return mix(a.x, a.y, d / s.x); }
    return fall(d - s.x, a.y, a.z, s.y - s.x, s.z - s.x);
}

// How much of a blur sample, 4px tall, lies within the box: a hard cut there
// shows as bands.
fn held(at: f32, end: f32) -> f32 {
    return clamp(at / 4.0 + 0.5, 0.0, 1.0) * clamp((end - at) / 4.0 + 0.5, 0.0, 1.0);
}

// One of the bloom's thin spikes under the preset's 8px blur: the spike's own
// width summed along each line, then spread by the blur across it.
fn spike(p: vec2<f32>, h: f32, c: vec2<f32>, r: vec2<f32>, rgb: vec3<f32>, a: vec4<f32>) -> vec4<f32> {
    var sum = 0.0;
    for (var i = -4; i <= 4; i++) {
        let y = p.y + f32(i) * 4.0;
        let inside = held(y, h);
        if (inside <= 0.0) { continue; }
        let v = (y - c.y) / r.y;
        var line = 0.0;
        for (var j = 0; j < 6; j++) {
            let u = (f32(j) + 0.5) / 6.0;
            line += fall(sqrt(u * u + v * v), a.x, a.y, a.z, a.w) / 3.0;
        }
        sum += line * inside * exp(-f32(i * i) * 0.125) * 0.19948;
    }
    let wide = 64.0 + r.x * r.x * 0.2;
    let across = exp(-(p.x - c.x) * (p.x - c.x) / (2.0 * wide)) / sqrt(6.2832 * wide);
    return wash(rgb, sum * r.x * across);
}

// The light the bloom carries along with it, blurred.
fn light(p: vec2<f32>, size: vec2<f32>, x: f32, w: f32, tall: f32, s1: f32, s2: f32, dark: bool) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var i = -4; i <= 4; i++) {
        for (var j = -4; j <= 4; j++) {
            let q = p + vec2<f32>(f32(i), f32(j)) * 4.0;
            let inside = held(q.x, size.x) * held(q.y, size.y);
            if (inside <= 0.0) { continue; }
            var c: vec4<f32>;
            if (dark) {
                let near = out(q, vec2<f32>(x, size.y + 1.0), vec2<f32>(21.0 * s1, 15.0 * s2));
                let far = out(q, vec2<f32>(x, size.y), vec2<f32>(42.0 * w, 40.0 * tall));
                c = over(
                    wash(vec3<f32>(255.0), fall4(near, vec3<f32>(1.0, 0.9, 0.5), vec3<f32>(0.2, 0.5, 1.0))),
                    wash(vec3<f32>(255.0), fall4(far, vec3<f32>(0.3, 0.12, 0.03), vec3<f32>(0.25, 0.55, 0.8))),
                );
            } else {
                let d = out(q, vec2<f32>(x, size.y), vec2<f32>(50.0 * w, 32.0 * tall));
                c = wash(vec3<f32>(0.0), fall4(d, vec3<f32>(0.5, 0.18, 0.03), vec3<f32>(0.3, 0.6, 0.85)));
            }
            sum += c * inside * exp(-f32(i * i + j * j) * 0.125) * 0.039793;
        }
    }
    return sum;
}

// CSS `hue-rotate() brightness(1.3) saturate()`, on straight colour.
fn tone(c: vec4<f32>, degrees: f32, saturation: f32) -> vec4<f32> {
    if (c.a <= 0.0) { return c; }
    var rgb = c.rgb / c.a;
    let grey = vec3<f32>(0.213, 0.715, 0.072);
    let cs = cos(radians(degrees));
    let sn = sin(radians(degrees));
    let luma = vec3<f32>(dot(rgb, grey));
    let turned = vec3<f32>(
        dot(rgb, vec3<f32>(-0.213, -0.715, 0.928)),
        dot(rgb, vec3<f32>(0.143, 0.140, -0.283)),
        dot(rgb, vec3<f32>(-0.787, 0.715, 0.072)),
    );
    rgb = clamp(luma + cs * (rgb - luma) + sn * turned, vec3<f32>(0.0), vec3<f32>(1.0));
    rgb = min(rgb * 1.3, vec3<f32>(1.0));
    rgb = clamp(mix(vec3<f32>(dot(rgb, grey)), rgb, saturation), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(rgb * c.a, c.a);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let dark = rune_param(0u) > 0.5;
    let size = u_rune.size;
    var p = in.uv * size;
    if (rune_param(1u) > 0.5) { p.y = size.y - p.y; }

    let travel = swing(DURATION);
    // Eleven keyframes, a tenth apart, joined by straight lines.
    let k = min(abs(travel - 0.5) * 10.0, 4.9999);
    var ws = array<f32, 6>(1.5, 1.45, 1.3, 1.1, 0.8, 0.5);
    var xs = array<f32, 6>(0.0, 0.06, 0.15, 0.25, 0.35, 0.44);
    let i = u32(k);
    let w = mix(ws[i], ws[i + 1u], fract(k));
    let x = (0.5 + sign(travel - 0.5) * mix(xs[i], xs[i + 1u], fract(k))) * size.x;
    let edge = clamp((0.5 - abs(travel - 0.5) - 0.125) / 0.2, 0.0, 1.0);

    let b = swing(4.0);
    var tall = span(b, 0.8, 1.0, 1.3, 0.8);
    if (b < 0.25) { tall = span(b, 0.0, 0.25, 0.8, 1.25); }
    else if (b < 0.55) { tall = span(b, 0.25, 0.55, 1.25, 0.85); }
    else if (b < 0.8) { tall = span(b, 0.55, 0.8, 0.85, 1.3); }
    let s1 = quarter(swing(4.1), vec4<f32>(0.8, 1.3, 0.9, 1.4));
    let s2 = quarter(swing(5.3), vec4<f32>(1.2, 0.7, 1.4, 0.8));

    let base = size.y;
    let r = vec2<f32>(w, tall);
    let veil = fall(out(p, vec2<f32>(x, base), vec2<f32>(78.0, 60.0) * r), 1.0, 0.5, 0.45, 1.0);

    // The stroke: one line of colour along the edge.
    var stroke = vec4<f32>(0.0);
    if (dark) {
        stroke = wash(vec3<f32>(255.0), fall(out(p, vec2<f32>(x, base + 2.0), vec2<f32>(24.0, 28.0) * r), 0.38, 0.12, 0.3, 0.65));
        stroke = over(stroke, petal(p, vec2<f32>(x, base + 2.0), vec2<f32>(36.0, 36.0) * r, vec3<f32>(255.0, 50.0, 100.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 39.0, base), vec2<f32>(30.0, 32.0) * r, vec3<f32>(40.0, 180.0, 220.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 36.0, base + 2.0), vec2<f32>(33.0, 28.0) * r, vec3<f32>(50.0, 200.0, 80.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 54.0, base), vec2<f32>(29.0, 34.0) * r, vec3<f32>(180.0, 40.0, 240.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 51.0, base - 1.0), vec2<f32>(27.0, 30.0) * r, vec3<f32>(255.0, 160.0, 30.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 21.0, base + 1.0), vec2<f32>(36.0, 24.0) * r, vec3<f32>(100.0, 70.0, 255.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 21.0, base), vec2<f32>(30.0, 22.0) * r, vec3<f32>(40.0, 140.0, 255.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 66.0, base + 1.0), vec2<f32>(25.0, 28.0) * r, vec3<f32>(240.0, 50.0, 180.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 66.0, base - 1.0), vec2<f32>(23.0, 30.0) * r, vec3<f32>(30.0, 185.0, 170.0), 1.0));
    } else {
        stroke = wash(vec3<f32>(0.0), fall(out(p, vec2<f32>(x, base + 2.0), vec2<f32>(35.0, 28.0) * r), 0.6, 0.25, 0.35, 0.7));
        stroke = over(stroke, petal(p, vec2<f32>(x, base + 2.0), vec2<f32>(45.0, 36.0) * r, vec3<f32>(255.0, 50.0, 100.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 65.0, base), vec2<f32>(35.0, 32.0) * r, vec3<f32>(40.0, 140.0, 255.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 60.0, base + 2.0), vec2<f32>(40.0, 28.0) * r, vec3<f32>(50.0, 200.0, 80.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 90.0, base), vec2<f32>(35.0, 34.0) * r, vec3<f32>(180.0, 40.0, 240.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 85.0, base - 1.0), vec2<f32>(38.0, 30.0) * r, vec3<f32>(30.0, 185.0, 170.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 35.0, base + 1.0), vec2<f32>(50.0, 24.0) * r, vec3<f32>(100.0, 70.0, 255.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 35.0, base), vec2<f32>(40.0, 22.0) * r, vec3<f32>(40.0, 140.0, 255.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x + 110.0, base + 1.0), vec2<f32>(35.0, 28.0) * r, vec3<f32>(255.0, 120.0, 40.0), 1.0));
        stroke = over(stroke, petal(p, vec2<f32>(x - 110.0, base - 1.0), vec2<f32>(30.0, 30.0) * r, vec3<f32>(240.0, 50.0, 180.0), 1.0));
    }

    // The glow inside, held to 28px of the box's edges.
    var glow = petal(p, vec2<f32>(x, base), vec2<f32>(33.0, 30.0) * r, vec3<f32>(255.0, 50.0, 100.0), 0.48);
    glow = over(glow, petal(p, vec2<f32>(x + 39.0, base - 3.0), vec2<f32>(24.0, 26.0) * r, vec3<f32>(40.0, 180.0, 220.0), 0.42));
    glow = over(glow, petal(p, vec2<f32>(x - 36.0, base), vec2<f32>(27.0, 24.0) * r, vec3<f32>(50.0, 200.0, 80.0), 0.48));
    glow = over(glow, petal(p, vec2<f32>(x - 54.0, base - 2.0), vec2<f32>(23.0, 28.0) * r, vec3<f32>(180.0, 40.0, 240.0), 0.42));
    glow = over(glow, petal(p, vec2<f32>(x + 51.0, base - 1.0), vec2<f32>(24.0, 24.0) * r, vec3<f32>(255.0, 160.0, 30.0), 0.50));
    glow = over(glow, petal(p, vec2<f32>(x + 21.0, base), vec2<f32>(30.0, 20.0) * r, vec3<f32>(100.0, 70.0, 255.0), 0.45));
    glow = over(glow, petal(p, vec2<f32>(x - 21.0, base - 2.0), vec2<f32>(25.0, 18.0) * r, vec3<f32>(40.0, 140.0, 255.0), 0.40));
    glow = over(glow, petal(p, vec2<f32>(x + 66.0, base), vec2<f32>(21.0, 24.0) * r, vec3<f32>(240.0, 50.0, 180.0), 0.45));
    glow = over(glow, petal(p, vec2<f32>(x - 66.0, base - 1.0), vec2<f32>(18.0, 26.0) * r, vec3<f32>(30.0, 185.0, 170.0), 0.52));
    let from_edge = min(p, size - p);
    let shade = max(exp(-from_edge.x * from_edge.x / 40.0), exp(-from_edge.y * from_edge.y / 40.0)) * 0.6;
    glow = over(select(wash(vec3<f32>(0.0), 0.14 * shade), wash(vec3<f32>(255.0), 0.1 * shade), dark), glow);
    let low = max(vec2<f32>(28.0), size - 28.0);
    let far = max(low, size);
    let rims = max(vec2<f32>(0.0), 1.0 - p / 28.0) + max(vec2<f32>(0.0), (p - low) / max(far - low, vec2<f32>(0.001)));
    let rim = rims.x + rims.y - rims.x * rims.y;

    // The bloom: spikes that stand still, and a light that travels.
    var bloom = vec4<f32>(0.0);
    if (dark) {
        bloom = over(bloom, spike(p, base, vec2<f32>(0.08 * size.x, base - 2.0), vec2<f32>(0.8 * s1, 92.0 * tall), vec3<f32>(255.0, 60.0, 80.0), vec4<f32>(1.0, 1.0, 0.3, 0.88)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.22 * size.x, base - 4.0), vec2<f32>(10.0 * s2, 35.0 * tall), vec3<f32>(40.0, 190.0, 180.0), vec4<f32>(0.98, 0.49, 0.5, 0.95)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.36 * size.x, base - 3.0), vec2<f32>(2.0 * (2.0 - s1), 72.0 * tall), vec3<f32>(100.0, 70.0, 255.0), vec4<f32>(1.0, 1.0, 0.4, 0.9)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.5 * size.x, base - 2.0), vec2<f32>(14.0 * s2, 28.0 * tall), vec3<f32>(255.0, 170.0, 40.0), vec4<f32>(0.59, 0.29, 0.55, 0.96)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.64 * size.x, base - 4.0), vec2<f32>(1.2 * (2.0 - s2), 85.0 * tall), vec3<f32>(50.0, 200.0, 100.0), vec4<f32>(1.0, 1.0, 0.35, 0.89)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.78 * size.x, base - 2.0), vec2<f32>(7.0 * s1, 45.0 * tall), vec3<f32>(200.0, 50.0, 240.0), vec4<f32>(0.91, 0.45, 0.48, 0.94)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.92 * size.x, base - 3.0), vec2<f32>(0.6 * (2.0 - s1), 60.0 * tall), vec3<f32>(40.0, 140.0, 255.0), vec4<f32>(1.0, 1.0, 0.42, 0.91)));
    } else {
        bloom = over(bloom, spike(p, base, vec2<f32>(0.08 * size.x, base - 2.0), vec2<f32>(0.8 * s1, 92.0 * tall), vec3<f32>(200.0, 30.0, 60.0), vec4<f32>(1.0, 0.85, 0.3, 0.88)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.22 * size.x, base - 4.0), vec2<f32>(10.0 * s2, 35.0 * tall), vec3<f32>(20.0, 150.0, 140.0), vec4<f32>(1.0, 0.7, 0.5, 0.95)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.36 * size.x, base - 3.0), vec2<f32>(2.0 * (2.0 - s1), 72.0 * tall), vec3<f32>(80.0, 50.0, 200.0), vec4<f32>(1.0, 0.8, 0.4, 0.9)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.5 * size.x, base - 2.0), vec2<f32>(14.0 * s2, 28.0 * tall), vec3<f32>(210.0, 130.0, 0.0), vec4<f32>(0.7, 0.46, 0.55, 0.96)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.64 * size.x, base - 4.0), vec2<f32>(1.2 * (2.0 - s2), 85.0 * tall), vec3<f32>(30.0, 160.0, 70.0), vec4<f32>(1.0, 0.82, 0.35, 0.89)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.78 * size.x, base - 2.0), vec2<f32>(7.0 * s1, 45.0 * tall), vec3<f32>(160.0, 30.0, 190.0), vec4<f32>(1.0, 0.7, 0.48, 0.94)));
        bloom = over(bloom, spike(p, base, vec2<f32>(0.92 * size.x, base - 3.0), vec2<f32>(1.0 * (2.0 - s1), 60.0 * tall), vec3<f32>(30.0, 100.0, 200.0), vec4<f32>(1.0, 0.78, 0.42, 0.91)));
    }
    bloom = over(bloom, light(p, size, x, w, tall, s1, s2, dark));
    let halo = fall(out(p, vec2<f32>(x, base), vec2<f32>(84.0, 110.0) * r), 1.0, 0.5, 0.35, 1.0);

    let saturation = select(1.95, 1.2, dark);
    let hue = mix(-13.0, 13.0, ease(1.0 - abs(1.0 - 2.0 * fract(u_rune.time / 12.0))));
    let hue_bloom = mix(-23.0, 23.0, ease(1.0 - abs(1.0 - 2.0 * fract(u_rune.time / 8.0))));
    let on_line = clamp(p.y - (base - 1.0) + 0.5, 0.0, 1.0);
    let strengths = select(vec3<f32>(0.16, 0.32, 0.3), vec3<f32>(1.0, 0.7, 0.8), dark);
    // The dark stroke is asked for at 1.14, which only the edges' fade spends.
    let line_strength = min(edge * select(0.16, 1.14, dark), 1.0);
    var c = tone(bloom, hue_bloom, saturation) * halo * edge * strengths.z;
    c = over(c, tone(stroke, hue, saturation) * veil * on_line * line_strength);
    c = over(c, tone(glow, hue, saturation) * veil * rim * edge * strengths.y);

    // AgentBeam's own mask: the one edge, off the rounded corners.
    let up = 1.0 - clamp(((base - p.y) / base - 0.3) / 0.4, 0.0, 1.0);
    let inset = min(p.x, size.x - p.x);
    let shown = up * clamp((inset - 8.0) / 6.0, 0.0, 1.0);
    return rune_from_srgb(vec4<f32>(c.rgb / max(c.a, 0.0001), c.a * shown));
}
