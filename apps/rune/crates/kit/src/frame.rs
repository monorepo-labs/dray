//! The window's geometry: a header over everything, a sidebar on the frame's own
//! fill, and the raised sheets beside it (`AppShell.tsx`, and its rules in `App.css`).
//!
//! It draws what it is given and knows nothing of the app, so Settings can be
//! the same frame round another list.

use std::cell::Cell;

use rune::{Anim, Color, Curve, Easing, El, LineCap, Live, Path, Shadow, Shape, ShapeGradient, col, el, row};
use ui_theme::radius::SHEET;
use ui_theme::shell::{EDGE, GAP, TITLEBAR};

use crate::{Look, shadows};

/// The room the window's buttons take from its right edge, plus a gap
/// (`WindowControls.tsx`). `None` on a Mac, which draws its own on the left.
pub const CONTROLS_TRAIL: Option<f32> = if cfg!(target_os = "macos") {
    None
} else if cfg!(target_os = "windows") {
    Some(140.0)
} else {
    Some(108.0)
};

/// `--tab-r`: the lit tab's top corners and the flare at each foot.
pub const TAB_RADIUS: f32 = 10.0;
/// How far a tall sheet's contents sit below its top, to keep their place.
const RISE: f32 = TITLEBAR - EDGE;

thread_local! {
    static SPLIT_HOST: Live<[f32; 4]> = Live::new([0.0; 4]);
    static LEFT_RESTS: Cell<bool> = const { Cell::new(false) };
}

/// Where the main card and the split cards beside it were last drawn, together,
/// in window points: what a tab let go over them is measured against.
pub fn split_host() -> [f32; 4] {
    SPLIT_HOST.with(Live::get)
}

/// Said while drawing the cards left of the main one where every one of them is
/// hidden: the frame can't see that, and would take the main card for a middle one.
pub fn left_rests() {
    LEFT_RESTS.set(true);
}

/// Rising to a page is quick; settling into a task is a little slower.
/// Tailwind's own `ease-in` and `ease-out`.
fn glide(tall: bool) -> Anim {
    let (secs, easing) = if tall {
        (0.125, Easing::cubic(0.4, 0.0, 1.0, 1.0))
    } else {
        (0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0))
    };
    Curve::tween(secs, easing).into()
}

