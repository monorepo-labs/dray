use rune::native_surface::{ColorInfo, Matrix};

use super::*;

fn colour(matrix: Matrix, transfer: Transfer) -> ColorInfo {
    ColorInfo {
        matrix,
        transfer,
        gamut: ColorGamut::Srgb,
    }
}

fn frame(w: u32, h: u32, format: Format, color: ColorInfo, planes: [Vec<u8>; 2]) -> VideoFrame {
    VideoFrame::from_bytes(ByteFrame::new(w, h, format, color, planes), 1).unwrap()
}

/// Left half red, right half blue, blue first as a Mac's posters are.
fn halves(w: u32, h: u32) -> VideoFrame {
    let row = (0..w).flat_map(|x| if x < w / 2 { [0, 0, 255, 255] } else { [255, 0, 0, 255] });
    let row: Vec<u8> = row.collect();
    frame(
        w,
        h,
        Format::Bgra,
        colour(Matrix::Bt709, Transfer::Srgb),
        [row.repeat(h as usize), Vec::new()],
    )
}

#[test]
fn a_still_has_the_size_asked_for_and_the_frames_colours() {
    let (w, h, rgb) = shrink(&halves(192, 108), (96, 54)).unwrap();
    assert_eq!((w, h, rgb.len()), (96, 54, 96 * 54 * 3));
    assert_eq!(rgb[..3], [255, 0, 0]);
    assert_eq!(rgb[95 * 3..96 * 3], [0, 0, 255]);
}

#[test]
fn a_still_is_never_larger_than_its_frame() {
    let (w, h, _) = shrink(&halves(192, 108), (1920, 1080)).unwrap();
    assert_eq!((w, h), (192, 108));
}

#[test]
fn a_size_that_does_not_divide_averages_every_pixel_it_covers() {
    // 0 and 200 in turn, which three pixels out of eight still mix.
    let row: Vec<u8> = (0..8).map(|x| if x % 2 == 0 { 0 } else { 200 }).collect();
    let out = boxes(&row.repeat(4), 8, 1, (8, 4), (3, 2));
    assert_eq!(out.len(), 6);
    assert!(out.iter().all(|v| (60..=140).contains(v)), "{out:?}");
}

#[test]
fn brightness_and_tint_become_the_colours_rune_draws() {
    for matrix in [Matrix::Bt601, Matrix::Bt709] {
        for transfer in [Transfer::Srgb, Transfer::Bt709] {
            for (y, u, v) in [
                (16, 128, 128),
                (235, 128, 128),
                (120, 90, 200),
                (81, 90, 240),
                (60, 160, 110),
            ] {
                let color = colour(matrix, transfer);
                let tint: Vec<u8> = [u, v].repeat(8 * 4);
                let of = frame(16, 8, Format::Nv12Video, color, [vec![y; 16 * 8], tint]);
                let (_, _, rgb) = shrink(&of, (8, 4)).unwrap();
                let lit = rune::native_surface::nv12_reference(y, u, v, Format::Nv12Video, color);
                for (ours, theirs) in rgb.iter().zip(lit) {
                    let ours = linear(f32::from(*ours) / 255.0, Transfer::Srgb);
                    assert!((ours - theirs.clamp(0.0, 1.0)).abs() < 0.012, "{ours} for {theirs}");
                }
            }
        }
    }
}

#[test]
fn a_frame_in_high_range_is_left_to_others() {
    let bright = frame(
        4,
        4,
        Format::Bgra,
        colour(Matrix::Bt709, Transfer::Pq),
        [vec![0; 64], Vec::new()],
    );
    assert!(shrink(&bright, (2, 2)).is_none());
}

#[test]
fn a_frame_on_its_side_is_turned_upright() {
    let turned = |by| {
        let on_side = halves(4, 2);
        let of = on_side.as_strided_bytes().unwrap().frame;
        let copy = ByteFrame::new(4, 2, of.format, of.color, of.planes.clone());
        let surface = rune::native_surface::NativeSurface::new();
        surface.push_bytes_oriented(copy, 1, by).unwrap();
        let (w, h, rgb) = shrink(&surface.latest_video_frame().unwrap(), (100, 100)).unwrap();
        let red = rgb.as_chunks::<3>().0.iter().map(|p| p[0] > 0);
        (w, h, red.collect::<Vec<_>>())
    };
    let (y, n) = (true, false);
    assert_eq!(turned(Orient::ROTATE_90_CW), (2, 4, vec![y, y, y, y, n, n, n, n]));
    assert_eq!(turned(Orient::ROTATE_270_CW), (2, 4, vec![n, n, n, n, y, y, y, y]));
    assert_eq!(turned(Orient::ROTATE_180), (4, 2, vec![n, n, y, y, n, n, y, y]));
}

#[test]
fn a_retina_still_takes_a_fraction_of_its_frame() {
    let (w, h, rgb) = shrink(&halves(1920, 1080), (1366, 768)).unwrap();
    let still = rested(w, h, &rgb);
    assert!(still.bytes() < 400_000, "{} bytes", still.bytes());
    assert_eq!(still.small.size(), (200, 112));
}

#[test]
fn one_no_larger_than_its_small_copy_is_that_copy() {
    let still = rested(171, 96, &[9; 171 * 96 * 3]);
    assert!(still.file.is_none());
    assert_eq!(still.small.size(), (171, 96));
}
