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

pub struct LensView {
    review: Entity<Review>,
    page: Entity<CodePane>,
    /// Fill: the page you're on takes the whole view, at the core level, where it shows its code.
    filled: bool,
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
            cx.notify();
        });
        Self { review, page, filled: false, _subscription: subscription }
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
                .children(edge.label.clone().filter(|l| !l.is_empty() && review.level < 2).map(|l| div().text_xs().text_color(theme.blue).child(l)))
                .into_any_element(),
        )
    }

    fn side(&self, heading: &'static str, empty: &'static str, edges: Vec<&GEdge>, upstream: bool, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let cards: Vec<AnyElement> = edges.into_iter().filter_map(|e| self.neighbour(e, upstream, cx)).collect();
        v_flex()
            .w(px(300.))
            .flex_none()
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
        let centre = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(format!("{} · CORE {}/{}", placed.pl.band.text().to_uppercase(), placed.ci + 1, review.graph.cores.len())))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .rounded_md()
                    .border_2()
                    .border_color(if placed.pl.band == Band::Core { accent } else { border })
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
        // Connectors: from each card on the left into the focus card, and out of it to each on the right.
        let valid = |edges: &[&GEdge], upstream: bool| edges.iter().filter(|e| review.get(if upstream { &e.from } else { &e.to }).is_some()).count();
        let (ups, downs) = (valid(&up, true), valid(&down, false));
        let (card, line) = (if paged { CARD_PAGED } else { CARD }, muted.opacity(0.7));
        let wires = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let w = f32::from(bounds.size.width);
                // The columns: 24 of padding, 300 of cards, 24 of gap, on each side; the focus card between.
                let (left, right, focus_y) = (324., w - 324., 78.);
                let top = 16. + if paged { 0. } else { 32. } + 23.;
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
                for i in 0..ups {
                    draw((left, top + i as f32 * (card + 8.) + card / 2.), (left + 24., focus_y), window);
                }
                for i in 0..downs {
                    draw((right - 24., focus_y), (right, top + i as f32 * (card + 8.) + card / 2.), window);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let ring = h_flex()
            .relative()
            .child(wires)
            .w_full()
            .when(!paged, |ring| ring.flex_1().min_h_0())
            .items_start()
            .gap_6()
            .px_6()
            .pt_4()
            .child(self.side("relies on", "nothing upstream in this core", up, true, cx).when(!paged, |s| s.pt_8()))
            .child(centre)
            .child(self.side("affects", "nothing downstream in this core", down, false, cx).when(!paged, |s| s.pt_8()));
        v_flex()
            .size_full()
            .child(ring)
            .child(div().flex_none().py_2().child(self.orbit(placed.ci, cx)))
            .when(paged, |lens| lens.child(div().flex_1().min_h_0().border_t_1().border_color(border).child(super::code::kept(&self.page))))
            .into_any_element()
    }
}
