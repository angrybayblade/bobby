//! Outline: the change tree on the left, a reading pane on the right (native/WEBAPP.md §4.4).
use super::code::{glyph, CodePane};
use crate::api::{Band, GNode, BANDS};
use crate::model::{Changed, Review, LOW};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};

pub struct OutlineView {
    review: Entity<Review>,
    /// The focused page's code.
    page: Entity<CodePane>,
    /// The reading pane takes the whole width.
    pub filled: bool,
    /// Parents whose long lists of children you've opened.
    expanded: HashSet<String>,
    /// The rail's scroll, and the focus it last scrolled to.
    rail_scroll: ScrollHandle,
    /// The story's scroll, and the step it was last brought to.
    story_scroll: ScrollHandle,
    story_at: String,
    scrolled_to: String,
    _subscription: Subscription,
}

/// A core's placements as a tree, depth first: each with its depth and the edge label that ties it to its parent.
/// Code a change relies on nests under what it feeds, as what it affects nests under what affects it.
pub fn tree_of(review: &Review, ci: usize) -> Vec<(String, usize, Option<String>)> {
    let core = &review.graph.cores[ci];
    let placements: Vec<_> = review.core_placements(core).collect();
    let ids: HashSet<&str> = placements.iter().map(|p| p.id.as_str()).collect();
    let edges: Vec<_> = review.edges_of(&core.id).collect();
    let mut parent: HashMap<&str, (&str, Option<String>)> = HashMap::new();
    for pl in placements.iter().filter(|p| p.band != Band::Core) {
        let edge = if pl.band.up() { edges.iter().find(|e| e.from == pl.id).map(|e| (e.to.as_str(), e.label.clone())) } else { edges.iter().find(|e| e.to == pl.id).map(|e| (e.from.as_str(), e.label.clone())) };
        if let Some((to, label)) = edge.filter(|(to, _)| *to != pl.id && ids.contains(to)) {
            parent.insert(&pl.id, (to, label));
        }
    }
    let mut rows = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    fn visit<'a>(id: &'a str, depth: usize, placements: &[&'a crate::api::GPlacement], parent: &HashMap<&'a str, (&'a str, Option<String>)>, seen: &mut HashSet<&'a str>, rows: &mut Vec<(String, usize, Option<String>)>) {
        if !seen.insert(id) {
            return;
        }
        rows.push((id.to_string(), depth, parent.get(id).and_then(|p| p.1.clone())));
        for child in placements.iter().filter(|p| parent.get(p.id.as_str()).is_some_and(|x| x.0 == id)) {
            visit(&child.id, depth + 1, placements, parent, seen, rows);
        }
    }
    for pl in placements.iter().filter(|p| !parent.contains_key(p.id.as_str())) {
        visit(&pl.id, 0, &placements, &parent, &mut seen, &mut rows);
    }
    for pl in &placements {
        visit(&pl.id, 0, &placements, &parent, &mut seen, &mut rows); // what a cycle left out
    }
    rows
}

impl OutlineView {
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
        Self { review, page, filled: false, expanded: HashSet::new(), rail_scroll: ScrollHandle::new(), story_scroll: ScrollHandle::new(), story_at: String::new(), scrolled_to: String::new(), _subscription: subscription }
    }

    /// The rail, and which of its rows is the one you're on.
    fn rail(&self, this: WeakEntity<Self>, cx: &App) -> (Div, Option<usize>) {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, hover, active, ok, accent) = (theme.muted_foreground, theme.border, theme.list_hover, theme.list_active, theme.green, theme.blue);
        let here = review.get(&review.focus).map(|p| p.ci);
        let mut rail = v_flex().w_full().p_2().gap_0p5();
        let (mut rows, mut at) = (0usize, None);
        for (ci, core) in review.graph.cores.iter().enumerate() {
            let pages: Vec<&String> = review.ix.walk.iter().filter(|p| review.get(p).is_some_and(|x| x.ci == ci)).collect();
            if pages.is_empty() {
                continue;
            }
            let (done, total) = review.core_progress(ci);
            let open = here == Some(ci) && review.level > 0;
            let model = self.review.clone();
            rows += 1;
            rail = rail.child(
                v_flex()
                    .id(("core", ci))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|row| row.bg(hover))
                    .on_click(move |_, _, cx| {
                        model.update(cx, |r, cx| {
                            let pages: Vec<String> = r.ix.walk.iter().filter(|p| r.get(p).is_some_and(|x| x.ci == ci)).cloned().collect();
                            if let Some(page) = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first()).cloned() {
                                r.set_focus(&page, Some(1), cx);
                            }
                        })
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .text_sm()
                            .child(div().w(px(22.)).flex_none().text_xs().text_color(muted).child(format!("{:02}", ci + 1)))
                            .child(div().flex_1().min_w_0().truncate().when(open, |t| t.font_weight(FontWeight::SEMIBOLD)).child(core.title.clone()))
                            .child(div().flex_none().text_xs().text_color(muted).child(format!("{done}/{total}"))),
                    )
                    .when(!open && total > 1, |block| block.child(h_flex().pl(px(30.)).pt_1().gap_1().flex_wrap().children(pages.iter().map(|p| div().size(px(6.)).rounded_full().bg(if review.is_reviewed(p) { ok } else { border }))))),
            );
            if !open {
                continue;
            }
            let (mut last_band, mut last_via) = (None, None);
            let tree = tree_of(review, ci);
            // A parent with more than seven children shows six, then "+N more", unless you're among the rest.
            let mut parent_of: Vec<Option<usize>> = Vec::with_capacity(tree.len());
            let mut stack: Vec<usize> = Vec::new();
            for (i, row) in tree.iter().enumerate() {
                stack.truncate(row.1);
                parent_of.push(stack.last().copied());
                stack.push(i);
            }
            let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
            for (i, parent) in parent_of.iter().enumerate() {
                if let Some(parent) = parent {
                    children.entry(*parent).or_default().push(i);
                }
            }
            let under = |root: usize, i: usize| {
                let mut at = Some(i);
                while let Some(x) = at {
                    if x == root {
                        return true;
                    }
                    at = parent_of[x];
                }
                false
            };
            let focus_row = tree.iter().position(|row| review.canonical(&row.0) == review.focus);
            let mut hidden: HashSet<usize> = HashSet::new();
            let mut more: HashMap<usize, (usize, String, usize)> = HashMap::new(); // after this row: how many, whose, at what depth
            // Each direction folds on its own: what a page relies on, and what it affects.
            for (parent, all) in &children {
                for up in [true, false] {
                    let kids: Vec<usize> = all.iter().copied().filter(|k| review.get(&tree[*k].0).is_some_and(|p| p.pl.band.up()) == up).collect();
                    let key = format!("{}:{}", tree[*parent].0, if up { "up" } else { "down" });
                    let rest = &kids[6.min(kids.len())..];
                    if kids.len() <= 7 || self.expanded.contains(&key) || rest.iter().any(|k| focus_row.is_some_and(|f| under(*k, f))) {
                        continue;
                    }
                    for i in 0..tree.len() {
                        if rest.iter().any(|k| under(*k, i)) {
                            hidden.insert(i);
                        }
                    }
                    let last_shown = (0..tree.len()).filter(|i| under(kids[5], *i)).max().unwrap_or(kids[5]);
                    more.insert(last_shown, (rest.len(), key, tree[kids[0]].1));
                }
            }
            for (row_ix, (pid, depth, via)) in tree.clone().into_iter().enumerate() {
                if hidden.contains(&row_ix) {
                    continue;
                }
                let more_here = more.get(&row_ix).cloned();
                let Some(placed) = review.get(&pid) else { continue };
                let change = review.node_of(&pid).is_some_and(GNode::is_change);
                let current = review.focus == review.canonical(&pid);
                let reviewed = review.is_reviewed(&pid);
                let (model, target) = (self.review.clone(), pid.clone());
                let why = SharedString::from(format!("{} · {}", placed.pl.band.label(), placed.pl.why));
                let band = (last_band != Some(placed.pl.band)).then_some(placed.pl.band);
                let label = via.clone().filter(|v| !v.is_empty() && last_via.as_ref() != Some(v));
                last_band = Some(placed.pl.band);
                last_via = via;
                if current {
                    at = Some(rows);
                }
                rows += 1;
                rail = rail.child(
                    h_flex()
                        .id(SharedString::from(format!("row:{pid}")))
                        .h(px(26.))
                        .pl(px(14. + 18. * depth as f32))
                        .pr_2()
                        .gap_1p5()
                        .rounded_md()
                        .text_sm()
                        .cursor_pointer()
                        .when(current, |row| row.bg(active).border_l_2().border_color(accent))
                        .hover(|row| row.bg(hover))
                        .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(why.clone()).build(window, cx))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |r, cx| {
                                let level = r.level.max(1);
                                r.set_focus(&target, Some(level), cx)
                            })
                        })
                        .child(div().flex_none().text_xs().text_color(if placed.pl.band == Band::Core { accent } else { muted }).child(glyph(placed.pl.band, change)))
                        .child(div().flex_1().min_w_0().truncate().when(reviewed, |t| t.text_color(muted)).child(placed.pl.title.clone()))
                        .when(placed.pl.risk.as_deref() == Some("high"), |row| row.child(div().flex_none().size(px(7.)).rounded_full().bg(cx.theme().red)))
                        .children(label.map(|l| div().flex_none().max_w(px(90.)).truncate().text_xs().text_color(muted).child(l)))
                        .children(band.map(|b| div().flex_none().text_xs().text_color(muted).child(b.label())))
                        .when(review.is_flagged(&pid), |row| row.child(div().flex_none().text_color(theme.yellow).child("⚑")))
                        .when(reviewed, |row| row.child(div().flex_none().text_color(ok).child("✓")))
                        .when(placed.pl.repeat_of.is_some(), |row| row.child(div().flex_none().text_color(muted).child("↺"))),
                );
                if let Some((n, parent, depth)) = more_here {
                    let this = this.clone();
                    rows += 1;
                    rail = rail.child(
                        div()
                            .id(SharedString::from(format!("more:{parent}")))
                            .h(px(24.))
                            .pl(px(14. + 18. * depth as f32))
                            .text_xs()
                            .text_color(muted)
                            .cursor_pointer()
                            .hover(|row| row.text_color(accent))
                            .on_click(move |_, _, cx| {
                                this.update(cx, |this, cx| {
                                    this.expanded.insert(parent.clone());
                                    cx.notify();
                                })
                                .ok();
                            })
                            .child(format!("+{n} more")),
                    );
                }
            }
        }
        if !review.graph.low_signal.is_empty() {
            let model = self.review.clone();
            rail = rail.child(
                h_flex()
                    .id("low")
                    .h(px(26.))
                    .px_2()
                    .gap_1p5()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .when(review.focus == LOW, |row| row.bg(active))
                    .hover(|row| row.bg(hover))
                    .on_click(move |_, _, cx| {
                        model.update(cx, |r, cx| {
                            let level = r.level.max(1);
                            r.set_focus(LOW, Some(level), cx)
                        })
                    })
                    .child(div().text_xs().text_color(muted).child("○"))
                    .child(div().flex_1().child("Low-signal changes"))
                    .when(review.is_reviewed(LOW), |row| row.child(div().text_color(ok).child("✓"))),
            );
        }
        (rail, at)
    }

    /// The overview: what the PR does, and its cores.
    fn overview(&self, cx: &App) -> AnyElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, accent, hover) = (theme.muted_foreground, theme.border, theme.blue, theme.list_hover);
        let progress = review.progress();
        let cores: Vec<usize> = (0..review.graph.cores.len()).filter(|ci| review.core_progress(*ci).1 > 0).collect();
        let here = review.get(&review.focus).map(|p| p.ci);
        let mut lede = format!("{} core change{} · {}/{} reviewed", cores.len(), if cores.len() == 1 { "" } else { "s" }, progress.done, progress.total);
        if progress.mins > 0 {
            lede.push_str(&format!(" · about {} min left", progress.mins));
        }
        lede.push_str(&format!(". Press {} to open the highlighted one.", super::keys::cap(&review.settings, "zoomIn")));
        v_flex()
            .max_w(px(760.))
            .p_6()
            .gap_3()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child("WHAT THIS PR DOES"))
            .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(review.graph.intent.clone()))
            .child(div().text_color(muted).child(lede))
            .children(cores.into_iter().map(|ci| {
                let core = &review.graph.cores[ci];
                let (done, total) = review.core_progress(ci);
                let model = self.review.clone();
                v_flex()
                    .id(("card", ci))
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
                    .child(h_flex().gap_2().child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(format!("{} · {}", ci + 1, core.title))).child(div().flex_none().text_xs().text_color(muted).child(format!("{done}/{total}"))))
                    .child(div().text_sm().text_color(muted).child(core.summary.clone()))
            }))
            .into_any_element()
    }

    /// A core's story: its bands and their steps, the focused one with its code.
    fn story(&self, ci: usize, cx: &App) -> Div {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, accent, hover, ok) = (theme.muted_foreground, theme.border, theme.blue, theme.list_hover, theme.green);
        let core = &review.graph.cores[ci];
        let mut story = v_flex()
            .p_6()
            .gap_2()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(format!("CORE {} OF {}", ci + 1, review.graph.cores.len())))
            .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(core.title.clone()))
            .child(div().max_w(px(720.)).text_color(muted).child(core.summary.clone()))
            .children(core.hook.clone().filter(|h| !h.is_empty()).map(|hook| div().max_w(px(720.)).px_3().py_2().rounded_md().border_l_2().border_color(accent).bg(theme.muted).child(hook)));
        for band in BANDS {
            let steps: Vec<_> = review.band(core, band).collect();
            if steps.is_empty() {
                continue;
            }
            story = story.child(div().pt_4().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(band.text().to_uppercase()));
            for pl in steps {
                let current = review.focus == review.canonical(&pl.id);
                let change = review.node_of(&pl.id).is_some_and(GNode::is_change);
                let (model, target) = (self.review.clone(), pl.id.clone());
                story = story.child(
                    v_flex()
                        .id(SharedString::from(format!("step:{}", pl.id)))
                        .gap_0p5()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(if current { accent } else { border })
                        .cursor_pointer()
                        .hover(|step| step.bg(hover))
                        .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(&target, Some(2), cx)))
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().text_xs().text_color(if band == Band::Core { accent } else { muted }).child(glyph(band, change)))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(pl.title.clone()))
                                .when(review.is_reviewed(&pl.id), |row| row.child(div().text_color(ok).child("✓")))
                                .when(pl.repeat_of.is_some(), |row| row.child(div().text_color(muted).child("↺"))),
                        )
                        .child(div().text_sm().text_color(muted).font_family(crate::ui::look(cx).prose).child(pl.why.clone())),
                );
                if current {
                    story = story.child(div().h(px(460.)).flex_none().rounded_md().border_1().border_color(border).overflow_hidden().child(super::code::kept(&self.page)));
                }
            }
        }
        story
    }
}

