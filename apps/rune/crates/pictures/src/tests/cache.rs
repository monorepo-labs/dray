//! `lib/imageCache.test.ts`, case for case. "Revoked" there is bytes let go
//! here, and a watcher is told by what `plan` answers.

use super::*;
use crate::size::Sizes;

/// Every picture is 10×10 here: 400 bytes of pixels.
const DECODED: usize = 400;

struct World {
    cache: Cache,
    sizes: Sizes,
    now: i64,
}

impl World {
    fn new() -> World {
        World::with_budget(BUDGET_BYTES)
    }

    fn with_budget(budget: usize) -> World {
        World {
            cache: Cache::with_budget(budget),
            sizes: Sizes::default(),
            now: 1_000_000,
        }
    }

    fn sized(mut self, keys: &[&str]) -> World {
        for key in keys {
            self.sizes.note(key, 10, 10);
        }
        self
    }

    fn settle(&mut self) -> Vec<String> {
        self.cache.plan(self.now, |key| self.sizes.known(key))
    }

    /// Mounts a copy named `id`, sees it at `view`, and plans.
    fn copy(&mut self, key: &str, id: &str, view: View, distance: f32) {
        self.cache.hold(key, id, self.now);
        self.cache.see(key, id, view, distance, self.now);
        self.settle();
    }

    fn hold(&mut self, key: &str, view: View, distance: f32) {
        self.copy(key, "a", view, distance);
    }

    fn shown(&mut self, key: &str, view: View) {
        self.hold(key, view, 0.0);
        self.cache.remember(key);
        self.settle();
    }

    fn see(&mut self, key: &str, view: View) {
        self.cache.see(key, "a", view, 0.0, self.now);
        self.settle();
    }

    fn release(&mut self, key: &str) {
        self.cache.release(key, "a", false, self.now);
        self.settle();
    }

    fn read(&mut self, key: &str, bytes: &[u8]) -> Source {
        let source = self.cache.read(key, bytes.into());
        self.settle();
        source
    }

    fn held(&self) -> usize {
        self.cache.held_bytes(|key| self.sizes.known(key))
    }

    fn drawn(&self, keys: &[&str]) -> Vec<bool> {
        keys.iter().map(|key| self.cache.is_drawn(key)).collect()
    }

    fn source(&self, key: &str) -> Option<Source> {
        self.cache.cached(key).map(|c| c.source)
    }

    fn freed(&self, source: &Source) -> bool {
        self.cache.bytes(source).is_none()
    }
}

#[test]
fn remembers_a_file_of_drays_own_with_nothing_to_recheck() {
    let mut w = World::new();
    w.shown("/a.png", View::Visible);
    let cached = Cached {
        source: Source::File,
        recheck: false,
        decoded: false,
    };
    assert_eq!(w.cache.cached("/a.png"), Some(cached));
    assert_eq!(w.cache.cached("/b.png"), None);
}

#[test]
fn reads_a_file_once_and_a_recheck_of_the_same_bytes_swaps_nothing() {
    let mut w = World::new();
    w.hold("/tmp/shot.png", View::Visible, 0.0);
    let source = w.read("/tmp/shot.png", &[1, 2, 3]);
    let cached = w.cache.cached("/tmp/shot.png").unwrap();
    assert!(cached.recheck);
    assert_eq!(cached.source, source);
    assert_eq!(w.read("/tmp/shot.png", &[1, 2, 3]), source);
    assert!(!w.freed(&source));
}

#[test]
fn swaps_in_a_rewritten_file_and_lets_the_old_bytes_go_once_nothing_shows_it() {
    let mut w = World::new();
    w.hold("/tmp/shot.png", View::Visible, 0.0);
    let first = w.read("/tmp/shot.png", &[1, 2, 3]);
    let second = w.read("/tmp/shot.png", &[4, 5, 6]);
    assert_ne!(first, second);
    assert_eq!(w.source("/tmp/shot.png"), Some(second));
    assert!(!w.freed(&first));
    assert!(w.cache.is_live("/tmp/shot.png", &first));
    w.release("/tmp/shot.png");
    assert!(w.freed(&first));
}

