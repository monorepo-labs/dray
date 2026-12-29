// The beam's light leaving the foot of the new task page and going up through it: after
// `beam.wgsl`, whose colours and first four params these have.
//
// params[4] how far up its middle is, as a share of the page (live)
// params[5] `fs_words`: their box on the page, as shares of it
// params[6] `fs_words`: where the first of them stands in it, in px (live); a line's height

// How far behind the middle of the page the wave is at `x`.
fn sag(x: f32) -> f32 { return 0.16 * (2.0 * x - 1.0) * (2.0 * x - 1.0); }

// How far the wave is past `at`, as a share of the page. Below 0 it is still to come.
fn past(at: vec2<f32>, foot: f32) -> f32 {
    return u_rune.params[4].x - sag(at.x) - (1.0 - at.y - foot) / (1.0 - foot);
}

@fragment
fn fs_wave(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let light = u_rune.params[1].y > 0.5;
    let foot = u_rune.params[2].x / u_rune.size.y;
    if (1.0 - in.uv.y < foot) { return vec4<f32>(0.0); }
    let box = u_rune.params[3].zw;
    let off = past(in.uv, foot) / 0.2;
    // Dense in the middle and long gone on both sides.
    let band = exp(-off * off);
    let p = vec2(in.uv.x * box.x, box.y * (0.95 - 0.35 * min(off * off * 0.4, 1.0)));
    let c = page_colours(p, beam_now(), rune_sample_srgb(p / u_rune.size));
    let thin = min(select(0.8, 1.3, light) * c.a * band, 1.0);
    let a = select(thin, mix(thin, 1.0 - pow(1.0 - thin, 3.0), 2.0 / 3.0), light);
    let at = floor(in.uv * u_rune.size * u_rune.scale);
    let tint = grain(at) / 255.0 * min(a * 60.0, 1.0);
    let cover = grain(at.yx + 37.0) * min(select(0.04, 0.004, light), a);
    return rune_from_srgb(vec4(c.rgb / max(c.a, 0.0001) + tint / max(a, 0.01), max(a + cover, 0.0)));
}

// What stands on the page as the wave passes, seen through it as through moving water:
// carried up, spread from the middle, rippled and out of focus, and as it was behind it.
@fragment
fn fs_bend(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let u = (past(in.uv, u_rune.params[2].x / u_rune.size.y) + 0.2) / 0.5;
    if (u <= 0.0 || u >= 1.0) { return rune_sample(in.uv); }
    let k = sin(3.14159265 * u) * sin(3.14159265 * u);
    let p = in.uv * u_rune.size;
    let ripple = vec2(sin(p.y / 17.0 + 9.0 * u), sin(p.x / 46.0 + 7.0 * u));
    let bend = vec2(60.0 * (0.5 - in.uv.x), 26.0) + vec2(9.0, 7.0) * ripple;
    let at = in.uv + k * bend / u_rune.size;
    var c = vec4<f32>(0.0);
    for (var i = 0; i < 20; i++) {
        let turn = 2.3999632 * f32(i);
        let r = 4.0 * k * sqrt((f32(i) + 0.5) / 20.0);
        c += rune_sample(at + r * vec2(cos(turn), sin(turn)) / u_rune.size);
    }
    return c / 20.0;
}

// The words themselves: there as the wave passes, in its colours, then in their own ink.
@fragment
fn fs_words(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let c = rune_sample(in.uv);
    let p = in.uv * u_rune.size;
    let start = u_rune.params[6];
    if (p.y < start.y || (p.y < start.y + start.z && p.x < start.x - 1.0)) { return c; }
    let page = u_rune.params[5];
    let at = page.xy + in.uv * page.zw;
    let behind = past(at, u_rune.params[2].x);
    let box = u_rune.params[3].zw;
    let lit = page_colours(vec2(at.x * box.x, box.y * 0.9), beam_now(), vec4<f32>(0.0));
    let own = rune_to_srgb(c);
    let rgb = mix(lit.rgb / max(lit.a, 0.0001), own.rgb, smoothstep(0.0, 0.3, behind));
    return rune_from_srgb(vec4(rgb, own.a * smoothstep(-0.1, 0.1, behind)));
}
