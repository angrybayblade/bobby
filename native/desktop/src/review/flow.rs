//! Flow: a node-link canvas, relies on ← core → affects (native/WEBAPP.md §4.3). Zoomed out, the PR and its cores;
//! in a core, its placements as a tree with the edges drawn, and the focused one's code under it. The web app's
//! canvas zooms and groups cores by module; this one scrolls, and lists the cores.
use super::code::{glyph, CodePane};
use super::outline::tree_of;
use crate::api::{Band, GNode};
use crate::model::{Changed, Review, LOW};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const CARD: (f32, f32) = (250., 78.);
const GUTTER: f32 = 90.;
const GAP: f32 = 14.;
const PAD: f32 = 28.;

pub struct FlowView {
    review: Entity<Review>,
    page: Entity<CodePane>,
    _subscription: Subscription,
}

/// A card's place on the canvas, and what it stands for.
struct Cell {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: CellKind,
}

enum CellKind {
    Pr,
    Core(usize),
    Page(String),
    Low,
}

impl FlowView {
    /// The focused page's code.
    pub fn pane(&self) -> Entity<CodePane> {
        self.page.clone()
    }

    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        let focus = review.read(cx).focus.clone();
        let page = cx.new(|cx| CodePane::new(review.clone(), vec![focus], cx));
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| {
            if matches!(change, Changed::Focus | Changed::Graph) {
                let focus = review.read(cx).focus.clone();
                this.page.update(cx, |page, cx| page.set_pages(vec![focus], cx));
            }
            cx.notify();
        });
        Self { review, page, _subscription: subscription }
    }

    /// The cards, and the edges between them as pairs of cells (from the left one to the right one).
    fn layout(&self, cx: &App) -> (Vec<Cell>, Vec<(usize, usize, bool)>) {
        let review = self.review.read(cx);
        let (mut cells, mut edges) = (Vec::new(), Vec::new());
        let here = review.get(&review.focus).map(|p| p.ci);
        let cores: Vec<usize> = (0..review.graph.cores.len()).filter(|ci| review.core_progress(*ci).1 > 0).collect();
        match here.filter(|_| review.level > 0) {
            // Overview: the PR, and a card per core.
            None => {
                cells.push(Cell { x: PAD, y: PAD, w: 300., h: 96., kind: CellKind::Pr });
                let x = PAD + 300. + GUTTER;
                for (row, ci) in cores.iter().enumerate() {
                    edges.push((0, cells.len(), false));
                    cells.push(Cell { x, y: PAD + row as f32 * (58. + GAP), w: 300., h: 58., kind: CellKind::Core(*ci) });
                }
                if !review.graph.low_signal.is_empty() {
                    cells.push(Cell { x: PAD, y: PAD + 96. + 80., w: 260., h: 38., kind: CellKind::Low });
                }
            }
            // A core: its tree, what it relies on to the left of its core changes, what it affects to the right.
            Some(ci) => {
                let tree = tree_of(review, ci);
                let column = |pid: &str, depth: usize| match review.get(pid).map(|p| p.pl.band) {
                    Some(band) if band.up() => -(depth.max(1) as i32),
                    Some(Band::Core) => 0,
                    _ => depth.max(1) as i32,
                };
                let min = tree.iter().map(|(pid, depth, _)| column(pid, *depth)).min().unwrap_or(0);
                let mut next_row: std::collections::HashMap<i32, usize> = Default::default();
                // The cell of the last card seen at each depth: a card's parent is the last one a level up.
                let mut parents: Vec<usize> = Vec::new();
                for (pid, depth, _) in &tree {
                    let col = column(pid, *depth);
                    parents.truncate(*depth);
                    let parent = parents.last().copied();
                    let row = next_row.get(&col).copied().unwrap_or(0).max(parent.map_or(0, |p| ((cells[p].y - PAD) / (CARD.1 + GAP)).round() as usize));
                    next_row.insert(col, row + 1);
                    let cell = cells.len();
                    cells.push(Cell { x: PAD + (col - min) as f32 * (CARD.0 + GUTTER), y: PAD + row as f32 * (CARD.1 + GAP), w: CARD.0, h: CARD.1, kind: CellKind::Page(pid.clone()) });
                    if let Some(parent) = parent {
                        let hot = review.focus == review.canonical(pid) || matches!(&cells[parent].kind, CellKind::Page(p) if review.canonical(p) == review.focus);
                        edges.push(if cells[parent].x < cells[cell].x { (parent, cell, hot) } else { (cell, parent, hot) });
                    }
                    parents.push(cell);
                }
            }
        }
        (cells, edges)
    }

    fn card(&self, i: usize, cell: &Cell, cx: &App) -> AnyElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, accent, hover, ok) = (theme.muted_foreground, theme.border, theme.blue, theme.list_hover, theme.green);
        let model = self.review.clone();
        let base = v_flex().id(("cell", i)).absolute().left(px(cell.x)).top(px(cell.y)).w(px(cell.w)).h(px(cell.h)).px_3().py_2().gap_0p5().justify_center().rounded_md().border_1().border_color(border).bg(theme.background).overflow_hidden().cursor_pointer().hover(|card| card.bg(hover));
        match &cell.kind {
            CellKind::Pr => {
                let progress = review.progress();
                let cores = (0..review.graph.cores.len()).filter(|ci| review.core_progress(*ci).1 > 0).count();
                base.border_color(accent)
                    .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_level(0, cx)))
                    .child(div().h(px(44.)).overflow_hidden().font_weight(FontWeight::SEMIBOLD).child(review.graph.intent.clone()))
                    .child(div().text_xs().text_color(muted).child(format!("{}/{} reviewed · {cores} core change{}", progress.done, progress.total, if cores == 1 { "" } else { "s" })))
                    .into_any_element()
            }
            CellKind::Core(ci) => {
                let ci = *ci;
                let core = &review.graph.cores[ci];
                let (done, total) = review.core_progress(ci);
                let current = review.get(&review.focus).is_some_and(|p| p.ci == ci);
                base.when(current, |card| card.border_color(accent))
                    .when(done == total, |card| card.opacity(0.55))
                    .on_click(move |_, _, cx| {
                        model.update(cx, |r, cx| {
                            let pages: Vec<String> = r.ix.walk.iter().filter(|p| r.get(p).is_some_and(|x| x.ci == ci)).cloned().collect();
                            if let Some(page) = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first()).cloned() {
                                r.set_focus(&page, Some(1), cx);
                            }
                        })
                    })
                    .child(h_flex().gap_2().child(div().text_xs().text_color(accent).child("◆")).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(core.title.clone())))
                    .child(div().text_xs().text_color(muted).child(format!("core {} · {done}/{total} reviewed", ci + 1)))
                    .into_any_element()
            }
            CellKind::Low => base
                .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(LOW, Some(1), cx)))
                .child(h_flex().gap_2().text_sm().child(div().text_color(muted).child("○")).child("Low-signal changes").when(review.is_reviewed(LOW), |row| row.child(div().text_color(ok).child("✓"))))
                .into_any_element(),
            CellKind::Page(pid) => {
                let Some(placed) = review.get(pid) else { return div().into_any_element() };
                let change = review.node_of(pid).is_some_and(GNode::is_change);
                let current = review.focus == review.canonical(pid);
                let reviewed = review.is_reviewed(pid);
                let meta = match review.node_of(pid) {
                    Some(GNode::Context { location, .. }) => format!("{}:{}", location.path.rsplit('/').next().unwrap_or(""), location.line),
                    Some(node) => {
                        let (a, d) = review.stat(pid);
                        format!("{} · +{a} −{d}", node.path().rsplit('/').next().unwrap_or(""))
                    }
                    None => String::new(),
                };
                let target = pid.clone();
                base.when(current, |card| card.border_2().border_color(accent).shadow_md())
                    .when(placed.pl.band == Band::Core && !current, |card| card.border_color(accent.opacity(0.45)))
                    .when(reviewed && !current, |card| card.opacity(0.5))
                    .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(&target, None, cx)))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_sm()
                            .child(div().flex_none().text_xs().text_color(if placed.pl.band == Band::Core { accent } else { muted }).child(glyph(placed.pl.band, change)))
                            .child(div().flex_1().min_w_0().truncate().when(current, |t| t.font_weight(FontWeight::SEMIBOLD)).child(placed.pl.title.clone()))
                            .when(review.is_flagged(pid), |row| row.child(div().flex_none().text_color(theme.yellow).child("⚑")))
                            .when(reviewed, |row| row.child(div().flex_none().text_color(ok).child("✓")))
                            .when(placed.pl.repeat_of.is_some(), |row| row.child(div().flex_none().text_color(muted).child("↺"))),
                    )
                    .child(div().truncate().text_xs().text_color(muted).child(placed.pl.why.clone()))
                    .child(h_flex().gap_2().text_xs().text_color(muted).child(div().flex_1().min_w_0().truncate().child(meta)).child(div().flex_none().child(placed.pl.band.label())))
                    .into_any_element()
            }
        }
    }
}

