//! `AgentBeam.tsx`: the light along one edge of a box. A tab wears it while an
//! agent drives it, the composer while it hears a voice, and the new task page
//! in its composer's place.

use std::sync::LazyLock;

use rune::{Easing, El, ElementShader, Live, ShaderSpec, ShaderUniforms, Transition, el};

use crate::Look;

const SOURCE: &str = include_str!("beam.wgsl");

static BEAM: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(SOURCE));
static BLOOM: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_bloom"));
static PAGE: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_page"));

/// The voice beam is laid out this much narrower and widened back: the preset
/// sizes its light in fixed px, and its place, a share, still means the centre.
const STRETCH: f32 = 2.6;

/// Empty room past the lit edge, clipped off again. A blur takes its last row
/// to go on for ever, where the web's fades into nothing.
const SPILL: f32 = 40.0;

/// The voice beam's numbers, written from a frame loop with no redraw between:
/// opacity, width, height and the second spike.
pub type Voice = Live<[f32; 4]>;

/// How much of a page its beam may cover. The last of it is too faint to see:
/// at its loudest it reads as half the page.
const PAGE_SHARE: f32 = 0.73;

/// The box the page's beam is drawn in before it is widened: a composer's, near enough.
const PAGE_BOX: [f32; 2] = [160.0, 56.0];

/// The page beam's numbers, written as [`Voice`] is.
#[derive(Clone)]
pub struct PageVoice {
    /// [`Voice`]'s four.
    pub light: Voice,
    /// How high its top stands at the far left, at its tallest, in the dip and at the right edge.
    pub crest: Voice,
    /// Where the tallest and the dip are, then the ripple's phase and depth.
    pub sway: Voice,
}

impl Default for PageVoice {
    fn default() -> Self {
        PageVoice {
            light: Voice::new([0.0, 1.7, 1.7, 0.8]),
            crest: Voice::new([0.1; 4]),
            sway: Voice::new([0.35, 0.76, 0.0, 0.0]),
        }
    }
}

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

/// What [`page_beam`] draws with, to compile before the first word: compiled on it,
/// the beam comes a second late and at its full height.
pub fn page_beam_shaders() -> [ShaderSpec; 2] {
    [BLOOM.clone(), PAGE.clone()]
}

pub(crate) fn moving(spec: &ShaderSpec, uniforms: ShaderUniforms) -> ElementShader {
    ElementShader::new(spec)
        .uniforms(uniforms)
        .with_clock()
        .hide_while_compiling()
}

/// The blurred part of a page's light, for the shader of the element it is put in.
pub(crate) fn page_bloom(uniforms: ShaderUniforms) -> El {
    let [w, h] = PAGE_BOX;
    el().key("bloom")
        .absolute(0.0, 0.0)
        .size(w, h + SPILL)
        .shader(moving(&BLOOM, uniforms))
        .blur(8.0 * 1.3)
}

/// A page's light at its fullest, as [`page_beam`] is while it hears a loud voice.
pub(crate) fn page_light(look: &Look, foot: f32) -> ShaderUniforms {
    let [w, h] = PAGE_BOX;
    ShaderUniforms::new()
        .vec4([1.0, 2.4, 1.7, 1.6])
        .vec4([1.0, !look.dark as u32 as f32, 1.0, 0.0])
        .vec4([foot, 0.0, 0.0, 0.0])
        .vec4([0.0, SPILL, w, h])
}

/// [`voice_beam`] along the whole foot of a page, uneven at the top. It fills its
/// parent and takes no click. Draw it only while it is lit, too. It rises from the
/// first of `foot`, in points up the page, behind what hides it as far as the second.
pub fn page_beam(look: &Look, key: &str, voice: &PageVoice, foot: [f32; 2]) -> El {
    let [w, h] = PAGE_BOX;
    let [foot, clear] = foot;
    let uniforms = || {
        ShaderUniforms::new()
            .live_vec4(&voice.light)
            .vec4([1.0, !look.dark as u32 as f32, 1.0, 0.0])
            .vec4([foot, clear - foot, 0.0, 0.0])
            .vec4([0.0, SPILL, w, h])
    };
    let lit = el()
        .key("light")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(-foot))
        .child(page_bloom(uniforms()))
        .shader(moving(&PAGE, uniforms().live_vec4(&voice.crest).live_vec4(&voice.sway)));
    let rise = el()
        .key("rise")
        .pin(Some(0.0), None, Some(0.0), Some(foot))
        .h_frac(PAGE_SHARE)
        .child(lit);
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden()
        .child(rise)
}
