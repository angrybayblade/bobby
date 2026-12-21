//! Lens: the page you're on in the middle, what it relies on to its left, what it affects to its right, and
//! nothing else of the graph (native/WEBAPP.md §4.5).
use super::code::{glyph, CodePane};
use crate::api::{Band, GEdge, GNode};
use crate::model::{Changed, Review};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// A neighbour card's height: with its reason, and without it at the page level.
const CARD: f32 = 84.;
const CARD_PAGED: f32 = 38.;
/// The padding at the ring's sides, a side's width, and the gutter between a side and the focus, where the
/// connectors and their labels go (narrower at the page level, where there are no labels).
const EDGE: f32 = 24.;
const SIDE: f32 = 300.;
const GUTTER: f32 = 88.;
const GUTTER_PAGED: f32 = 60.;
/// How far the ring slides in from, and how long it takes: the web's 60px over --dur.
const SLIDE: f32 = 60.;
const SLIDE_MS: u64 = 320;

pub struct LensView {
    review: Entity<Review>,
    page: Entity<CodePane>,
    /// Fill: the page you're on takes the whole view, at the core level, where it shows its code.
    filled: bool,
    /// The focus and the neighbours either side of it when last drawn: a new focus that was one of them slides
    /// in from that side, so the move feels spatial.
    last: Option<(String, Vec<String>, Vec<String>)>,
    /// The slide under way: from how far right (+) or left (−) the ring starts, and its number, which starts it
    /// afresh.
    slide: Option<(f32, usize)>,
    slides: usize,
    /// Where the focus card was last drawn, in the window: the connectors run to its middle, and their labels sit
    /// halfway along them.
    focus_box: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// Where the ring was last drawn, and the focus card within it, as the labels were placed by.
    placed: std::rc::Rc<std::cell::Cell<Option<(Bounds<Pixels>, Bounds<Pixels>)>>>,
    _subscription: Subscription,
}

impl LensView {
    /// The focused page's code.
    pub fn pane(&self) -> Entity<CodePane> {
        self.page.clone()
    }

    /// Fill, and again to go back. From another level it goes to the core level first.
    pub fn fill(&mut self, cx: &mut Context<Self>) {
        if self.review.read(cx).level != 1 {
            self.filled = true;
            return self.review.update(cx, |r, cx| r.set_level(1, cx));
        }
        self.filled = !self.filled;
        cx.notify();
    }

