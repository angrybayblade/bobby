//! Diff: every page of the walk as one scroll of code, in the walk's order. Zoomed in to a page, its file alone,
//! with what it relies on to its left and what it affects to its right (native/WEBAPP.md §4.1; the web app's
//! canvas of file viewers has no native equivalent yet, so files follow one another instead).
use super::canvas::DiffCanvas;
use super::code::{glyph, CodePane};
use crate::api::{GEdge, GNode};
use crate::model::{Changed, Review, DONE};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub struct DiffView {
    review: Entity<Review>,
    /// Every file of the walk, as a graph.
    canvas: Entity<DiffCanvas>,
    /// The focused page's file, at the page level.
    one: Entity<CodePane>,
    _subscriptions: Vec<Subscription>,
}

fn walk_pages(review: &Review) -> Vec<String> {
    review.ix.walk.iter().filter(|p| p.as_str() != DONE).cloned().collect()
}

/// The pages a zoomed-in viewer shows: every page of the focused one's file.
fn file_pages(review: &Review) -> Vec<String> {
    match review.node_of(&review.focus) {
        Some(node) => review.file_pages(node.path()),
        None => vec![review.focus.clone()],
    }
}

impl DiffView {
    /// Fit: the file you're on as wide as the stage; again to go back.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.fit(cx));
    }

    /// The code you're reading: the file you're in on the canvas, or the one in details.
    pub fn pane(&self, cx: &App) -> Option<Entity<CodePane>> {
        if self.review.read(cx).level < 2 { self.canvas.read(cx).active_pane(cx) } else { Some(self.one.clone()) }
    }

    /// The arrows on the canvas; false when there's nowhere that way.
    pub fn move_file(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) -> bool {
        self.canvas.update(cx, |canvas, cx| canvas.move_file(dx, dy, cx))
    }

    /// Leaves a fill, if there is one; answers whether there was.
    pub fn leave_fill(&mut self, cx: &mut Context<Self>) -> bool {
        self.canvas.update(cx, |canvas, cx| canvas.leave_fill(cx))
    }

    /// Fits the file you're on, whatever came before.
    pub fn fit_now(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.fit_now(cx));
    }

    pub fn fill(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.fill(cx));
    }

    /// Zooms the canvas in or out about its middle; `None` frames it afresh.
    pub fn zoom(&mut self, k: Option<f32>, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, cx| canvas.zoom_by(k, cx));
    }

    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        let (walk, file, focus) = {
            let r = review.read(cx);
            (walk_pages(r), file_pages(r), r.focus.clone())
        };
        let _ = walk;
        let canvas = cx.new(|cx| DiffCanvas::new(review.clone(), cx));
        let one = cx.new(|cx| CodePane::new(review.clone(), file, cx));
        one.update(cx, |pane, cx| pane.reveal(&focus, cx));
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| {
            let (walk, file, focus, from_code) = {
                let r = review.read(cx);
                (walk_pages(r), file_pages(r), r.focus.clone(), r.from_code)
            };
            match change {
                Changed::Graph => {
                    let _ = walk;
                    this.one.update(cx, |pane, cx| pane.set_pages(file, cx));
                }
                Changed::Focus | Changed::Level => {
                    this.one.update(cx, |pane, cx| {
                        if pane.pages() != file.as_slice() {
                            pane.set_pages(file, cx);
                        }
                        if !from_code {
                            pane.reveal(&focus, cx);
                        }
                    });
                }
                _ => {}
            }
            cx.notify();
        });
        Self { review, canvas, one, _subscriptions: vec![subscription] }
    }

    fn rail(&self, heading: &'static str, empty: &'static str, edges: Vec<&GEdge>, upstream: bool, cx: &App) -> Div {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, hover) = (theme.muted_foreground, theme.border, theme.list_hover);
        let here = review.node_of(&review.focus).map(|n| n.path().to_string());
        let mut rail = v_flex().w_full().gap_2().p_3().child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(heading.to_uppercase()));
        if edges.is_empty() {
            return rail.child(div().text_sm().text_color(muted).child(empty));
        }
        for edge in edges {
            let pid = if upstream { edge.from.clone() } else { edge.to.clone() };
            let Some(placed) = review.get(&pid) else { continue };
            let node = review.node_of(&pid);
            let path = node.map(|n| n.path().to_string()).unwrap_or_default();
            let target = pid.clone();
            let model = self.review.clone();
            rail = rail.child(
                v_flex()
                    .id(SharedString::from(format!("rel:{pid}")))
                    .gap_0p5()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .cursor_pointer()
                    .hover(|card| card.bg(hover))
                    .on_click(move |_, _, cx| model.update(cx, |r, cx| r.set_focus(&target, None, cx)))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_sm()
                            .child(div().text_color(muted).child(glyph(placed.pl.band, node.is_some_and(GNode::is_change))))
                            .child(div().flex_1().min_w_0().truncate().child(placed.pl.title.clone()))
                            .when(review.is_reviewed(&pid), |row| row.child(div().text_color(theme.green).child("✓"))),
                    )
                    .child(div().text_xs().text_color(muted).truncate().child(if Some(&path) == here.as_ref() { "in this file".to_string() } else { path }))
                    .children(edge.label.clone().filter(|l| !l.is_empty()).map(|label| div().text_xs().text_color(muted).child(label))),
            );
        }
        rail
    }
}

