//! The whole app's zoom (`lib/zoom.ts`).

/// Where the level is kept.
pub const KEY: &str = "ade.zoom";

/// Safari's own ladder, so a step lands where a Mac reader expects it to.
pub const STEPS: [f64; 11] = [0.5, 0.75, 0.85, 1.0, 1.15, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// The stored level, or 1 where that is nothing on the ladder's range.
pub fn stored(level: Option<f64>) -> f64 {
    let range = STEPS[0]..=STEPS[STEPS.len() - 1];
    level.filter(|l| range.contains(l)).unwrap_or(1.0)
}

/// One step up or down from `level`, or back to 1 on 0. `None` at either end.
pub fn step(level: f64, dir: i8) -> Option<f64> {
    match dir {
        0 => Some(1.0),
        1.. => STEPS.into_iter().find(|s| *s > level + 1e-6),
        _ => STEPS.into_iter().rev().find(|s| *s < level - 1e-6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_is_walked_a_rung_at_a_time_and_stops_at_its_ends() {
        let mut level = 1.0;
        let mut seen = vec![level];
        while let Some(next) = step(level, 1) {
            level = next;
            seen.push(level);
        }
        assert_eq!(seen, STEPS[3..]);
        assert_eq!(step(0.5, -1), None);
        assert_eq!(step(1.0, -1), Some(0.85));
        assert_eq!(step(2.5, 0), Some(1.0));
    }

    #[test]
    fn a_level_between_rungs_steps_to_the_nearest_on_that_side() {
        assert_eq!(step(1.2, 1), Some(1.25));
        assert_eq!(step(1.2, -1), Some(1.15));
    }

    #[test]
    fn what_is_stored_out_of_range_reads_as_one() {
        assert_eq!(stored(None), 1.0);
        assert_eq!(stored(Some(0.4)), 1.0);
        assert_eq!(stored(Some(3.1)), 1.0);
        assert_eq!(stored(Some(f64::NAN)), 1.0);
        assert_eq!(stored(Some(0.5)), 0.5);
        assert_eq!(stored(Some(3.0)), 3.0);
    }

    #[test]
    fn the_ladder_is_the_react_apps() {
        let ts = include_str!("../../../../desktop/src/lib/zoom.ts");
        let list = ts.split_once("const STEPS = [").expect("the ladder").1;
        let list = list.split_once(']').expect("its end").0;
        let theirs: Vec<f64> = list.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        assert_eq!(theirs, STEPS);
    }
}