    /// Leaves a fill, if there is one; answers whether there was.
    pub fn leave_fill(&mut self, cx: &mut Context<Self>) -> bool {
        let filled = self.filled && self.review.read(cx).level == 1;
        if filled {
            self.filled = false;
            cx.notify();
        }
        filled
    }

    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        let focus = review.read(cx).focus.clone();
        let page = cx.new(|cx| CodePane::new(review.clone(), vec![focus], cx));
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| {
            if matches!(change, Changed::Focus | Changed::Graph) {
                let focus = review.read(cx).focus.clone();
                this.page.update(cx, |page, cx| page.set_pages(vec![focus], cx));
            }
            if matches!(change, Changed::Level) && review.read(cx).level != 1 {
                this.filled = false;
            }
            if matches!(change, Changed::Focus | Changed::Level | Changed::Graph) {
                this.note(matches!(change, Changed::Focus), cx);
            }
            cx.notify();
        });
        let mut view = Self { review, page, filled: false, last: None, slide: None, slides: 0, focus_box: Default::default(), placed: Default::default(), _subscription: subscription };
        view.note(false, cx);
        view
    }

    /// Notes the focus and its neighbours; on a move (`moved`) to one of the last ones, starts the slide in from
    /// its side: from the right for what the last focus affects, from the left for what it relies on.
    fn note(&mut self, moved: bool, cx: &mut Context<Self>) {
        let r = self.review.read(cx);
        if r.level == 0 || r.get(&r.focus).is_none() {
            self.last = None;
            self.slide = None;
            return;
        }
        let (up, down) = r.neighbours(&r.focus);
        let left: Vec<String> = up.iter().map(|e| r.canonical(&e.from)).collect();
        let right: Vec<String> = down.iter().map(|e| r.canonical(&e.to)).collect();
        if moved {
            let from = match &self.last {
                Some((was, _, right)) if *was != r.focus && right.contains(&r.focus) => SLIDE,
                Some((was, left, _)) if *was != r.focus && left.contains(&r.focus) => -SLIDE,
                _ => 0.,
            };
            self.slide = None;
            if from != 0. && crate::ui::moves(r.setting("motion", "system")) {
                self.slides += 1;
                self.slide = Some((from, self.slides));
            }
        }
        self.last = Some((r.focus.clone(), left, right));
    }

    /// The overview: what the PR does, and a card per core.
    fn planets(&self, cx: &App) -> AnyElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, accent, hover, ok) = (theme.muted_foreground, theme.border, theme.blue, theme.list_hover, theme.green);
        let here = review.get(&review.focus).map(|p| p.ci);
        let cards = (0..review.graph.cores.len()).filter(|ci| review.core_progress(*ci).1 > 0).map(|ci| {
            let core = &review.graph.cores[ci];
            let pages: Vec<&String> = review.ix.walk.iter().filter(|p| review.get(p).is_some_and(|x| x.ci == ci)).collect();
            let model = self.review.clone();
            v_flex()
                .id(("core", ci))
                .w(px(280.))
                .gap_1()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(if here == Some(ci) { accent } else { border })
                .cursor_pointer()
                .hover(|card| card.bg(hover))
                .on_click(move |_, _, cx| {
                    model.update(cx, |r, cx| {
                        let pages: Vec<String> = r.ix.walk.iter().filter(|p| r.get(p).is_some_and(|x| x.ci == ci)).cloned().collect();
                        if let Some(page) = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first()).cloned() {
                            r.set_focus(&page, Some(1), cx);
                        }
                    })
                })
                // The title and summary can be cut short: hovering either shows it whole, as the web's titles do.
                .child(h_flex().gap_2().child(div().text_xs().text_color(muted).child((ci + 1).to_string())).child({
                    let title = core.title.clone();
                    div().id(("title", ci)).flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(core.title.clone()).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx))
                }))
                .child({
                    let summary = core.summary.clone();
                    div().id(("summary", ci)).h(px(36.)).overflow_hidden().text_sm().text_color(muted).child(core.summary.clone()).tooltip(move |window, cx| {
                        let summary = summary.clone();
                        // A summary runs long: wrapped, so it stays in the window.
                        gpui_kit::component::tooltip::Tooltip::element(move |_, _| div().max_w(px(420.)).child(summary.clone())).build(window, cx)
                    })
                })
                .child(h_flex().gap_1().flex_wrap().children(pages.iter().map(|p| div().size(px(7.)).rounded_full().bg(if review.is_reviewed(p) { ok } else { border }))))
        });
        v_flex()
            .p_8()
            .gap_6()
            .items_center()
            .child(v_flex().max_w(px(640.)).gap_1().items_center().child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child("WHAT THIS PR DOES")).child(div().text_lg().child(review.graph.intent.clone())))
            .child(h_flex().max_w(px(1180.)).gap_3().flex_wrap().justify_center().children(cards))
            .into_any_element()
    }

    fn neighbour(&self, edge: &GEdge, upstream: bool, cx: &App) -> Option<AnyElement> {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, hover, ok) = (theme.muted_foreground, theme.border, theme.list_hover, theme.green);
        let pid = if upstream { &edge.from } else { &edge.to };
        let placed = review.get(pid)?;
        let change = review.node_of(pid).is_some_and(GNode::is_change);
        let reviewed = review.is_reviewed(pid);
        let (model, target) = (self.review.clone(), pid.clone());
        Some(
            v_flex()
                .id(SharedString::from(format!("nb:{pid}")))
                .w_full()
                .max_w(px(320.))
                // A fixed height, so the connectors know where each card's middle is.
                .h(px(if review.level < 2 { CARD } else { CARD_PAGED }))
                .flex_none()
                .overflow_hidden()
                .gap_0p5()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(border)
                .when(reviewed, |card| card.opacity(0.55))
                .cursor_pointer()
                .hover(|card| card.bg(hover))
                .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(&target, None, cx)))
                .child(
                    h_flex()
                        .gap_1p5()
                        .text_sm()
                        .child(div().text_xs().text_color(muted).child(glyph(placed.pl.band, change)))
                        .child(div().flex_1().min_w_0().truncate().child(placed.pl.title.clone()))
                        .when(placed.pl.risk.as_deref() == Some("high"), |row| row.child(div().flex_none().size(px(7.)).rounded_full().bg(cx.theme().red)))
                        .when(reviewed, |row| row.child(div().text_color(ok).child("✓")))
                        .when(placed.pl.repeat_of.is_some(), |row| row.child(div().text_color(muted).child("↺"))),
                )
                .when(review.level < 2, |card| card.child(div().h(px(34.)).overflow_hidden().text_xs().text_color(muted).child(placed.pl.why.clone())))
                .into_any_element(),
        )
    }

    /// A side of the ring. `wide`: the focus card carries its code, and the sides share what it leaves, as the
    /// web's `.ring.wide` (`minmax(200px, 1fr)` each side of a `minmax(480px, 760px)` focus).
    fn side(&self, heading: &'static str, empty: &'static str, edges: Vec<&GEdge>, upstream: bool, wide: bool, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let cards: Vec<AnyElement> = edges.into_iter().filter_map(|e| self.neighbour(e, upstream, cx)).collect();
        v_flex()
            .map(|side| if wide { side.flex_1().min_w(px(200.)) } else { side.w(px(SIDE)).flex_none() })
            .gap_2()
            .when(upstream, |side| side.items_end())
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(heading.to_uppercase()))
            .when(cards.is_empty(), |side| side.child(div().text_sm().text_color(muted).child(empty)))
            .children(cards)
    }

    /// A dot per placement of the core, in band order: where the focus sits among them.
    fn orbit(&self, ci: usize, cx: &App) -> Div {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, accent) = (theme.muted_foreground, theme.blue);
        let core = &review.graph.cores[ci];
        let mut orbit = h_flex().gap_1p5().justify_center().child(div().max_w(px(320.)).truncate().text_xs().text_color(muted).child(core.title.clone()));
        for pl in review.core_placements(core) {
            let pid = review.canonical(&pl.id);
            let change = review.node_of(&pl.id).is_some_and(GNode::is_change);
            let current = pid == review.focus;
            let model = self.review.clone();
            let tip = SharedString::from(format!("{}: {}", pl.band.text(), pl.title));
            orbit = orbit.child(
                div()
                    .id(SharedString::from(format!("dot:{}", pl.id)))
                    .size(px(9.))
                    .rounded_full()
                    .border_1()
                    .border_color(if current { accent } else { muted })
                    .when(change || current, |dot| dot.bg(if current { accent } else { muted }))
                    .when(review.is_reviewed(&pid), |dot| dot.opacity(0.35))
                    .cursor_pointer()
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(&pid, None, cx))),
            );
        }
        orbit
    }
}

