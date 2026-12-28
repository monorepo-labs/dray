// Dictated words landing on the new task page: after `beam.wgsl`, whose helpers these use.
//
// params[0] seconds since they landed (live), light, how far up the page it starts in px,
//           and, for `fs_words`, a line's height
// params[1] `fs_words`: where the first of the words stands (live)

const SWEEP: f32 = 1.3;
const EASE: f32 = 1.7;
// Where its middle starts and ends, as shares of the page's height.
const FROM: f32 = -0.12;
const TO: f32 = 1.25;

// How far behind its middle the front is at `x`.
fn sag(x: f32) -> f32 { return 0.3 * (2.0 * x - 1.0) * (2.0 * x - 1.0); }

fn height(uv: vec2<f32>) -> f32 {
    let foot = u_rune.params[0].z / u_rune.size.y;
    return (1.0 - uv.y - foot) / (1.0 - foot);
}

// Warm at 0, cold at 1: the beam's own colours.
fn cooling(k: f32) -> vec3<f32> {
    var c = array<vec3<f32>, 5>(
        vec3(255.0, 160.0, 30.0), vec3(255.0, 50.0, 100.0), vec3(180.0, 40.0, 240.0),
        vec3(100.0, 70.0, 255.0), vec3(40.0, 140.0, 255.0));
    let at = clamp(k, 0.0, 1.0) * 4.0;
    let i = min(i32(floor(at)), 3);
    return mix(c[i], c[i + 1], at - f32(i)) / 255.0;
}

@fragment
fn fs_wave(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let light = u_rune.params[0].y > 0.5;
    let y = height(in.uv);
    if (y < 0.0) { return vec4<f32>(0.0); }
    let s = clamp(u_rune.params[0].x / SWEEP, 0.0, 1.0);
    let front = mix(FROM, TO, 1.0 - pow(1.0 - s, EASE));
    let behind = front - sag(in.uv.x) - y;
    let edge = select(exp(-behind / 0.15), exp(-pow(behind / 0.065, 2.0)), behind < 0.0);
    let a = edge * (1.0 - smoothstep(0.65, 1.2, front)) * select(0.62, 0.7, light);
    let rgb = cooling(0.85 * front + 0.12 * sin(in.uv.x * 5.0 + 0.6) - 0.3 * behind);
    let at = floor(in.uv * u_rune.size * u_rune.scale);
    let tint = grain(at) / 255.0 * min(a * 60.0, 1.0);
    let cover = grain(at.yx + 37.0) * min(select(0.04, 0.004, light), a);
    return rune_from_srgb(vec4(rgb + tint / max(a, 0.01), max(a + cover, 0.0)));
}

// What stands on the page as the wave passes: out of focus and a little lifted for a
// moment, and as it was behind it.
@fragment
fn fs_bend(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let share = (height(in.uv) + sag(in.uv.x) - FROM) / (TO - FROM);
    let reached = SWEEP * (1.0 - pow(clamp(1.0 - share, 0.0, 1.0), 1.0 / EASE));
    let u = (u_rune.params[0].x - reached + 0.06) / 0.3;
    if (u <= 0.0 || u >= 1.0) { return rune_sample(in.uv); }
    let k = sin(3.14159265 * u) * sin(3.14159265 * u);
    let lean = 2.0 * in.uv.x - 1.0;
    let at = in.uv + 5.0 * k * vec2(-0.5 * lean, 1.0) / u_rune.size;
    var c = vec4<f32>(0.0);
    for (var i = 0; i < 20; i++) {
        let turn = 2.3999632 * f32(i);
        let r = 4.0 * k * sqrt((f32(i) + 0.5) / 20.0);
        c += rune_sample(at + r * vec2(cos(turn), sin(turn)) / u_rune.size);
    }
    return c / 20.0;
}

// The words themselves, a line after another behind the wave: lit first, then their own ink.
@fragment
fn fs_words(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let c = rune_sample(in.uv);
    let p = in.uv * u_rune.size;
    let start = u_rune.params[1].xy;
    let line = floor((p.y - start.y) / u_rune.params[0].w);
    if (line < 0.0 || (line < 1.0 && p.x < start.x - 1.0)) { return c; }
    let t = u_rune.params[0].x - 0.5 - 0.06 * min(line, 5.0) - 0.12 * in.uv.x;
    let own = rune_to_srgb(c);
    let lit = cooling(0.1 + 0.9 * in.uv.x);
    let rgb = mix(lit, own.rgb, ease(clamp(t / 0.5, 0.0, 1.0)));
    return rune_from_srgb(vec4(rgb, own.a * ease(clamp(t / 0.2, 0.0, 1.0))));
}