impl Render for FlowView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (cells, edges) = self.layout(cx);
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (line, hot_line, border) = (theme.border, theme.muted_foreground, theme.border);
        let level = review.level;
        let width = cells.iter().map(|c| c.x + c.w).fold(400., f32::max) + PAD;
        let height = cells.iter().map(|c| c.y + c.h).fold(120., f32::max) + PAD;
        // Each edge leaves the middle of its left card's right side for the middle of its right card's left side.
        let curves: Vec<(Point<Pixels>, Point<Pixels>, bool)> = edges.iter().map(|(a, b, hot)| (point(px(cells[*a].x + cells[*a].w), px(cells[*a].y + cells[*a].h / 2.)), point(px(cells[*b].x), px(cells[*b].y + cells[*b].h / 2.)), *hot)).collect();
        let wires = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                for (from, to, hot) in curves {
                    let (from, to) = (bounds.origin + from, bounds.origin + to);
                    let mid = (from.x + to.x) / 2.;
                    let mut path = PathBuilder::stroke(px(if hot { 2. } else { 1.5 }));
                    path.move_to(from);
                    path.cubic_bezier_to(to, point(mid, from.y), point(mid, to.y));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, if hot { hot_line } else { line });
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let world = div().relative().w(px(width)).h(px(height)).flex_none().child(wires).children(cells.iter().enumerate().map(|(i, cell)| self.card(i, cell, cx)));
        let stage = div().id("flow").size_full().overflow_scrollbar().child(world);
        let paged = level > 0 && review.focus != crate::model::DONE;
        v_flex()
            .size_full()
            .child(div().w_full().when(!paged, |s| s.flex_1().min_h_0()).when(paged && level == 1, |s| s.h(relative(0.42)).flex_none()).when(paged && level == 2, |s| s.h(px(200.)).flex_none()).child(stage))
            .when(paged, |view| view.child(div().flex_1().min_h_0().border_t_1().border_color(border).child(self.page.clone())))
    }
}