impl DiffView {
    /// Details' header: the file you're in, what it is, and what you can do with the whole of it.
    fn file_header(&self, cx: &App) -> Option<Div> {
        let review = self.review.read(cx);
        let l = crate::ui::look(cx);
        let path = review.node_of(&review.focus)?.path().to_string();
        let pages = review.file_pages(&path);
        let band = pages.iter().filter_map(|p| review.get(p)).map(|p| p.pl.band).min_by_key(|b| (b.index() as i32 - 2).abs())?;
        let (added, removed) = pages.iter().map(|p| review.stat(p)).fold((0, 0), |(a, d), (x, y)| (a + x, d + y));
        let changed = pages.iter().any(|p| review.node_of(p).is_some_and(GNode::is_change));
        let read = review.is_file_read(&path);
        let (dir, name) = path.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), path.clone()));
        let (pane, talk, quiet, split) = (self.one.clone(), self.one.read(cx).talk(cx), self.one.read(cx).is_quiet(), self.one.read(cx).is_split(cx));
        let (mark, mark_path, back) = (self.review.clone(), path.clone(), self.review.clone());
        let (talk_pane, layout_pane, note_pane) = (pane.clone(), pane.clone(), pane);
        Some(
            h_flex()
                .h(px(36.))
                .flex_none()
                .pl(px(10.))
                .pr(px(6.))
                .gap(px(8.))
                .bg(l.raised)
                .border_b_1()
                .border_color(l.line)
                .font_family(l.mono.clone())
                .text_size(px(12.))
                .child(h_flex().flex_1().min_w_0().child(div().truncate().text_color(l.muted).child(dir)).child(div().flex_none().font_weight(FontWeight::BOLD).child(name)))
                .child(div().flex_none().px(px(5.)).rounded(px(2.)).border_1().border_color(l.line).text_size(px(10.)).text_color(l.muted).child(band.label().to_uppercase()))
                .when(changed, |row| row.child(h_flex().flex_none().gap(px(5.)).child(div().text_color(l.ok).child(format!("+{added}"))).child(div().text_color(l.risk).child(format!("−{removed}")))))
                .child(div().id("viewed-file").font_family(l.sans.clone()).child(crate::ui::check("Mark viewed", read, &l)).on_click(move |_, _, cx| mark.update(cx, |r, cx| r.mark_file(&mark_path, cx))))
                .when(talk > 0, |row| row.child(Button::new("talk-file").xsmall().ghost().label(format!("◂ {talk}")).when(quiet, |b| b.opacity(0.5)).tooltip(if quiet { "Show the comments in this file" } else { "Collapse the comments in this file" }).on_click(move |_, _, cx| talk_pane.update(cx, |pane, cx| pane.toggle_comments(cx)))))
                .child(Button::new("layout-file").xsmall().ghost().label(if split { "▤" } else { "◫" }).tooltip(if split { "Show this file inline · l for every file" } else { "Show this file split · l for every file" }).on_click(move |_, _, cx| layout_pane.update(cx, |pane, cx| pane.toggle_layout(cx))))
                .child(Button::new("note-file").xsmall().ghost().label("✎").tooltip("Private note on this file · only you see it").on_click(move |_, window, cx| note_pane.update(cx, |pane, cx| pane.note_on_file(window, cx))))
                .child(Button::new("back-file").xsmall().ghost().icon(gpui_kit::assets::IconName::Minimize).tooltip("Back to all files · or g").on_click(move |_, _, cx| back.update(cx, |r, cx| r.set_level(1, cx)))),
        )
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        if review.level < 2 {
            return div().size_full().child(self.canvas.clone()).into_any_element();
        }
        // What every section of the file relies on and affects, in whichever core, each named once.
        let pages = file_pages(review);
        let (mut up, mut down): (Vec<&GEdge>, Vec<&GEdge>) = (Vec::new(), Vec::new());
        for page in &pages {
            let (u, d) = review.neighbours(page);
            up.extend(u.into_iter().filter(|e| !pages.contains(&review.canonical(&e.from))));
            down.extend(d.into_iter().filter(|e| !pages.contains(&review.canonical(&e.to))));
        }
        let mut seen = std::collections::HashSet::new();
        up.retain(|e| seen.insert(review.canonical(&e.from)));
        seen.clear();
        down.retain(|e| seen.insert(review.canonical(&e.to)));
        let border = cx.theme().border;
        let head = self.file_header(cx);
        h_flex()
            .size_full()
            .items_start()
            .child(div().w(px(240.)).flex_none().h_full().child(div().id("rail-up").size_full().overflow_y_scrollbar().child(self.rail("relies on", "nothing here relies on other code", up, true, cx))))
            .child(v_flex().flex_1().min_w_0().h_full().border_l_1().border_r_1().border_color(border).children(head).child(div().flex_1().min_h_0().child(super::code::kept(&self.one))))
            .child(div().w(px(240.)).flex_none().h_full().child(div().id("rail-down").size_full().overflow_y_scrollbar().child(self.rail("affects", "nothing here affects other code", down, false, cx))))
            .into_any_element()
    }
}