/// A tab lit as a piece of the sheet under it: its fill, a hairline over the top
/// and sides, and a concave flare at each foot of `flares`' radii, 0 where that
/// side runs straight down into the sheet's. Fills its box, whose foot is the
/// sheet's top; `fill` is a browser page's own colour.
pub fn lit_tab(look: &Look, flares: [f32; 2], fill: Option<Color>) -> El {
    let fill = fill.unwrap_or_else(|| look.tab());
    let hairline = if look.dark { Color::WHITE } else { Color::BLACK };
    let (top, side, foot) = if look.dark {
        (0.18, 0.08, 0.0)
    } else {
        (0.12, 0.06, 0.06)
    };
    let [top, side, foot] = [top, side, foot].map(|a| hairline.alpha(a));
    // Light mode's drops cast from inside the border, laid on its two sides instead.
    let sides = (!look.dark).then(|| [0.08, 0.13].map(|p| shade(look.frame(), p)));
    let body = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .shape_with(move |[w, h], scale| {
            let r = TAB_RADIUS.min(w / 2.0).min(h);
            let outer = format!("M0 {h} V{r} A{r} {r} 0 0 1 {r} 0 H{} A{r} {r} 0 0 1 {w} {r} V{h} Z", w - r);
            let (i, x, stop) = (r - 1.0, w - 1.0, |flare: f32| h - flare);
            // The border's ring, open at the foot and stopping where a flare takes over.
            let ring = format!(
                "M0 {l} V{r} A{r} {r} 0 0 1 {r} 0 H{} A{r} {r} 0 0 1 {w} {r} V{rt} H{x} V{r} A{i} {i} 0 0 0 {} 1 H{r} A{i} {i} 0 0 0 1 {r} V{l} Z",
                w - r,
                w - r,
                l = stop(flares[0]),
                rt = stop(flares[1]),
            );
            let edge = ShapeGradient::linear([0.0, 0.0], [0.0, h], [(0.0, top), (0.45, side), (0.72, foot), (1.0, foot)]);
            let mut shape = Shape::new().fill_path(&Path::from_svg(&outer), fill);
            shape = match sides {
                None => shape.fill_svg_gradient(&ring, edge),
                Some([out, inside]) => {
                    // One device pixel can't hold both halves, and the inner one wins it.
                    let thick = if scale < 1.5 { 1.0 } else { 0.5 };
                    let out = if scale < 1.5 { inside } else { out };
                    let mut s = shape.fill_svg_gradient(&ring, edge);
                    for (x, foot, c) in [
                        (0.0, flares[0], out),
                        (1.0 - thick, flares[0], inside),
                        (w - 1.0, flares[1], inside),
                        (w - thick, flares[1], out),
                    ] {
                        s = s.rect([x, r, thick, (h - foot - r).max(0.0)], c);
                    }
                    s
                }
            };
            for (at, f) in flares.into_iter().enumerate().filter(|(_, f)| *f > 0.0) {
                // The square stands in the border's own column, so the side runs into the curve.
                let (foot_x, dir) = if at == 0 { (1.0, -1.0) } else { (w - 1.0, 1.0) };
                let (far, sweep) = (foot_x + dir * f, if at == 0 { 0 } else { 1 });
                shape = shape.fill_svg(
                    &format!("M{far} {h} A{f} {f} 0 0 {sweep} {foot_x} {} V{h} Z", h - f),
                    fill,
                );
                if foot.a > 0.0 && f > 1.0 {
                    let line = f - 0.75;
                    shape = shape.stroke_svg(
                        &format!("M{far} {} A{line} {line} 0 0 {sweep} {} {}", h - 0.75, far - dir * line, h - f),
                        1.0,
                        LineCap::Butt,
                        foot,
                    );
                }
            }
            shape
        });
    if look.dark {
        return body;
    }
    // Its soft drop, which stops at the sheet it stands on.
    let soft = Shadow {
        blur: 3.0,
        color: Color::BLACK.alpha(0.1),
        ..Shadow::default()
    };
    let cast = el()
        .corners([TAB_RADIUS, TAB_RADIUS, 0.0, 0.0])
        .fill(fill)
        .box_shadow(soft);
    let clip = |flare: f32| Some(if flare > 0.0 { -12.0 } else { 0.0 });
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(
            el().pin(clip(flares[0]), Some(-12.0), clip(flares[1]), Some(0.0))
                .clip_soft(0.0)
                .child(cast.pin(
                    Some(if flares[0] > 0.0 { 12.0 } else { 0.0 }),
                    Some(12.0),
                    Some(if flares[1] > 0.0 { 12.0 } else { 0.0 }),
                    Some(-12.0),
                )),
        )
        .child(body)
}

/// `color-mix(in srgb, c, black p)`.
fn shade(c: Color, p: f32) -> Color {
    use rune::color::{srgb_decode, srgb_encode};
    let dim = |v: f32| srgb_decode(srgb_encode(v) * (1.0 - p));
    Color {
        r: dim(c.r),
        g: dim(c.g),
        b: dim(c.b),
        a: c.a,
    }
}

/// The lit tab a page with no tab row wears over its leftmost card. An end is
/// how far in it stops, to clear what the header holds there; `None` runs down
/// the card's side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageTab {
    pub left: Option<f32>,
    pub right: Option<f32>,
}

impl PageTab {
    /// Whether a card `width` wide has room for it: two feet and a stretch of top.
    pub fn fits(&self, width: f32) -> bool {
        width - self.left.unwrap_or(-1.0) - self.right.unwrap_or(-1.0) >= 2.0 * TAB_RADIUS + 8.0
    }
}

/// A raised card on the frame: 8px round, its contents clipped to that, with the
/// ring and drops the palette gives it.
pub struct Sheet {
    content: El,
    backdrop: Option<El>,
    tall: bool,
    tab: Option<PageTab>,
    corner: f32,
}

impl Sheet {
    pub fn new(content: El) -> Sheet {
        Sheet {
            content,
            backdrop: None,
            tall: false,
            tab: None,
            corner: SHEET,
        }
    }

    /// Behind the contents, and clipped with them.
    pub fn backdrop(mut self, backdrop: Option<El>) -> Self {
        self.backdrop = backdrop;
        self
    }

    /// Reaching up behind the header: its contents start below it all the same.
    pub fn tall(mut self, tall: bool) -> Self {
        self.tall = tall;
        self
    }

    pub fn page_tab(mut self, tab: Option<PageTab>) -> Self {
        self.tab = tab;
        self
    }

    /// The top left corner's radius, which a lit tab on that edge squares.
    pub fn corner(mut self, radius: f32) -> Self {
        self.corner = radius;
        self
    }