#[test]
fn keeps_a_picture_past_its_unmount_only_if_it_was_in_view() {
    let mut w = World::new().sized(&["/shown.png", "/scrolled.png"]);
    w.hold("/shown.png", View::Visible, 0.0);
    w.hold("/scrolled.png", View::Near, 0.0);
    let kept = w.read("/shown.png", &[1]);
    let freed = w.read("/scrolled.png", &[2]);
    w.release("/shown.png");
    w.release("/scrolled.png");
    assert_eq!(w.source("/shown.png"), Some(kept.clone()));
    assert_eq!(w.source("/scrolled.png"), None);
    assert!(w.freed(&freed) && !w.freed(&kept));
    assert_eq!(w.held(), 1 + DECODED);
}

#[test]
fn drops_a_kept_picture_two_minutes_after_its_chat_was_left() {
    let mut w = World::new();
    w.hold("/left.png", View::Visible, 0.0);
    let source = w.read("/left.png", &[1]);
    w.release("/left.png");
    assert_eq!(w.cache.next_expiry(), Some(w.now + KEPT_FOR_MS));
    w.now += KEPT_FOR_MS - 1;
    w.settle();
    assert_eq!(w.source("/left.png"), Some(source.clone()));
    w.now += 1;
    w.settle();
    assert_eq!(w.source("/left.png"), None);
    assert!(!w.cache.is_drawn("/left.png"));
    assert!(w.freed(&source));
    assert_eq!(w.held(), 0);
    assert_eq!(w.cache.next_expiry(), None);
}

#[test]
fn keeps_a_picture_whose_chat_was_come_back_to_before_it_expired() {
    let mut w = World::new();
    w.hold("/back.png", View::Visible, 0.0);
    let source = w.read("/back.png", &[1]);
    w.release("/back.png");
    w.now += KEPT_FOR_MS - 1000;
    w.cache.hold("/back.png", "a", w.now);
    w.settle();
    w.now += KEPT_FOR_MS;
    w.settle();
    assert_eq!(w.source("/back.png"), Some(source));
    // Left again: the two minutes start over from here.
    w.see("/back.png", View::Visible);
    w.release("/back.png");
    w.now += KEPT_FOR_MS - 1;
    w.settle();
    assert!(w.source("/back.png").is_some());
    w.now += 1;
    w.settle();
    assert_eq!(w.source("/back.png"), None);
}

#[test]
fn keeps_a_picture_unmounted_before_anything_said_whether_it_was_in_view() {
    let mut w = World::new();
    w.hold("/brief.png", View::Visible, 0.0);
    w.read("/brief.png", &[1]);
    w.release("/brief.png");
    // A switch: mounted, unmounted before the observer reported, mounted again.
    w.cache.hold("/brief.png", "a", w.now);
    w.settle();
    w.release("/brief.png");
    assert!(w.source("/brief.png").is_some());
    w.cache.hold("/brief.png", "a", w.now);
    w.settle();
    assert!(w.cache.is_drawn("/brief.png"));
}

#[test]
fn admits_nothing_new_for_a_copy_the_observer_has_not_reported() {
    let mut w = World::new();
    w.cache.hold("/fresh.png", "a", w.now);
    w.settle();
    assert!(!w.cache.is_drawn("/fresh.png"));
}

#[test]
fn keeps_a_path_two_pictures_show_if_either_unmounts_in_view() {
    let mut w = World::new();
    w.copy("/both.png", "a", View::Visible, 0.0);
    w.copy("/both.png", "b", View::Far, 0.0);
    w.read("/both.png", &[1]);
    w.cache.release("/both.png", "a", false, w.now);
    w.cache.release("/both.png", "b", false, w.now);
    assert!(w.source("/both.png").is_some());
}

#[test]
fn a_row_that_moves_mounts_its_new_copy_before_the_old_one_goes() {
    let mut w = World::new();
    w.hold("/moved.png", View::Visible, 0.0);
    w.cache.hold("/moved.png", "a", w.now);
    w.release("/moved.png");
    assert!(w.cache.is_mounted("/moved.png") && w.cache.is_drawn("/moved.png"));
    w.release("/moved.png");
    assert!(!w.cache.is_mounted("/moved.png"));
}

#[test]
fn forgets_a_file_that_stopped_loading() {
    let mut w = World::new();
    w.shown("/gone.png", View::Visible);
    w.cache.forget("/gone.png");
    assert_eq!(w.source("/gone.png"), None);
}

#[test]
fn remembers_refused_paths_capped() {
    let mut w = World::new();
    w.cache.mark_refused("/tmp/first.png");
    assert!(w.cache.was_refused("/tmp/first.png"));
    for i in 0..1000 {
        w.cache.mark_refused(&format!("/tmp/{i}.png"));
    }
    assert!(!w.cache.was_refused("/tmp/first.png"));
    assert!(w.cache.was_refused("/tmp/999.png"));
}

