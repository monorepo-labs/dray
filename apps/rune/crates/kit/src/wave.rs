//! Dictated words landing on the new task page: the beam's light goes up through the page
//! in one wave, bends what it passes, and shows the words.

use std::sync::LazyLock;

use rune::{El, ElementShader, Live, ShaderSpec, el};

use crate::Look;
use crate::beam::{moving, page_bloom, page_light};

const SOURCE: &str = concat!(include_str!("beam.wgsl"), include_str!("wave.wgsl"));

static WAVE: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_wave"));
static BEND: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_bend"));
static WORDS: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_words"));

/// How far up the wave has gone, in pages, once none of it is left on this one.
pub const WAVE_END: f32 = 1.6;

/// How far up the page the wave is, and how strong.
pub type Wave = Live<[f32; 2]>;

/// What the three draw with, to compile before the first words land.
pub fn wave_shaders() -> [ShaderSpec; 3] {
    [WAVE.clone(), BEND.clone(), WORDS.clone()]
}

/// The wave itself, going up from `foot` points up its parent, which it fills. It takes
/// no click.
pub fn page_wave(look: &Look, key: &str, wave: &Wave, foot: f32) -> El {
    let light = || page_light(look, foot);
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden()
        .child(page_bloom(light()))
        .shader(moving(&WAVE, light().live_vec2(wave)))
}

/// `page` as [`page_wave`] passes behind it, over the same box.
pub fn bent(look: &Look, page: El, wave: &Wave, foot: f32) -> El {
    page.shader(ElementShader::new(&*BEND).uniforms(page_light(look, foot).live_vec2(wave)))
}

/// Text that has just landed on a page.
pub struct Landed<'a> {
    pub wave: &'a Wave,
    /// How far up the page the wave comes from, as a share of it.
    pub foot: f32,
    /// The text's box on that page, as shares of it.
    pub place: [f32; 4],
    /// Where what is new starts in the box, in points.
    pub start: &'a Live<[f32; 2]>,
    pub line: f32,
}

/// A box of text whose new words show as the wave passes them.
pub fn landed(look: &Look, words: El, at: Landed) -> El {
    let uniforms = page_light(look, at.foot)
        .live_vec2(at.wave)
        .vec2([0.0; 2])
        .vec4(at.place)
        .live_vec2(at.start)
        .f32(at.line);
    words.shader(ElementShader::new(&*WORDS).uniforms(uniforms).with_clock())
}