    pub fn build(self, look: &Look) -> El {
        let mut corners = [self.corner, SHEET, SHEET, SHEET];
        if let Some(tab) = self.tab {
            corners[0] = if tab.left.is_some() { corners[0] } else { 0.0 };
            corners[1] = if tab.right.is_some() { SHEET } else { 0.0 };
        }
        // The first tab's join raises the lift all along; a page tab's, on its flush sides.
        let tabbed = self.tab.is_none() && self.corner == 0.0;
        let raised = [tabbed || corners[0] == 0.0, tabbed || corners[1] == 0.0];
        let content = col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .corners(corners)
            .clip_corners(corners)
            .fill(look.sheet())
            .child_exit_motion(Anim::INSTANT)
            .children(self.backdrop.map(|b| {
                el().key("backdrop")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .child(b)
            }))
            .child(
                el().key("rise")
                    .w_full()
                    .animated_height(if self.tall { RISE } else { 0.0 }, glide(self.tall)),
            )
            .child(row().key("contents").w_full().grow(1.0).min_h(0.0).child(self.content));
        col()
            .min_w(0.0)
            .min_h(0.0)
            .frame_motion(Anim::INSTANT)
            .child_exit_motion(Anim::INSTANT)
            .children(notches(look, corners))
            .children(edges(look, corners, raised, tabbed))
            .child(content.key("card").frame_motion(Anim::INSTANT))
            .children(self.tab.map(|tab| {
                let end = |at: Option<f32>| Some(at.unwrap_or(-1.0));
                let flare = |at: Option<f32>| if at.is_some() { TAB_RADIUS } else { 0.0 };
                el().key("page-tab")
                    .pin(end(tab.left), Some(2.0 - TITLEBAR), end(tab.right), None)
                    .h(TITLEBAR - 2.0)
                    .a11y_hidden()
                    .child(lit_tab(look, [flare(tab.left), flare(tab.right)], None))
            }))
    }
}

/// The frame's tint outside a sheet's round corners, which its fill leaves bare on glass.
fn notches(look: &Look, corners: [f32; 4]) -> Vec<El> {
    let scrim = look.frame_scrim();
    let at = |i: usize| {
        let (left, top) = (i == 0 || i == 3, i < 2);
        let (r, edge) = (corners[i], |on: bool| on.then_some(0.0));
        el().key(format!("notch/{i}"))
            .pin(edge(left), edge(top), edge(!left), edge(!top))
            .size(r, r)
            .radial_gradient(
                [if left { 1.0 } else { 0.0 }, if top { 1.0 } else { 0.0 }],
                r,
                [
                    (0.0, scrim.alpha(0.0)),
                    ((r - 0.5).max(0.0) / r, scrim.alpha(0.0)),
                    (1.0, scrim),
                ],
            )
    };
    let round = (0..4).filter(|i| look.glass && corners[*i] > 0.0);
    round.map(at).collect()
}

/// The ring round a sheet and the drops under it, in the order CSS lays them.
fn edges(look: &Look, corners: [f32; 4], raised: [bool; 2], tabbed: bool) -> Vec<El> {
    let fit = |e: El| e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).corners(corners);
    let ring = look.shadow("--sheet-ring");
    if ring.is_empty() {
        let ring = look.shadow("--shadow-sheet");
        if look.sheet().a >= 1.0 {
            return vec![shadows(fit(el()), ring).fill(look.sheet())];
        }
        // A sheet that can be seen through: its hairline as a border just outside it,
        // since Rune cuts a shadow round one radius and these corners differ.
        return ring
            .into_iter()
            .map(|s| {
                let out = Some(-s.spread);
                el().pin(out, out, out, out)
                    .corners(corners.map(|r| r + r.min(s.spread)))
                    .border(s.spread, s.color)
            })
            .collect();
    }
    // The lift, all round. It rises under a tab's join, to start there at full
    // strength, and nothing of it shows above the ring.
    let top = |raised: bool| Some(if raised { -1.0 } else { 1.0 });
    let lift = || shadows(el(), look.shadow("--sheet-foot")).fill(look.sheet());
    let strip = |left, right| el().pin(left, Some(-1.0), right, Some(-8.0)).clip_soft(0.0);
    let mut layers = Vec::new();
    if raised[0] == raised[1] {
        let cast = lift()
            .pin(Some(8.0), top(raised[0]), Some(8.0), Some(8.0))
            .corners(corners);
        layers.push(strip(Some(-8.0), Some(-8.0)).child(cast));
    } else {
        // One side flush: the round side keeps its place, and a strip past the flush edge rises.
        let (l, r) = if raised[0] { (0.0, 8.0) } else { (8.0, 0.0) };
        let cast = lift().pin(Some(l), top(false), Some(r), Some(8.0)).corners(corners);
        layers.push(strip(Some(-l), Some(-r)).child(cast));
        let (at, end) = if raised[0] {
            ((Some(-8.0), None), (Some(8.0), None))
        } else {
            ((None, Some(-8.0)), (None, Some(8.0)))
        };
        let cast = lift()
            .pin(end.0, top(true), end.1, Some(8.0))
            .w(40.0)
            .corners([0.0, 0.0, SHEET, SHEET]);
        layers.push(strip(at.0, at.1).w(8.0).child(cast));
    }
    // The lit tab's soft drop along the top alone, cast from the ring's outer
    // edge and handing over to the lift down the sides.
    let glow = el()
        .pin(Some(-1.0), Some(-8.0), Some(-1.0), Some(-8.0))
        .clip_soft(0.0)
        .mask_linear(std::f32::consts::PI, [(0.12, 1.0), (0.22, 0.0)])
        .child(
            shadows(el(), look.shadow("--sheet-glow"))
                .pin(Some(0.0), Some(if tabbed { 8.0 } else { 7.0 }), Some(0.0), Some(7.0))
                .corners(corners.map(|r| r + r.min(1.0)))
                .fill(look.sheet()),
        );
    layers.extend([glow, shadows(fit(el()), ring).fill(look.sheet())]);
    layers
}