#[test]
fn moves_a_pictures_revision_on_every_change() {
    let mut w = World::new().sized(&["/tmp/b-01.png"]);
    let rendered = w.cache.revision("/tmp/b-01.png");
    w.hold("/tmp/b-01.png", View::Visible, 0.0);
    assert!(w.cache.is_drawn("/tmp/b-01.png"));
    let seen = w.cache.revision("/tmp/b-01.png");
    assert_ne!(seen, rendered);
    w.see("/tmp/b-01.png", View::Far);
    assert_ne!(w.cache.revision("/tmp/b-01.png"), seen);
}

#[test]
fn remembers_refusals_across_a_launch_so_a_near_picture_of_known_size_reads_ahead() {
    let mut before = World::new();
    before.cache.mark_refused("/home/files/b-14.png");
    before.cache.mark_refused("dray://box/home/files/b-14.png");
    let saved = before.cache.save_refused();
    let mut w = World::new().sized(&["/home/files/b-14.png"]);
    w.cache.load_refused(Some(&saved));
    w.hold("/home/files/b-14.png", View::Near, 500.0);
    assert!(w.cache.was_refused("/home/files/b-14.png"));
    assert!(
        !w.cache.was_refused("dray://box/home/files/b-14.png"),
        "it may only have been away"
    );
    assert!(w.cache.needs_read("/home/files/b-14.png"));
}

#[test]
fn draws_a_picture_near_the_view_and_lets_one_far_off_go() {
    let mut w = World::new().sized(&["/near.png"]);
    w.hold("/near.png", View::Near, 500.0);
    w.hold("/far.png", View::Far, 0.0);
    assert_eq!(w.drawn(&["/near.png", "/far.png"]), [true, false]);
    w.cache.remember("/near.png");
    assert_eq!(w.held(), DECODED);
    // Scrolled far: undrawn, and remembered as Dray's own for when it comes back.
    w.see("/near.png", View::Far);
    assert!(!w.cache.is_drawn("/near.png"));
    let cached = w.cache.cached("/near.png").unwrap();
    assert_eq!((cached.source, cached.decoded), (Source::File, false));
    assert_eq!(w.held(), 0);
}

#[test]
fn frees_a_read_files_bytes_when_its_picture_goes_far_to_read_again_when_near() {
    let mut w = World::new();
    w.hold("/tmp/far.png", View::Visible, 0.0);
    let source = w.read("/tmp/far.png", &[1, 2]);
    w.see("/tmp/far.png", View::Far);
    assert_eq!(w.source("/tmp/far.png"), None);
    assert!(w.freed(&source) && !w.cache.is_live("/tmp/far.png", &source));
    assert_eq!(w.held(), 0);
}

#[test]
fn drops_a_read_that_lands_after_its_picture_went_far() {
    let mut w = World::new();
    w.hold("/tmp/late.png", View::Near, 0.0);
    w.see("/tmp/late.png", View::Far);
    let source = w.read("/tmp/late.png", &[9]);
    assert!(!w.cache.is_live("/tmp/late.png", &source) && w.freed(&source));
    assert_eq!(w.source("/tmp/late.png"), None);
}

#[test]
fn a_read_in_flight_as_its_chat_is_left_lands_into_the_kept_picture() {
    let mut w = World::new();
    w.hold("/tmp/mid.png", View::Visible, 0.0);
    w.cache.release("/tmp/mid.png", "a", true, w.now);
    w.settle();
    let source = w.read("/tmp/mid.png", &[9]);
    assert_eq!(w.source("/tmp/mid.png"), Some(source));
    assert!(w.cache.cached("/tmp/mid.png").unwrap().decoded);
}

#[test]
fn reads_again_when_a_picture_whose_read_was_dropped_while_far_comes_near() {
    let mut w = World::new().sized(&["/tmp/back.png"]);
    w.cache.mark_refused("/tmp/back.png");
    w.hold("/tmp/back.png", View::Near, 100.0);
    w.see("/tmp/back.png", View::Far);
    let dropped = w.read("/tmp/back.png", &[1]);
    w.see("/tmp/back.png", View::Near);
    assert!(w.cache.needs_read("/tmp/back.png"));
    let again = w.read("/tmp/back.png", &[1]);
    assert_ne!(again, dropped);
    assert!(w.cache.is_drawn("/tmp/back.png"));
    assert_eq!(w.source("/tmp/back.png"), Some(again));
}

