//! Diff: every page of the walk as one scroll of code, in the walk's order. Zoomed in to a page, its file alone,
//! with what it relies on to its left and what it affects to its right (native/WEBAPP.md §4.1; the web app's
//! canvas of file viewers has no native equivalent yet, so files follow one another instead).
use super::canvas::DiffCanvas;
use super::code::{glyph, CodePane};
use crate::api::GNode;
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
    /// Where Details' file had scrolled to last frame: its pages, and its headings' places down its body. A change
    /// is you scrolling, unless Bobby has just scrolled it (`quiet`).
    scrolled: Option<(Vec<String>, Vec<(usize, i32)>)>,
    quiet: Option<std::time::Instant>,
    /// Reading the focus from a scroll of Details' file, a moment after the scroll stops.
    reading: Option<Task<()>>,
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
    /// The code on screen: details' viewer, or the canvas's file you're in when it's drawn with its code.
    pub fn shown_pane(&self, cx: &App) -> Option<Entity<CodePane>> {
        if self.review.read(cx).level < 2 { self.canvas.read(cx).shown_pane(cx) } else { Some(self.one.clone()) }
    }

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
                    if !from_code {
                        this.quiet = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
                    }
                }
                _ => {}
            }
            cx.notify();
        });
        Self { review, canvas, one, scrolled: None, quiet: None, reading: None, _subscriptions: vec![subscription] }
    }

    /// Details' pages in sight, by more than a sliver (28 px); every page before the code has been drawn.
    fn in_view(&self, cx: &App) -> Vec<String> {
        let pane = self.one.read(cx);
        let pages = pane.pages();
        let mut drawn = pane.drawn.borrow_mut();
        if drawn.body.size.height <= px(0.) {
            return pages.to_vec();
        }
        let (top, bottom) = (f32::from(drawn.body.top()), f32::from(drawn.body.bottom()));
        drawn.spans(pages.len()).iter().zip(pages).filter(|((start, end), _)| *start < bottom - 28. && *end > top + 28.).map(|(_, pid)| pid.clone()).collect()
    }

    /// Tells a scroll of Details' file from where its headings were drawn last frame: moved, and not by Bobby, the
    /// page you're reading becomes the focus 90 ms after the scroll stops (native/WEBAPP.md §4.1.7), and the rails
    /// follow.
    fn watch_scroll(&mut self, cx: &mut Context<Self>) {
        let now = {
            let pane = self.one.read(cx);
            let drawn = pane.drawn.borrow();
            let top = drawn.body.top();
            (pane.pages().to_vec(), drawn.heads.iter().map(|(i, b)| (*i, f32::from(b.top() - top).round() as i32)).collect::<Vec<_>>())
        };
        let moved = self.scrolled.as_ref().is_some_and(|(pages, heads)| *pages == now.0 && *heads != now.1);
        let quiet = self.quiet.is_some_and(|until| std::time::Instant::now() < until);
        self.scrolled = Some(now);
        if !moved {
            return;
        }
        self.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(90)).await;
            this.update(cx, |this, cx| {
                if !quiet {
                    let pane = this.one.read(cx);
                    let pid = pane.drawn.borrow_mut().reading(pane.pages().len()).and_then(|i| pane.pages().get(i).cloned());
                    if let Some(pid) = pid {
                        this.one.update(cx, |pane, cx| pane.leave(&pid, cx));
                        this.review.update(cx, |r, cx| {
                            if r.focus != pid {
                                r.focus_from_code(&pid, cx)
                            }
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn rail(&self, heading: &'static str, empty: &'static str, ties: Vec<(String, Option<String>)>, cx: &App) -> Div {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, hover) = (theme.muted_foreground, theme.border, theme.list_hover);
        let here = review.node_of(&review.focus).map(|n| n.path().to_string());
        let mut rail = v_flex().w_full().gap_2().p_3().child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(heading.to_uppercase()));
        if ties.is_empty() {
            return rail.child(div().text_sm().text_color(muted).child(empty));
        }
        for (pid, label) in ties {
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
                    .children(label.map(|label| div().text_xs().text_color(muted).child(label))),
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
                .child(Button::new("layout-file").xsmall().ghost().label(if split { "▤" } else { "◫" }).tooltip(super::keys::layout_tip(split, cx)).on_click(move |_, _, cx| layout_pane.update(cx, |pane, cx| pane.toggle_layout(cx))))
                .child(Button::new("note-file").xsmall().ghost().label("✎").tooltip("Private note on this file · only you see it").on_click(move |_, window, cx| note_pane.update(cx, |pane, cx| pane.note_on_file(window, cx))))
                .child(Button::new("back-file").xsmall().ghost().icon(gpui_kit::assets::IconName::Minimize).tooltip("Back to all files · esc").on_click(move |_, _, cx| back.update(cx, |r, cx| r.set_level(1, cx)))),
        )
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.review.read(cx).level < 2 {
            self.scrolled = None;
            return div().size_full().child(self.canvas.clone()).into_any_element();
        }
        self.watch_scroll(cx);
        let review = self.review.read(cx);
        // What the sections in view rely on and affect, in whichever core, each named once.
        let seen: Vec<String> = self.in_view(cx).iter().map(|p| review.canonical(p)).collect();
        let pairs = self.canvas.read(cx).pairs();
        let (mut up, mut down): (Vec<(String, Option<String>)>, Vec<(String, Option<String>)>) = (Vec::new(), Vec::new());
        for page in &seen {
            for (from, to, label) in pairs.iter() {
                if to == page && !up.iter().any(|(p, _)| p == from) {
                    up.push((from.clone(), label.clone()));
                }
                if from == page && !down.iter().any(|(p, _)| p == to) {
                    down.push((to.clone(), label.clone()));
                }
            }
        }
        let border = cx.theme().border;
        let head = self.file_header(cx);
        h_flex()
            .size_full()
            .items_start()
            .child(div().w(px(240.)).flex_none().h_full().child(div().id("rail-up").size_full().overflow_y_scrollbar().child(self.rail("relies on", "nothing in view relies on other code", up, cx))))
            .child(v_flex().flex_1().min_w_0().h_full().border_l_1().border_r_1().border_color(border).children(head).child(div().flex_1().min_h_0().child(super::code::kept(&self.one))))
            .child(div().w(px(240.)).flex_none().h_full().child(div().id("rail-down").size_full().overflow_y_scrollbar().child(self.rail("affects", "nothing in view affects other code", down, cx))))
            .into_any_element()
    }
}
