//! What the engine is measured to use. In a process of its own: the client's folders are the process's.

mod rig;

use std::time::{Duration, Instant};

use ui_pages::{Chromium, memory};

use rig::{Rig, site_of};

/// Thirty pictures of 2048 by 2048 with their smaller copies, on the graphics card: 640 MB.
const HEAVY: &str = "<canvas></canvas><script>
const gl = document.querySelector('canvas').getContext('webgl2');
const pixels = new Uint8Array(2048 * 2048 * 4).fill(200);
window.kept = gl && Array.from({ length: 30 }, () => {
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2048, 2048, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  gl.generateMipmap(gl.TEXTURE_2D);
  return texture;
});
gl?.finish();
</script>";

const MB: u64 = 1 << 20;

#[test]
#[ignore = "needs a browser engine built from engine/"]
fn a_heavy_page_is_measured_and_gives_its_memory_back() {
    let root = std::env::temp_dir().join(format!("ui-pages-memory-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let heavy = |path: &str| if path == "/heavy" { HEAVY.into() } else { String::new() };
    let mut r = Rig::new(&root, &site_of(heavy));
    r.pages.download();
    let start = Instant::now();
    while !matches!(r.pages.chromium(), Chromium::Ready { .. }) {
        assert!(start.elapsed() < Duration::from_secs(60), "no engine");
        r.wait(50);
    }
    r.open("profile-default", "/light");
    r.wait(1000);
    let light = memory().expect("an engine to measure");

    let tab = r.open("profile-default", "/heavy");
    assert_eq!(r.eval(tab, "kept?.length"), 30, "no WebGL here");
    r.wait(1000);
    let asked = Instant::now();
    let heavy = memory().unwrap();
    let took = asked.elapsed();

    r.pages.close(tab);
    let after = r.until("memory back", |_| {
        memory().filter(|after| *after < light + (heavy - light) / 4)
    });
    println!(
        "light {} MB, heavy {} MB, after {} MB; read in {took:?}",
        light / MB,
        heavy / MB,
        after / MB
    );
    assert!(heavy > light + 500 * MB, "{} MB, then {} MB", light / MB, heavy / MB);
    let _ = std::fs::remove_dir_all(&root);
}