#[test]
fn needs_a_read_once_a_near_pictures_path_turns_out_refused_not_before() {
    let mut w = World::new().sized(&["/tmp/later.png"]);
    w.hold("/tmp/later.png", View::Near, 100.0);
    assert!(!w.cache.needs_read("/tmp/later.png"));
    w.cache.mark_refused("/tmp/later.png");
    assert!(w.cache.needs_read("/tmp/later.png"));
    w.cache.mark_refused("/tmp/far.png");
    w.hold("/tmp/far.png", View::Far, 0.0);
    assert!(!w.cache.needs_read("/tmp/far.png"));
}

#[test]
fn keeps_a_far_pictures_bytes_while_the_viewer_is_open_on_it() {
    let mut w = World::new();
    w.hold("/tmp/view.png", View::Visible, 0.0);
    let source = w.read("/tmp/view.png", &[1]);
    w.see("/tmp/view.png", View::Viewing);
    assert_eq!(w.source("/tmp/view.png"), Some(source.clone()));
    assert!(!w.freed(&source));
}

#[test]
fn says_when_a_picture_is_drawn_and_let_go() {
    let mut w = World::new();
    w.cache.hold("/w.png", "a", w.now);
    w.cache.see("/w.png", "a", View::Near, 0.0, w.now);
    assert_eq!(w.settle(), ["/w.png"]);
    assert_eq!(w.settle(), [""; 0]);
    w.cache.see("/w.png", "a", View::Far, 0.0, w.now);
    assert_eq!(w.settle(), ["/w.png"]);
}

fn candidate(key: &str, tier: u8, order: f64, cost: usize) -> Candidate {
    Candidate {
        key: key.into(),
        tier,
        order,
        cost,
    }
}

#[test]
fn counts_a_known_size_before_the_picture_ever_decodes() {
    let big = candidate("/big.png", NEAR, 0.0, 2880 * 1800 * 4);
    assert!(rank_drawn(vec![big], 1).is_empty());
}

mod the_budget {
    use super::*;

    /// Fits two pictures.
    const BUDGET: usize = 2 * DECODED;

    #[test]
    fn keeps_the_chat_just_left_over_pictures_near_the_view() {
        let keys = ["/a1.png", "/b1.png", "/b2.png", "/b3.png"];
        let mut w = World::with_budget(BUDGET).sized(&keys);
        w.shown("/a1.png", View::Visible);
        w.release("/a1.png");
        w.shown("/b1.png", View::Visible);
        w.hold("/b2.png", View::Near, 100.0);
        w.hold("/b3.png", View::Near, 200.0);
        assert_eq!(w.drawn(&keys), [true, true, false, false]);
    }

    #[test]
    fn lets_a_chat_left_earlier_go_before_pictures_near_the_view() {
        let keys = ["/old.png", "/last.png", "/near.png"];
        let mut w = World::with_budget(BUDGET).sized(&keys);
        w.shown("/old.png", View::Visible);
        w.release("/old.png");
        w.now += 5000;
        w.shown("/last.png", View::Visible);
        w.release("/last.png");
        w.hold("/near.png", View::Near, 100.0);
        assert_eq!(w.drawn(&keys), [false, true, true]);
        assert_eq!(w.source("/old.png"), None);
    }

    #[test]
    fn lets_the_farthest_near_picture_go_first() {
        let keys = ["/n1.png", "/n2.png", "/n3.png"];
        let mut w = World::with_budget(BUDGET).sized(&keys);
        w.hold("/n3.png", View::Near, 3000.0);
        w.hold("/n1.png", View::Near, 100.0);
        w.hold("/n2.png", View::Near, 900.0);
        assert_eq!(w.drawn(&keys), [true, true, false]);
    }

    #[test]
    fn plans_again_when_a_drawn_pictures_size_grows() {
        let keys = ["/tmp/on.png", "/tmp/n1.png", "/tmp/n2.png"];
        let mut w = World::with_budget(3 * DECODED).sized(&keys);
        w.shown("/tmp/on.png", View::Visible);
        w.hold("/tmp/n1.png", View::Near, 100.0);
        w.hold("/tmp/n2.png", View::Near, 200.0);
        assert_eq!(w.drawn(&keys), [true, true, true]);
        // Rewritten wider under the same name.
        w.sizes.note("/tmp/on.png", 20, 10);
        w.settle();
        assert_eq!(w.drawn(&keys), [true, true, false]);
        assert!(w.held() <= 3 * DECODED);
    }