impl LensView {
    /// Coming back to the view: as it starts, with nothing filled, unfolded or moved.
    pub fn afresh(&mut self, cx: &mut Context<Self>) {
        self.filled = false;
        cx.notify();
    }

}

impl Render for LensView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, accent) = (theme.muted_foreground, theme.border, theme.blue);
        let Some(placed) = review.get(&review.focus).filter(|_| review.level > 0) else {
            return if review.level == 2 { div().size_full().child(super::code::kept(&self.page)).into_any_element() } else { div().id("planets").size_full().overflow_y_scrollbar().child(self.planets(cx)).into_any_element() };
        };
        let (up, down) = review.neighbours(&review.focus);
        let change = review.node_of(&review.focus).is_some_and(GNode::is_change);
        let paged = review.level == 2;
        let meta = match review.node_of(&review.focus) {
            Some(GNode::Context { location, .. }) => format!("{}:{} · untouched", location.path, location.line),
            Some(node) => {
                let (a, d) = review.stat(&review.focus);
                format!("{} · +{a} −{d}", node.path())
            }
            None => String::new(),
        };
        let model = self.review.clone();
        // With its code the focus takes up to 760px, and no less than 480: the sides give way first, as the web's grid.
        let centre = v_flex()
            .map(|centre| if paged { centre.flex_1().min_w_0() } else { centre.flex_none().flex_shrink(1.).flex_basis(px(760.)).min_w(px(480.)) })
            .h_full()
            .gap_2()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(format!("{} · CORE {}/{}", placed.pl.band.text().to_uppercase(), placed.ci + 1, review.graph.cores.len())))
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .border_2()
                    .border_color(if placed.pl.band == Band::Core { accent } else { border })
                    .child({
                        let focus_box = self.focus_box.clone();
                        canvas(move |bounds, _, _| focus_box.set(Some(bounds)), |_, _, _, _| {}).absolute().size_full()
                    })
                    .child(
                        v_flex()
                            .id("focus-card")
                            .gap_1()
                            .px_4()
                            .py_3()
                            .cursor_pointer()
                            .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_level(2, cx)))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(div().text_color(if placed.pl.band == Band::Core { accent } else { muted }).child(glyph(placed.pl.band, change)))
                                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(placed.pl.title.clone()))
                                    .when(review.is_reviewed(&review.focus), |row| row.child(div().text_color(theme.green).child("✓"))),
                            )
                            .child(div().text_sm().text_color(muted).when(!paged, |t| t.font_family(crate::ui::look(cx).prose)).child(if paged { meta } else { placed.pl.why.clone() })),
                    )
                    .when(!paged, |card| card.child(div().flex_1().min_h_0().border_t_1().border_color(border).child(super::code::kept(&self.page)))),
            );
        if self.filled && !paged {
            return h_flex().size_full().p_3().child(centre).into_any_element();
        }
        // Connectors: from each card on the left into the middle of the focus card, and out of it to each on the
        // right, through the gutters between; an edge's label halfway along its connector, as the web's are.
        let valid: Vec<(bool, usize, Option<String>)> = up.iter().filter(|e| review.get(&e.from).is_some()).enumerate().map(|(i, e)| (true, i, e.label.clone())).chain(down.iter().filter(|e| review.get(&e.to).is_some()).enumerate().map(|(i, e)| (false, i, e.label.clone()))).collect();
        let (card, line, gutter) = (if paged { CARD_PAGED } else { CARD }, muted.opacity(0.7), if paged { GUTTER_PAGED } else { GUTTER });
        // A card's middle, down the ring: below the padding, the side's own padding and its heading.
        let top = 16. + if paged { 0. } else { 32. } + 23.;
        let mid = move |i: usize| top + i as f32 * (card + 8.) + card / 2.;
        let ends: Vec<(bool, usize)> = valid.iter().map(|(upstream, i, _)| (*upstream, *i)).collect();
        let (focus_box, placed_at, me) = (self.focus_box.clone(), self.placed.clone(), cx.entity_id());
        let wires = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let Some(focus) = focus_box.get() else { return };
                // The labels were placed by where the focus was last frame: drawn again where it is now.
                if placed_at.get() != Some((bounds, focus)) {
                    placed_at.set(Some((bounds, focus)));
                    cx.defer(move |cx| cx.notify(me));
                }
                let (left, right, focus_y) = (f32::from(focus.left() - bounds.left()), f32::from(focus.right() - bounds.left()), f32::from(focus.center().y - bounds.top()));
                let draw = |from: (f32, f32), to: (f32, f32), window: &mut Window| {
                    let mid = (from.0 + to.0) / 2.;
                    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                    let mut path = PathBuilder::stroke(px(1.5));
                    path.move_to(at(from.0, from.1));
                    path.cubic_bezier_to(at(to.0, to.1), at(mid, from.1), at(mid, to.1));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, line);
                    }
                };
                for (upstream, i) in &ends {
                    if *upstream {
                        draw((left - gutter, mid(*i)), (left, focus_y), window);
                    } else {
                        draw((right, focus_y), (right + gutter, mid(*i)), window);
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        // Labels only above the page level, where the connectors are long enough to carry them; each wraps within
        // its gutter rather than run over a card.
        let labels: Vec<AnyElement> = match self.placed.get().filter(|_| !paged) {
            Some((ring_at, focus)) => {
                let (left, right, focus_y) = (f32::from(focus.left() - ring_at.left()), f32::from(focus.right() - ring_at.left()), f32::from(focus.center().y - ring_at.top()));
                let l = crate::ui::look(cx);
                valid
                    .iter()
                    .filter_map(|(upstream, i, label)| {
                        let label = label.clone().filter(|t| !t.is_empty())?;
                        let x = if *upstream { left - gutter / 2. } else { right + gutter / 2. };
                        let y = (mid(*i) + focus_y) / 2.;
                        Some(
                            div()
                                .absolute()
                                .left(px(x - gutter / 2. + 4.))
                                .top(px(y - 40.))
                                .w(px(gutter - 8.))
                                .h(px(80.))
                                .flex()
                                .items_center()
                                .justify_center()
                                // Wrapped between words, as the web's: a word longer than the gutter runs past it rather than break.
                                .child(h_flex().max_w(px(gutter - 8.)).flex_wrap().justify_center().gap_x(px(3.)).px(px(4.)).py(px(1.)).rounded(px(1.)).bg(l.bg).text_size(px(11.5)).line_height(px(11.5 * 1.25)).text_color(l.muted).children(label.split_whitespace().map(|word| div().whitespace_nowrap().child(word.to_string())).collect::<Vec<_>>()))
                                .into_any_element(),
                        )
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        let ring = h_flex()
            .relative()
            .child(wires)
            .w_full()
            .when(!paged, |ring| ring.flex_1().min_h_0())
            .items_start()
            .gap(px(gutter))
            .px(px(EDGE))
            .pt_4()
            .child(self.side("relies on", "nothing upstream in this core", up, true, !paged, cx).when(!paged, |s| s.pt_8()))
            .child(centre)
            .child(self.side("affects", "nothing downstream in this core", down, false, !paged, cx).when(!paged, |s| s.pt_8()))
            .children(labels);
        // Moving to a neighbour, the ring slides in from the side it was on, faint at first.
        let ring = match self.slide {
            Some((from, n)) => ring
                .with_animation(("lens-slide", n), Animation::new(std::time::Duration::from_millis(SLIDE_MS)), move |ring, t| {
                    // Ease out: fast away, slow to rest, as the canvas glides.
                    let e = 1. - (1. - t).powi(3);
                    ring.left(px(from * (1. - e))).opacity(0.2 + 0.8 * e)
                })
                .into_any_element(),
            None => ring.into_any_element(),
        };
        v_flex()
            .size_full()
            .child(ring)
            .child(div().flex_none().py_2().child(self.orbit(placed.ci, cx)))
            .when(paged, |lens| lens.child(div().flex_1().min_h_0().border_t_1().border_color(border).child(super::code::kept(&self.page))))
            .into_any_element()
    }
}
