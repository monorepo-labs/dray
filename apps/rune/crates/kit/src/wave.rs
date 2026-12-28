//! Dictated words landing on the new task page: one wave of the beam's light up the
//! page, what it passes bent by it, and the words coming in behind.

use std::sync::LazyLock;

use rune::{El, ElementShader, Live, ShaderSpec, ShaderUniforms, el};

use crate::Look;

const SOURCE: &str = concat!(include_str!("beam.wgsl"), include_str!("wave.wgsl"));

static WAVE: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_wave"));
static BEND: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_bend"));
static WORDS: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::with_entry_point(SOURCE, "fs_words"));

/// How long all of it takes, in seconds.
pub const LANDING: f32 = 1.5;

/// What the three draw with, to compile before the first words land.
pub fn landing_shaders() -> [ShaderSpec; 3] {
    [WAVE.clone(), BEND.clone(), WORDS.clone()]
}

fn uniforms(look: &Look, now: &Live<f32>, foot: f32, line: f32) -> ShaderUniforms {
    ShaderUniforms::new()
        .live_f32(now)
        .f32(!look.dark as u32 as f32)
        .vec2([foot, line])
}

/// The wave, `now` seconds after the words landed. It fills its parent, rises from
/// `foot` points up it, and takes no click.
pub fn page_wave(look: &Look, key: &str, now: &Live<f32>, foot: f32) -> El {
    let shader = ElementShader::new(&*WAVE)
        .uniforms(uniforms(look, now, foot, 0.0))
        .hide_while_compiling();
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden()
        .shader(shader)
}

/// `page` as [`page_wave`] passes behind it, over the same box.
pub fn bent(look: &Look, page: El, now: &Live<f32>, foot: f32) -> El {
    page.shader(ElementShader::new(&*BEND).uniforms(uniforms(look, now, foot, 0.0)))
}

/// A box of text whose words from `start` on, in its own points, have just landed.
pub fn landed(look: &Look, words: El, now: &Live<f32>, start: &Live<[f32; 2]>, line: f32) -> El {
    words.shader(ElementShader::new(&*WORDS).uniforms(uniforms(look, now, 0.0, line).live_vec2(start)))
}
