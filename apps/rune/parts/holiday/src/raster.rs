//! Fills shapes, where React has a canvas do it.

/// How much of each px is covered, 0 to 1.
pub struct Mask {
    pub w: usize,
    pub h: usize,
    px: Vec<f32>,
}

/// Lines to a px down, and exact along each.
const LINES: usize = 8;

impl Mask {
    pub fn new(w: usize, h: usize) -> Mask {
        Mask {
            w,
            h,
            px: vec![0.0; w * h],
        }
    }

    pub fn at(&self, x: usize, y: usize) -> f64 {
        f64::from(self.px[y * self.w + x])
    }

    /// Lays a shape over what is there, its outlines filled by winding.
    pub fn fill(&mut self, outlines: &[Vec<[f64; 2]>]) {
        let mut shape = vec![0.0_f32; self.w];
        for y in 0..self.h {
            shape.fill(0.0);
            for line in 0..LINES {
                let at = y as f64 + (line as f64 + 0.5) / LINES as f64;
                let mut crossed: Vec<(f64, i32)> = outlines.iter().flat_map(|o| crossings(o, at)).collect();
                crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut wound = 0;
                for pair in crossed.windows(2) {
                    wound += pair[0].1;
                    if wound != 0 {
                        cover(&mut shape, pair[0].0, pair[1].0);
                    }
                }
            }
            for (to, much) in self.px[y * self.w..].iter_mut().zip(&shape) {
                *to += (1.0 - *to) * much.min(1.0);
            }
        }
    }
}

/// Where an outline crosses `y`, and which way.
fn crossings(outline: &[[f64; 2]], y: f64) -> impl Iterator<Item = (f64, i32)> {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).filter_map(move |(a, b)| {
        let way = match (a[1] <= y, b[1] <= y) {
            (true, false) => 1,
            (false, true) => -1,
            _ => return None,
        };
        Some((a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]), way))
    })
}

fn cover(line: &mut [f32], from: f64, to: f64) {
    let (from, to) = (from.max(0.0), to.min(line.len() as f64));
    let mut x = from as usize;
    while (x as f64) < to {
        let part = (to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0);
        line[x] += (part / LINES as f64) as f32;
        x += 1;
    }
}

/// An SVG path of `M`, `L`, `H`, `V`, `C` and `Z`, which is all the logo has, as
/// outlines of short straight lines, each point put through `place`.
pub fn letter(d: &str, place: impl Fn([f64; 2]) -> [f64; 2]) -> Vec<Vec<[f64; 2]>> {
    let mut outlines: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut at = [0.0; 2];
    for part in d
        .split_inclusive(|c: char| c.is_ascii_uppercase())
        .collect::<Vec<_>>()
        .windows(2)
    {
        let command = part[0].chars().last();
        let said = part[1].trim_end_matches(|c: char| c.is_ascii_uppercase());
        let n: Vec<f64> = said.split([' ', ',']).filter_map(|v| v.parse().ok()).collect();
        let mut to: Vec<[f64; 2]> = Vec::new();
        match command {
            Some('M') => {
                outlines.push(Vec::new());
                to.push([n[0], n[1]]);
            }
            Some('L') => to.extend(n.as_chunks::<2>().0.iter().map(|p| [p[0], p[1]])),
            Some('H') => to.extend(n.iter().map(|x| [*x, at[1]])),
            Some('V') => to.extend(n.iter().map(|y| [at[0], *y])),
            Some('C') => {
                for c in n.as_chunks::<6>().0 {
                    let from = to.last().copied().unwrap_or(at);
                    to.extend((1..=12).map(|step| {
                        let t = f64::from(step) / 12.0;
                        let u = 1.0 - t;
                        std::array::from_fn(|a| {
                            u * u * u * from[a]
                                + 3.0 * u * u * t * c[a]
                                + 3.0 * u * t * t * c[2 + a]
                                + t * t * t * c[4 + a]
                        })
                    }));
                }
            }
            _ => {}
        }
        at = to.last().copied().unwrap_or(at);
        if let Some(outline) = outlines.last_mut() {
            outline.extend(to.into_iter().map(&place));
        }
    }
    outlines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_with_a_hole_covers_what_it_should() {
        let mut mask = Mask::new(10, 10);
        mask.fill(&letter("M1 1H9V9H1V1ZM3 3V7H7V3H3Z", |p| p));
        assert_eq!(
            (mask.at(0, 5), mask.at(2, 5), mask.at(5, 5), mask.at(8, 8)),
            (0.0, 1.0, 0.0, 1.0)
        );
        let all: f64 = (0..100).map(|n| mask.at(n % 10, n / 10)).sum();
        assert!((all - 48.0).abs() < 1e-6);
    }

    #[test]
    fn an_edge_part_way_over_a_px_covers_part_of_it() {
        let mut mask = Mask::new(2, 2);
        mask.fill(&letter("M0 0H1.25V1.5H0V0Z", |p| p));
        assert_eq!((mask.at(0, 0), mask.at(1, 0), mask.at(0, 1)), (1.0, 0.25, 0.5));
    }
}
