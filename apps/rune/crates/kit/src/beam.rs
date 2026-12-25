//! `AgentBeam.tsx`: the light along one edge of a box. A tab wears it while an
//! agent drives it, the composer while it hears a voice.

use std::sync::LazyLock;

use rune::{Easing, El, ElementShader, Live, ShaderSpec, ShaderUniforms, Transition, el};

use crate::Look;

const SOURCE: &str = include_str!("beam.wgsl");

static BEAM: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(SOURCE));
static BLOOM: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_bloom"));

/// The voice beam is laid out this much narrower and widened back: the preset
/// sizes its light in fixed px, and its place, a share, still means the centre.
const STRETCH: f32 = 2.6;

/// Empty room past the lit edge, clipped off again. A blur takes its last row
/// to go on for ever, where the web's fades into nothing.
const SPILL: f32 = 40.0;

/// The voice beam's numbers, written from a frame loop with no redraw between:
/// opacity, width, height and the second spike.
pub type Voice = Live<[f32; 4]>;

struct Shape {
    stretch: f32,
    brightness: f32,
    /// The preset's 8px, times `glowSize`.
    blur: f32,
    radius: f32,
    travels: bool,
    /// Solid to and gone by, as shares of the height; gone at and solid from, in px.
    mask: [f32; 4],
    top: bool,
}

fn beam(look: &Look, shape: Shape, now: impl Fn(ShaderUniforms) -> ShaderUniforms) -> El {
    let on = |v: bool| v as u32 as f32;
    let uniforms = |stretch: f32| {
        now(ShaderUniforms::new())
            .vec4([stretch, on(!look.dark), shape.brightness, on(shape.travels)])
            .vec4(shape.mask)
            .vec4([on(shape.top), SPILL, 0.0, 0.0])
    };
    let shader = |spec: &ShaderSpec, stretch| {
        ElementShader::new(spec)
            .uniforms(uniforms(stretch))
            .with_clock()
            .hide_while_compiling()
    };
    let bloom = el()
        .key("bloom")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w_frac(1.0 / shape.stretch)
        .shader(shader(&BLOOM, 1.0))
        .blur(shape.blur);
    let (above, below) = if shape.top { (-SPILL, 0.0) } else { (0.0, -SPILL) };
    let lit = el()
        .key("light")
        .pin(Some(0.0), Some(above), Some(0.0), Some(below))
        .child(bloom)
        .shader(shader(&BEAM, shape.stretch));
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(shape.radius)
        .clip_rounded(shape.radius)
        .inert()
        .child(lit)
}

/// The glow along a tab's edge while an agent drives it. Give its box one for
/// as long as `active` could change, so it fades rather than cuts. `top` flips it.
pub fn agent_beam(look: &Look, key: &str, active: bool, top: bool) -> El {
    let shape = Shape {
        stretch: 1.0,
        brightness: 1.3,
        blur: 8.0,
        radius: 8.0,
        travels: true,
        mask: [0.3, 0.7, 8.0, 14.0],
        top,
    };
    let host = el().key(key).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert();
    if !active {
        return host;
    }
    let lit = beam(look, shape, |u| u.vec4([1.0, 1.0, 1.0, 1.0]));
    host.child(
        lit.key("lit")
            .animated_changes()
            .transition(Transition::opacity())
            .transition_motion(
                rune::Curve::tween(0.6, Easing::EASE),
                rune::Curve::tween(0.5, Easing::EASE),
            ),
    )
}

/// The composer's, still at the centre and driven by `voice`. Draw it only while
/// it is lit: it repaints every frame.
pub fn voice_beam(look: &Look, key: &str, voice: &Voice) -> El {
    let shape = Shape {
        stretch: STRETCH,
        brightness: 2.2,
        blur: 8.0 * 1.3,
        radius: ui_theme::radius::XXL,
        travels: false,
        mask: [0.4, 0.85, 14.0, 22.0],
        top: false,
    };
    beam(look, shape, |u| u.live_vec4(voice)).key(key)
}