/// The raised sheet of a page with no tabs, for a column that starts at the
/// window's top and reaches its right edge (`AppShell`'s `tall`).
///
/// It rises behind the titlebar, its contents holding still. Where Dray draws
/// the window's buttons it would run up under them, so there it stays down and
/// wears one lit tab that stops short of them.
pub fn tall_sheet(look: &Look, content: El) -> El {
    let tab = CONTROLS_TRAIL.map(|trail| PageTab {
        left: None,
        right: Some(trail - 4.0 - EDGE),
    });
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .pt(if tab.is_none() { EDGE } else { TITLEBAR })
        .pr(EDGE)
        .pb(EDGE)
        .child(
            Sheet::new(content)
                .tall(tab.is_none())
                .page_tab(tab)
                .build(look)
                .w_full()
                .grow(1.0),
        )
}

/// A pane beside the main card, in a card of its own. Mounted while shut, so
/// what it holds keeps its place.
pub struct Panel {
    pub content: El,
    pub width: f32,
    pub left: bool,
    pub open: bool,
}

/// The whole window. Every size is React's; `tall` is a page with no tabs to
/// sit in the strip, whose sheet reaches up behind the header.
pub struct AppShell {
    pub header: El,
    pub sidebar: Option<El>,
    /// Where the header's tab row starts with the sidebar shut. A tall page's
    /// card then stays down and wears a lit tab from there instead.
    pub lead: Option<f32>,
    /// The room drawn window buttons take at the header's right end, likewise.
    pub trail: Option<f32>,
    pub tall: bool,
    pub panel: Option<Panel>,
    pub main: El,
    /// The main card's share of the width among split cards, and its floor there.
    pub share: (f32, f32),
    pub backdrop: Option<El>,
    /// The first tab's own corner, where it sits on the main card's edge.
    pub corner: f32,
    /// Split cards, left and right of the main one. They bring their own gaps.
    pub beside: [Vec<El>; 2],
}

impl AppShell {
    pub fn new(header: El, main: El) -> AppShell {
        AppShell {
            header,
            sidebar: None,
            lead: None,
            trail: None,
            tall: false,
            panel: None,
            main,
            share: (1.0, 0.0),
            backdrop: None,
            corner: SHEET,
            beside: [Vec::new(), Vec::new()],
        }
    }