impl OutlineView {
    /// Coming back to the view: as it starts, with nothing filled, unfolded or moved.
    pub fn afresh(&mut self, cx: &mut Context<Self>) {
        self.filled = false;
        self.expanded.clear();
        cx.notify();
    }

}

impl Render for OutlineView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The rail keeps the row you're on in sight: scrolled to once each time the focus moves.
        let (rail, at) = self.rail(cx.weak_entity(), cx);
        let focus = self.review.read(cx).focus.clone();
        if let (Some(at), true) = (at, self.scrolled_to != focus) {
            self.rail_scroll.scroll_to_item(at);
            self.scrolled_to = focus;
        }
        let review = self.review.read(cx);
        let theme = cx.theme();
        let core = review.get(&review.focus).map(|p| p.ci);
        // The story keeps the step you're on in sight too: where it is among the story's own items.
        if let (1, Some(ci), true) = (review.level, core, self.story_at != review.focus) {
            let core = &review.graph.cores[ci];
            let mut at = 3 + core.hook.as_ref().is_some_and(|h| !h.is_empty()) as usize;
            let mut found = None;
            for band in BANDS {
                let steps: Vec<_> = review.band(core, band).collect();
                if steps.is_empty() {
                    continue;
                }
                at += 1;
                for pl in steps {
                    if review.canonical(&pl.id) == review.focus {
                        found = Some(at);
                    }
                    at += 1;
                }
            }
            if let Some(at) = found {
                self.story_scroll.scroll_to_item(at);
            }
            self.story_at = review.focus.clone();
        }
        let pane = match (review.level, core) {
            (2, _) => div().size_full().child(super::code::kept(&self.page)).into_any_element(),
            (1, Some(ci)) => self.story(ci, cx).id("story").size_full().overflow_y_scroll().track_scroll(&self.story_scroll).into_any_element(),
            _ => div().id("overview").size_full().overflow_y_scrollbar().child(self.overview(cx)).into_any_element(),
        };
        h_flex()
            .size_full()
            .items_start()
            .when(!self.filled, |row| row.child(div().w(px(340.)).flex_none().h_full().border_r_1().border_color(theme.border).bg(theme.sidebar).child(rail.id("outline-rail").size_full().overflow_y_scroll().track_scroll(&self.rail_scroll))))
            .child(div().flex_1().min_w_0().h_full().child(pane))
    }
}