    #[test]
    fn never_lets_a_picture_on_screen_go_even_past_the_budget() {
        let keys = ["/on1.png", "/on2.png"];
        let mut w = World::with_budget(DECODED / 2).sized(&keys);
        w.shown("/on1.png", View::Visible);
        w.shown("/on2.png", View::Visible);
        assert_eq!(w.drawn(&keys), [true, true]);
        assert_eq!(w.held(), 2 * DECODED);
    }

    #[test]
    fn holds_a_picture_on_screen_in_one_of_two_panes_as_on_screen() {
        let mut w = World::with_budget(DECODED).sized(&["/other.png"]);
        w.shown("/split.png", View::Visible);
        // The same picture in the second pane, scrolled far there.
        w.copy("/split.png", "b", View::Far, 0.0);
        w.shown("/other.png", View::Visible);
        assert_eq!(w.drawn(&["/split.png", "/other.png"]), [true, true]);
    }

    #[test]
    fn freezes_a_hidden_panes_pictures_and_lets_the_longest_hidden_go_first() {
        let keys = ["/h1.png", "/h2.png", "/on.png"];
        let mut w = World::with_budget(BUDGET).sized(&keys);
        w.shown("/h1.png", View::Visible);
        w.see("/h1.png", View::Hidden);
        w.now += 5000;
        w.shown("/h2.png", View::Visible);
        w.see("/h2.png", View::Hidden);
        // Hidden is not let go of: showing the pane draws them at once.
        assert_eq!(w.drawn(&keys), [true, true, false]);
        // But it is no claim on the budget against what is on screen.
        w.shown("/on.png", View::Visible);
        assert_eq!(w.drawn(&keys), [false, true, true]);
        assert!(!w.cache.cached("/h1.png").unwrap().decoded);
    }
}

mod an_open_viewer {
    use super::*;

    #[test]
    fn keeps_the_picture_it_is_on_and_one_step_either_way_wrapping() {
        assert_eq!(viewed_around(5, 2), [1, 2, 3].into());
        assert_eq!(viewed_around(5, 0), [4, 0, 1].into());
        assert_eq!(viewed_around(5, 4), [3, 4, 0].into());
        assert_eq!(viewed_around(1, 0), [0].into());
        assert_eq!(viewed_around(0, 0), HashSet::new());
    }

    /// Where each of `keys` sits with the viewer on `at`, the first `shown` of them on screen.
    fn step(w: &mut World, keys: &[String], shown: usize, at: usize) {
        let around = viewed_around(keys.len(), at);
        for (i, key) in keys.iter().enumerate() {
            let view = match () {
                () if i < shown => View::Visible,
                () if around.contains(&i) => View::Viewing,
                () => View::Far,
            };
            w.cache.see(key, "a", view, 0.0, w.now);
        }
        w.settle();
    }

    #[test]
    fn reads_a_far_picture_of_no_known_size_once_the_viewer_steps_beside_it() {
        let names = ["a.png", "b.png", "c.png", "diagram.svg", "d.png", "e.png"];
        let keys = names.map(|n| format!("/tmp/{n}"));
        let diagram = keys[3].as_str();
        let mut w = World::new();
        w.cache.mark_refused(diagram);
        for key in &keys {
            if key != diagram {
                w.sizes.note(key, 10, 10);
            }
            w.hold(key, View::Far, 0.0);
        }
        step(&mut w, &keys, 1, 0);
        assert!(!w.cache.needs_read(diagram));
        step(&mut w, &keys, 1, 2);
        assert!(w.cache.needs_read(diagram));
        let source = w.read(diagram, b"<svg");
        assert_eq!(w.source(diagram), Some(source.clone()));
        assert!(w.cache.is_drawn(diagram));
        step(&mut w, &keys, 1, 3);
        assert_eq!(w.source(diagram), Some(source));
        assert!(w.cache.is_drawn(diagram));
    }