    /// `width` is the window's, and `sidebar` the width it is drawn at.
    pub fn build(self, look: &Look, width: f32, sidebar: f32) -> El {
        let open = self.sidebar.is_some();
        let lead = self.lead.filter(|_| self.tall && !open);
        let trail = self.trail.filter(|_| self.tall);
        let tall = self.tall && lead.is_none() && trail.is_none();
        let [before, after] = self.beside;
        let before_shown = !LEFT_RESTS.take() && !before.is_empty();
        let split = before_shown || !after.is_empty();
        let shown = self.panel.as_ref().filter(|p| p.open);
        let (left, right) = (shown.is_some_and(|p| p.left), shown.is_some_and(|p| !p.left));
        let leftmost = !left && !before_shown;
        let main_width = width - if open { sidebar } else { EDGE } - EDGE - shown.map_or(0.0, |p| p.width + GAP);
        // The leftmost card wears the page's tab, notched round whatever of the
        // header's ends it reaches. The lead is the window's; the card is 8px in.
        let tab = |leftmost: bool, rightmost: bool, card: f32| {
            let end = |at: f32| at - 4.0 - EDGE;
            Some(PageTab {
                left: lead.map(end),
                right: trail.filter(|_| rightmost).map(end),
            })
            .filter(|t| self.tall && !tall && leftmost && t.fits(card))
        };
        let main = Sheet::new(self.main)
            .tall(tall)
            .page_tab(tab(leftmost, !right && !split, main_width))
            .corner(if leftmost { self.corner } else { SHEET })
            .backdrop(self.backdrop)
            .build(look)
            .key("main-sheet")
            .grow(self.share.0)
            .min_w(self.share.1);
        // Under everything, so no sheet's ring is tinted. It shows on glass alone:
        // elsewhere the window's own fill is the frame.
        let scrim = |key: &'static str| el().key(key).fill(look.frame_scrim());
        let between = shown.map(|p| {
            let [near, far] = if p.left {
                [Some(p.width), None]
            } else {
                [None, Some(p.width)]
            };
            scrim("scrim/gap").pin(near, Some(0.0), far, Some(0.0)).w(GAP)
        });
        let mut panes = row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .frame_motion(Anim::INSTANT)
            .instant_entrances()
            .child_exit_motion(Anim::INSTANT)
            .children(between);
        let mut card = self.panel.map(|p| {
            let sheet = Sheet::new(p.content)
                .tall(tall)
                .page_tab(tab(p.left, false, p.width))
                .build(look)
                .key("panel-sheet")
                .w(p.width);
            let gap = el().w(GAP);
            let card = row().key("panel").hidden(!p.open).frame_motion(Anim::INSTANT);
            let card = if p.left {
                card.child(sheet).child(gap)
            } else {
                card.child(gap).child(sheet)
            };
            (p.left, card)
        });
        if let Some((true, _)) = card {
            panes = panes.children(card.take().map(|c| c.1));
        }
        panes = panes
            .child(
                row()
                    .key("split-host")
                    .drawn_rect_into(&SPLIT_HOST.with(Live::clone))
                    .grow(1.0)
                    .min_w(0.0)
                    .min_h(0.0)
                    .frame_motion(Anim::INSTANT)
                    .child_exit_motion(Anim::INSTANT)
                    .children(before)
                    .child(main)
                    .children(after),
            )
            .children(card.map(|c| c.1));
        let side = match self.sidebar {
            // The header floats over its top, so it starts below the header.
            // Over the sheets, for the half of its handle that lies on one.
            Some(list) => col().key("sidebar").w(sidebar).pt(TITLEBAR).paint_order(1).child(list),
            None => el().key("sidebar-edge").w(EDGE),
        };
        col()
            .w_full()
            .h_full()
            .clip_soft(0.0)
            .child(
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child_exit_motion(Anim::INSTANT)
                    .frame_motion(Anim::INSTANT)
                    .child(
                        scrim("scrim/side")
                            .pin(Some(0.0), Some(0.0), None, Some(0.0))
                            .w(if open { sidebar } else { EDGE })
                            .frame_motion(Anim::INSTANT),
                    )
                    .child(
                        scrim("scrim/end")
                            .pin(None, Some(0.0), Some(0.0), Some(0.0))
                            .w(EDGE)
                            .frame_motion(Anim::INSTANT),
                    )
                    .child(side.h_full().frame_motion(Anim::INSTANT).instant_entrances())
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .h_full()
                            .pb(EDGE)
                            .frame_motion(Anim::INSTANT)
                            .child(
                                scrim("scrim/foot")
                                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                                    .h(EDGE)
                                    .frame_motion(Anim::INSTANT),
                            )
                            .child(
                                scrim("strip")
                                    .w_full()
                                    .animated_height(if tall { EDGE } else { TITLEBAR }, glide(tall)),
                            )
                            .child(panes.key("panes")),
                    )
                    .child(el().w(EDGE)),
            )
            .child(self.header.pin(Some(0.0), Some(0.0), Some(0.0), None).h(TITLEBAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_tab_needs_two_feet_and_a_stretch_of_top() {
        // Linux with the sidebar shut: 48 and 108 less the 12px each end gives up.
        let tab = PageTab {
            left: Some(36.0),
            right: Some(96.0),
        };
        assert!(tab.fits(160.0));
        assert!(!tab.fits(159.0));
        assert!(PageTab::default().fits(26.0));
        assert!(!PageTab::default().fits(25.0));
    }
}