    #[test]
    fn holds_a_60_picture_message_inside_the_budget() {
        const BYTES: usize = 100;
        let keys: Vec<String> = (0..60).map(|i| format!("/tmp/s{i}.png")).collect();
        let mut w = World::with_budget(3000);
        for (i, key) in keys.iter().enumerate() {
            w.sizes.note(key, 10, 10);
            w.hold(key, if i < 2 { View::Visible } else { View::Far }, 0.0);
        }
        // What each picture does: read while it wants its bytes.
        let open = |w: &mut World, at| {
            step(w, &keys, 2, at);
            for (i, key) in keys.iter().enumerate() {
                if w.cache.wants_bytes(key) && w.source(key).is_none() {
                    w.read(key, &[i as u8; BYTES]);
                }
            }
            assert!(w.held() <= 3000);
        };
        let held = |w: &World, at: &[usize]| at.iter().all(|i| w.source(&keys[*i]).is_some());

        open(&mut w, 30);
        assert!(held(&w, &[29, 30, 31]));
        assert_eq!(keys.iter().filter(|key| w.source(key).is_some()).count(), 5);
        // A step on: the one left behind goes, the next one ahead reads.
        open(&mut w, 31);
        assert!(w.source(&keys[29]).is_none());
        assert!(held(&w, &[30, 31, 32]));
        // A jump down the strip reads the picture it lands on.
        open(&mut w, 50);
        assert!(held(&w, &[49, 50, 51]));
        assert!(w.source(&keys[31]).is_none());
    }
}

mod three_tiers {
    use super::*;

    #[test]
    fn counts_drawn_pictures_at_four_bytes_a_pixel_every_picture_once() {
        let mut w = World::new().sized(&["/on.png"]);
        w.sizes.note("/off.png", 20, 10);
        w.copy("/on.png", "a", View::Visible, 0.0);
        w.copy("/on.png", "b", View::Near, 100.0);
        w.hold("/off.png", View::Near, 300.0);
        assert!(w.cache.is_drawn("/off.png"));
        assert_eq!(w.held(), DECODED + 2 * DECODED);
    }

    #[test]
    fn keeps_a_near_picture_the_budget_cannot_draw_warm() {
        let mut w = World::with_budget(DECODED).sized(&["/tmp/on.png", "/tmp/warm.png"]);
        w.hold("/tmp/on.png", View::Visible, 0.0);
        w.hold("/tmp/warm.png", View::Near, 100.0);
        assert!(!w.cache.is_drawn("/tmp/warm.png"));
        assert!(w.cache.wants_bytes("/tmp/warm.png"));
        let source = w.read("/tmp/warm.png", &[1, 2, 3]);
        assert_eq!(w.source("/tmp/warm.png"), Some(source));
        assert_eq!(w.held(), DECODED + 3);
    }

    #[test]
    fn takes_warm_bytes_off_the_budget_before_drawing_near_pictures() {
        let keys = ["/tmp/a.png", "/tmp/b.png"];
        let mut w = World::with_budget(2 * DECODED).sized(&keys);
        w.hold("/tmp/a.png", View::Near, 100.0);
        w.hold("/tmp/b.png", View::Near, 200.0);
        assert_eq!(w.drawn(&keys), [true, true]);
        w.read("/tmp/a.png", &[1]);
        assert_eq!(w.drawn(&keys), [true, false]);
        assert!(w.cache.wants_bytes("/tmp/b.png"));
    }

    #[test]
    fn counts_a_kept_picture_as_decoded_until_the_page_draws_it_again() {
        let mut w = World::new().sized(&["/kept.png"]);
        w.shown("/kept.png", View::Visible);
        w.release("/kept.png");
        assert!(w.cache.cached("/kept.png").unwrap().decoded);
        assert_eq!(w.held(), DECODED);
        // Switched back: drawn at once, until the observer reports.
        w.cache.hold("/kept.png", "a", w.now);
        w.settle();
        assert!(w.cache.is_drawn("/kept.png"));
        assert!(w.cache.cached("/kept.png").unwrap().decoded);
        w.see("/kept.png", View::Visible);
        assert!(!w.cache.cached("/kept.png").unwrap().decoded);
        assert_eq!(w.held(), DECODED);
    }
}

#[test]
fn ranks_by_tier_then_order_and_always_draws_what_is_on_screen() {
    let picked = rank_drawn(
        vec![
            candidate("near-far", NEAR, 900.0, 5),
            candidate("near-close", NEAR, 10.0, 5),
            candidate("screen", ON_SCREEN, 0.0, 20),
            candidate("left", LEFT_LAST, 0.0, 5),
        ],
        30,
    );
    assert_eq!(picked, ["screen", "left", "near-close"].map(String::from).into());
}
