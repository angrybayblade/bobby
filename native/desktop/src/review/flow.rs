//! Flow: a node-link canvas, relies on ← core → affects (native/WEBAPP.md §4.3). Zoomed out, the PR and its cores;
//! in a core, its placements as a tree with the edges drawn, the focused one carrying its code. The web app's
//! canvas zooms and groups cores by module; this one scrolls, and lists the cores.
use super::code::{glyph, CodePane};
use super::outline::tree_of;
use crate::api::{Band, GNode};
use crate::model::{Changed, Review, LOW};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const CARD: (f32, f32) = (250., 78.);
const GUTTER: f32 = 90.;
const GAP: f32 = 14.;
const PAD: f32 = 28.;
/// The room the camera leaves round what it frames.
const FRAME: f32 = 40.;

pub struct FlowView {
    review: Entity<Review>,
    page: Entity<CodePane>,
    /// Cards whose folded children you've opened.
    expanded: std::collections::HashSet<String>,
    _subscription: Subscription,
    /// Where the cards are on the stage: offset and scale. Once you pan or zoom (`mine`), it stays until the focus,
    /// the graph or the level changes.
    camera: (f32, f32, f32),
    mine: bool,
    stage: Option<Bounds<Pixels>>,
    /// A drag of the stage: where it started, and the offset then.
    drag: Option<(Point<Pixels>, (f32, f32))>,
    /// Fill: the page you're on, with its code, takes the whole view, at the core level.
    filled: bool,
    /// The camera before a page's details, and whether you had set it; the level last seen.
    before_page: Option<((f32, f32, f32), bool)>,
    last_level: u8,
    /// Where the focused card's code was drawn this frame, if it was: a drag or a scroll there is the code's own
    /// (to select, to scroll), not the stage's.
    code_at: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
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
    /// A concern: the cores whose changes are in one module, by its name.
    Concern(String, Vec<usize>),
    /// The children of a card that are folded away: how many, and whose.
    More(usize, String),
    Core(usize),
    Page(String),
    Low,
}

impl FlowView {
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
            // The camera frames what's shown again, unless you've moved it and nothing has changed since.
            let had = this.mine;
            if matches!(change, Changed::Focus | Changed::Graph | Changed::Level) {
                this.mine = false;
            }
            // Into a page and back: the canvas as you had set it.
            if matches!(change, Changed::Level) {
                let level = review.read(cx).level;
                match (std::mem::replace(&mut this.last_level, level), level) {
                    (1, 2) => this.before_page = Some((this.camera, had)),
                    (2, 1) => {
                        if let Some((camera, true)) = this.before_page.take() {
                            (this.camera, this.mine) = (camera, true);
                        }
                    }
                    _ => this.before_page = None,
                }
            }
            if matches!(change, Changed::Level) && review.read(cx).level != 1 {
                this.filled = false;
            }
            cx.notify();
        });
        Self { review, page, expanded: Default::default(), camera: (0., 0., 1.), mine: false, stage: None, drag: None, filled: false, before_page: None, last_level: 1, code_at: Default::default(), _subscription: subscription }
    }

    /// The arrows: along the tree first (→ ← on its edges, ↑ ↓ down a column); ← with nothing back goes out a level;
    /// else to the nearest card that way, a core's included. At the overview ↑ ↓ go between cores and → opens one.
    pub fn move_by(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) {
        let (cells, edges) = self.layout(cx);
        let review = self.review.read(cx);
        let (level, here) = (review.level, review.get(&review.focus).map(|p| p.ci));
        let page = |c: &Cell| matches!(&c.kind, CellKind::Page(pid) if review.canonical(pid) == review.focus);
        let mine = |c: &Cell| match &c.kind {
            CellKind::Core(ci) => Some(*ci) == here,
            CellKind::Concern(_, members) => here.is_some_and(|ci| members.contains(&ci)),
            _ => false,
        };
        let Some(at) = cells.iter().position(page).or_else(|| cells.iter().position(mine)) else { return };
        // A core's card, as a click opens it: its first unreviewed page.
        let first_of = |c: &Cell| -> Option<String> {
            let members: Vec<usize> = match &c.kind {
                CellKind::Core(ci) => vec![*ci],
                CellKind::Concern(_, members) => members.clone(),
                _ => return None,
            };
            let pages: Vec<&String> = review.ix.walk.iter().filter(|p| review.get(p).is_some_and(|x| members.contains(&x.ci))).collect();
            pages.iter().find(|p| !review.is_reviewed(p)).or(pages.first()).map(|p| (*p).clone())
        };
        let is_page = |i: usize| matches!(cells[i].kind, CellKind::Page(_));
        let pid_of = |i: usize| match &cells[i].kind {
            CellKind::Page(pid) => Some(review.canonical(pid)),
            _ => None,
        };
        enum Go {
            Focus(String, Option<u8>),
            Level(u8),
            Nowhere,
        }
        let go = if !is_page(at) {
            // On a core's card, at the overview.
            if dx > 0 {
                first_of(&cells[at]).map_or(Go::Nowhere, |pid| Go::Focus(pid, Some(1)))
            } else if dx < 0 {
                Go::Nowhere
            } else {
                let mut cards: Vec<usize> = (0..cells.len()).filter(|i| matches!(cells[*i].kind, CellKind::Core(_) | CellKind::Concern(..))).collect();
                cards.sort_by(|a, b| cells[*a].y.partial_cmp(&cells[*b].y).unwrap_or(std::cmp::Ordering::Equal));
                let next = cards.iter().position(|i| *i == at).map(|i| i as i32 + dy).filter(|i| *i >= 0).and_then(|i| cards.get(i as usize));
                next.and_then(|i| first_of(&cells[*i])).map_or(Go::Nowhere, |pid| Go::Focus(pid, None))
            }
        } else {
            let along = if dy != 0 {
                let mut column: Vec<usize> = (0..cells.len()).filter(|i| is_page(*i) && (cells[*i].x - cells[at].x).abs() < 1.).collect();
                column.sort_by(|a, b| cells[*a].y.partial_cmp(&cells[*b].y).unwrap_or(std::cmp::Ordering::Equal));
                column.iter().position(|i| *i == at).map(|i| i as i32 + dy).filter(|i| *i >= 0).and_then(|i| column.get(i as usize).copied())
            } else if dx > 0 {
                edges.iter().find(|e| e.0 == at && is_page(e.1)).map(|e| e.1)
            } else {
                edges.iter().find(|e| e.1 == at && is_page(e.0)).map(|e| e.0)
            };
            match along.and_then(pid_of) {
                Some(pid) => Go::Focus(pid, None),
                // Nothing back: out a level, never sideways.
                None if dx < 0 => Go::Level(level.saturating_sub(1)),
                None => {
                    let centre = |c: &Cell| (c.x + c.w / 2., c.y + c.h / 2.);
                    let (x0, y0) = centre(&cells[at]);
                    let mut best: Option<(f32, usize)> = None;
                    for (i, c) in cells.iter().enumerate() {
                        if i == at || mine(c) || !matches!(c.kind, CellKind::Page(_) | CellKind::Core(_) | CellKind::Concern(..)) {
                            continue;
                        }
                        let (x, y) = centre(c);
                        let (far, across) = if dx != 0 { ((x - x0) * dx as f32, (y - y0).abs()) } else { ((y - y0) * dy as f32, (x - x0).abs()) };
                        if far > 1. && best.is_none_or(|b| far + across * 3. < b.0) {
                            best = Some((far + across * 3., i));
                        }
                    }
                    match best.map(|b| b.1) {
                        Some(i) if is_page(i) => pid_of(i).map_or(Go::Nowhere, |pid| Go::Focus(pid, None)),
                        Some(i) => first_of(&cells[i]).map_or(Go::Nowhere, |pid| Go::Focus(pid, Some(level.max(1)))),
                        None => Go::Nowhere,
                    }
                }
            }
        };
        match go {
            Go::Focus(pid, level) => self.review.update(cx, |r, cx| r.set_focus(&pid, level, cx)),
            Go::Level(level) => self.review.update(cx, |r, cx| r.set_level(level, cx)),
            Go::Nowhere => {}
        }
    }

    /// The size of the card you're on when it carries its code (the core level, on a page): as wide as a Diff viewer
    /// of its file, and as tall as its code, up to what the stage shows once the card is scaled to fit its width.
    fn body_size(&self, cx: &App) -> Option<(f32, f32)> {
        let review = self.review.read(cx);
        let placed = review.get(&review.focus).filter(|_| review.level == 1)?;
        let w = if self.page.read(cx).is_split(cx) { 1280. } else { 840. };
        let (sw, sh) = self.stage.map_or((1200., 700.), |b| (f32::from(b.size.width), f32::from(b.size.height)));
        let fit = ((sw - 2. * FRAME) / w).max(0.1);
        // The title, its reason (wrapped at about 7.5 pixels a letter), and the padding round them.
        let why = (placed.pl.why.chars().count() as f32 * 7.5 / (w - 32.)).ceil().max(1.);
        let head = 24. + 20. + 6. + why * 20. + 10.;
        // The code: the section's heading and reason, a bar over each hunk, a row a line (as the viewer draws them).
        let split = self.page.read(cx).is_split(cx);
        let mut code = 96.;
        match review.node_of(&review.focus) {
            Some(GNode::Context { snippet, .. }) => code += snippet.lines.len() as f32 * 19.2,
            _ => {
                for hunk in review.hunks_of(&review.focus) {
                    code += 50.;
                    // Side by side, a run taken out and the run put in for it share rows.
                    let (mut out, mut put, mut rows) = (0u32, 0u32, 0u32);
                    for line in &hunk.lines {
                        match line.t.as_str() {
                            "+" if split && put < out => put += 1,
                            "+" => (put, rows) = (put + 1, rows + 1),
                            "-" if put > 0 => (out, put, rows) = (1, 0, rows + 1),
                            "-" => (out, rows) = (out + 1, rows + 1),
                            _ => (out, put, rows) = (0, 0, rows + 1),
                        }
                    }
                    code += rows as f32 * 19.2;
                }
            }
        }
        let most = ((sh - 2. * FRAME) / fit - head).max(200.);
        Some((w, head + code.min(most)))
    }

    /// The cards, and the edges between them as pairs of cells (from the left one to the right one).
    fn layout(&self, cx: &App) -> (Vec<Cell>, Vec<(usize, usize, bool)>) {
        let review = self.review.read(cx);
        let (mut cells, mut edges) = (Vec::new(), Vec::new());
        let here = review.get(&review.focus).map(|p| p.ci);
        let cores: Vec<usize> = (0..review.graph.cores.len()).filter(|ci| review.core_progress(*ci).1 > 0).collect();
        // The map: the PR, and a card per core. It stays on the canvas at every level, to step across from.
        cells.push(Cell { x: PAD, y: PAD, w: 300., h: 96., kind: CellKind::Pr });
        let x = PAD + 300. + GUTTER;
        // Many cores read better by where they are: a card per module, of the cores whose changes are in it.
        let concerns = concerns(review, &cores);
        if concerns.len() < cores.len() && cores.len() > 6 {
            for (row, (name, members)) in concerns.into_iter().enumerate() {
                edges.push((0, cells.len(), false));
                cells.push(Cell { x, y: PAD + row as f32 * (64. + GAP), w: 320., h: 64., kind: CellKind::Concern(name, members) });
            }
        } else {
            for (row, ci) in cores.iter().enumerate() {
                edges.push((0, cells.len(), false));
                cells.push(Cell { x, y: PAD + row as f32 * (58. + GAP), w: 300., h: 58., kind: CellKind::Core(*ci) });
            }
        }
        if !review.graph.low_signal.is_empty() {
            cells.push(Cell { x: PAD, y: PAD + 96. + 80., w: 260., h: 38., kind: CellKind::Low });
        }
        // The open core's tree goes to the right of the map, tied to its card there.
        let (over, from) = (x + 320. + GUTTER, cells.iter().position(|c| match &c.kind {
            CellKind::Core(ci) => Some(*ci) == here,
            CellKind::Concern(_, members) => here.is_some_and(|ci| members.contains(&ci)),
            _ => false,
        }));
        match here.filter(|_| review.level > 0) {
            None => {}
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
                let mut cell_of: std::collections::HashMap<usize, usize> = Default::default();
                // A card with more than six children shows five and a "+N more", unless you're among the rest.
                let mut parent_of: Vec<Option<usize>> = Vec::new();
                let mut stack: Vec<usize> = Vec::new();
                for (i, row) in tree.iter().enumerate() {
                    stack.truncate(row.1);
                    parent_of.push(stack.last().copied());
                    stack.push(i);
                }
                let focus_row = tree.iter().position(|row| review.canonical(&row.0) == review.focus);
                let (near_up, near_down) = review.neighbours(&review.focus);
                // The focus's first few neighbours either way stay in sight with it.
                let close: std::collections::HashSet<String> = near_up.iter().take(5).map(|e| review.canonical(&e.from)).chain(near_down.iter().take(5).map(|e| review.canonical(&e.to))).collect();
                let near_rows: std::collections::HashSet<usize> = tree.iter().enumerate().filter(|(_, row)| close.contains(&review.canonical(&row.0))).map(|(i, _)| i).collect();
                let (hidden, mut more) = fold(&parent_of, focus_row, &near_rows, |row| self.expanded.contains(&tree[row].0));
                let near: std::collections::HashSet<String> = near_up.iter().map(|e| review.canonical(&e.from)).chain(near_down.iter().map(|e| review.canonical(&e.to))).collect();
                // Each card's column and row: once all are placed, columns are as wide as their widest card and rows
                // as tall as their tallest, so the focus with its code pushes the others aside rather than over them.
                let mut grid: Vec<(usize, usize, usize)> = Vec::new();
                let body = self.body_size(cx);
                for (row_ix, (pid, depth, _)) in tree.iter().enumerate() {
                    if hidden.contains(&row_ix) {
                        // The first of a card's folded children stands for them all, where it would have been.
                        if let Some((parent, n)) = parent_of[row_ix].and_then(|p| more.remove(&p).map(|n| (p, n))).filter(|(_, n)| *n > 0) {
                            let col = column(pid, *depth);
                            let row = next_row.get(&col).copied().unwrap_or(0);
                            next_row.insert(col, row + 1);
                            if let Some(from) = cell_of.get(&parent) {
                                edges.push((*from, cells.len(), false));
                            }
                            grid.push((cells.len(), (col - min) as usize, row));
                            cells.push(Cell { x: over + (col - min) as f32 * (CARD.0 + GUTTER), y: PAD + row as f32 * (CARD.1 + GAP), w: 230., h: 34., kind: CellKind::More(n, tree[parent].0.clone()) });
                        }
                        continue;
                    }
                    let col = column(pid, *depth);
                    parents.truncate(*depth);
                    let parent = parents.last().copied();
                    let row = next_row.get(&col).copied().unwrap_or(0).max(parent.map_or(0, |p| ((cells[p].y - PAD) / (CARD.1 + GAP)).round() as usize));
                    next_row.insert(col, row + 1);
                    let cell = cells.len();
                    // The card you're on and the ones an edge away say more; the rest are a title.
                    let canon = review.canonical(pid);
                    let h = if canon == review.focus || near.contains(&canon) { CARD.1 } else { 38. };
                    // At the core level the card you're on carries its code.
                    let (w, h) = body.filter(|_| canon == review.focus).unwrap_or((CARD.0, h));
                    grid.push((cell, (col - min) as usize, row));
                    cells.push(Cell { x: over + (col - min) as f32 * (CARD.0 + GUTTER), y: PAD + row as f32 * (CARD.1 + GAP), w, h, kind: CellKind::Page(pid.clone()) });
                    // The tree's first card is where the map's card for this core leads.
                    if let (None, Some(from), true) = (parent, from, cell_of.is_empty()) {
                        edges.push((from, cell, false));
                    }
                    if let Some(parent) = parent {
                        let hot = review.focus == review.canonical(pid) || matches!(&cells[parent].kind, CellKind::Page(p) if review.canonical(p) == review.focus);
                        edges.push(if cells[parent].x < cells[cell].x { (parent, cell, hot) } else { (cell, parent, hot) });
                    }
                    parents.push(cell);
                    cell_of.insert(row_ix, cell);
                }
                let (cols, rows) = grid.iter().fold((0, 0), |(c, r), g| (c.max(g.1 + 1), r.max(g.2 + 1)));
                let (mut col_w, mut row_h) = (vec![CARD.0; cols], vec![CARD.1; rows]);
                for (i, col, row) in &grid {
                    col_w[*col] = col_w[*col].max(cells[*i].w);
                    row_h[*row] = row_h[*row].max(cells[*i].h);
                }
                for (i, col, row) in grid {
                    cells[i].x = over + col_w[..col].iter().map(|w| w + GUTTER).sum::<f32>();
                    cells[i].y = PAD + row_h[..row].iter().map(|h| h + GAP).sum::<f32>();
                }
            }
        }
        (cells, edges)
    }

    fn card(&self, i: usize, cell: &Cell, this: WeakEntity<Self>, cx: &App) -> AnyElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, accent, hover, ok) = (theme.muted_foreground, theme.border, theme.blue, theme.list_hover, theme.green);
        let model = self.review.clone();
        let base = v_flex().id(("cell", i)).absolute().left(r(cell.x)).top(r(cell.y)).w(r(cell.w)).h(r(cell.h)).px_3().py_2().gap_0p5().justify_center().rounded_md().border_1().border_color(border).bg(theme.background).overflow_hidden().cursor_pointer().hover(|card| card.bg(hover));
        match &cell.kind {
            CellKind::Pr => {
                let progress = review.progress();
                let cores = (0..review.graph.cores.len()).filter(|ci| review.core_progress(*ci).1 > 0).count();
                base.border_color(accent)
                    .on_click(move |event, _, cx| {
                        if !crate::ui::dragged(event) {
                            model.update(cx, |r, cx| r.set_level(0, cx));
                        }
                    })
                    .child(div().line_clamp(2).text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(review.graph.intent.clone()))
                    .child(div().text_xs().text_color(muted).child(format!("{}/{} reviewed · {cores} core change{}", progress.done, progress.total, if cores == 1 { "" } else { "s" })))
                    .into_any_element()
            }
            CellKind::Concern(name, members) => {
                let members = members.clone();
                let pages: Vec<&String> = review.ix.walk.iter().filter(|p| review.get(p).is_some_and(|x| members.contains(&x.ci))).collect();
                let done = pages.iter().filter(|p| review.is_reviewed(p)).count();
                let current = review.get(&review.focus).is_some_and(|p| members.contains(&p.ci));
                let lead = review.graph.cores[members[0]].title.clone();
                let short: String = name.rsplit('/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/");
                base.when(current, |card| card.border_color(accent))
                    .when(done == pages.len(), |card| card.opacity(0.55))
                    .on_click(move |event, _, cx| {
                        if crate::ui::dragged(event) {
                            return;
                        }
                        model.update(cx, |r, cx| {
                            let pages: Vec<String> = r.ix.walk.iter().filter(|p| r.get(p).is_some_and(|x| members.contains(&x.ci))).cloned().collect();
                            if let Some(page) = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first()).cloned() {
                                r.set_focus(&page, Some(1), cx);
                            }
                        })
                    })
                    .child(h_flex().gap_2().child(div().text_xs().text_color(accent).child("◆")).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(short)).child(div().flex_none().text_xs().text_color(muted).child(format!("{} change{}", cell_members(&cell.kind), if cell_members(&cell.kind) == 1 { "" } else { "s" }))))
                    .child(div().truncate().text_xs().text_color(muted).child(format!("{lead}{} · {done}/{} reviewed", if cell_members(&cell.kind) > 1 { format!(" +{}", cell_members(&cell.kind) - 1) } else { String::new() }, pages.len())))
                    .into_any_element()
            }
            CellKind::More(n, parent) => {
                let parent = parent.clone();
                base.border_dashed()
                    .on_click(move |event, _, cx| {
                        if crate::ui::dragged(event) {
                            return;
                        }
                        this.update(cx, |this, cx| {
                            this.expanded.insert(parent.clone());
                            cx.notify();
                        })
                        .ok();
                    })
                    .child(div().text_sm().text_color(muted).child(format!("+{n} more")))
                    .into_any_element()
            }
            CellKind::Core(ci) => {
                let ci = *ci;
                let core = &review.graph.cores[ci];
                let (done, total) = review.core_progress(ci);
                let current = review.get(&review.focus).is_some_and(|p| p.ci == ci);
                base.when(current, |card| card.border_color(accent))
                    .when(done == total, |card| card.opacity(0.55))
                    .on_click(move |event, _, cx| {
                        if crate::ui::dragged(event) {
                            return;
                        }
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
                .on_click(move |event, _, cx| {
                    if !crate::ui::dragged(event) {
                        model.update(cx, |r, cx| r.set_focus(LOW, Some(1), cx));
                    }
                })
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
                // At the core level the card you're on carries its code, under its title and reason; a click on the
                // title opens the page, and the code is the code's to click, select and scroll.
                if current && review.level == 1 {
                    let code_at = self.code_at.clone();
                    return v_flex()
                        .id(("cell", i))
                        .absolute()
                        .left(r(cell.x))
                        .top(r(cell.y))
                        .w(r(cell.w))
                        .h(r(cell.h))
                        .rounded_md()
                        .border_2()
                        .border_color(accent)
                        .shadow_md()
                        .bg(theme.background)
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .id("flow-focus-head")
                                .flex_none()
                                .px(r(16.))
                                .pt(r(12.))
                                .pb(r(10.))
                                .gap(r(4.))
                                .cursor_pointer()
                                .on_click(move |event, _, cx| {
                                    if !crate::ui::dragged(event) {
                                        model.update(cx, |r, cx| r.set_level(2, cx));
                                    }
                                })
                                .child(
                                    h_flex()
                                        .gap(r(8.))
                                        .text_size(r(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(div().flex_none().text_xs().text_color(if placed.pl.band == Band::Core { accent } else { muted }).child(glyph(placed.pl.band, change)))
                                        .child(div().flex_1().min_w_0().truncate().child(placed.pl.title.clone()))
                                        .when(placed.pl.risk.as_deref() == Some("high"), |row| row.child(div().flex_none().size(px(7.)).rounded_full().bg(cx.theme().red)))
                                        .when(review.is_flagged(pid), |row| row.child(div().flex_none().text_color(theme.yellow).child("⚑")))
                                        .when(reviewed, |row| row.child(div().flex_none().text_color(ok).child("✓")))
                                        .when(placed.pl.repeat_of.is_some(), |row| row.child(div().flex_none().text_color(muted).child("↺"))),
                                )
                                .child(div().text_size(r(14.)).line_height(r(20.)).font_family(crate::ui::look(cx).prose).child(placed.pl.why.clone())),
                        )
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .border_t_1()
                                .border_color(border)
                                .child(canvas(move |bounds, _, _| code_at.set(Some(bounds)), |_, _, _, _| {}).absolute().size_full())
                                .child(super::code::kept(&self.page)),
                        )
                        .into_any_element();
                }
                // Hovering a card says which band it's in and why it's here, as the web's title does.
                let tip = SharedString::from(format!("{} · {}", placed.pl.band.label(), placed.pl.why));
                base.tooltip(move |window, cx| {
                    let tip = tip.clone();
                    gpui_kit::component::tooltip::Tooltip::element(move |_, _| div().max_w(px(420.)).child(tip.clone())).build(window, cx)
                })
                    .when(current, |card| card.border_2().border_color(accent).shadow_md())
                    .when(placed.pl.band == Band::Core && !current, |card| card.border_color(accent.opacity(0.45)))
                    .when(reviewed && !current, |card| card.opacity(0.5))
                    // The card you're on opens a level further; another becomes the one you're on.
                    .on_click(move |event, _, cx| {
                    if !crate::ui::dragged(event) {
                        model.update(cx, |r, cx| if current { r.set_level((r.level + 1).min(2), cx) } else { r.set_focus(&target, None, cx) });
                    }
                })
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_sm()
                            .child(div().flex_none().text_xs().text_color(if placed.pl.band == Band::Core { accent } else { muted }).child(glyph(placed.pl.band, change)))
                            .child(div().flex_1().min_w_0().truncate().when(current, |t| t.font_weight(FontWeight::SEMIBOLD)).child(placed.pl.title.clone()))
                            .when(placed.pl.risk.as_deref() == Some("high"), |row| row.child(div().id("risk").flex_none().size(px(7.)).rounded_full().bg(cx.theme().red).tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("high risk").build(window, cx))))
                            .when(review.is_flagged(pid), |row| row.child(div().flex_none().text_color(theme.yellow).child("⚑")))
                            .when(reviewed, |row| row.child(div().flex_none().text_color(ok).child("✓")))
                            .when(placed.pl.repeat_of.is_some(), |row| row.child(div().flex_none().text_color(muted).child("↺"))),
                    )
                    .when(cell.h > 40., |card| card.child(div().truncate().text_xs().text_color(muted).child(placed.pl.why.clone())).child(h_flex().gap_2().text_xs().text_color(muted).child(div().flex_1().min_w_0().truncate().child(meta)).child(div().flex_none().child(placed.pl.band.label()))))
                    .into_any_element()
            }
        }
    }
}

impl FlowView {
    /// Coming back to the view: as it starts, with nothing filled, unfolded or moved.
    pub fn afresh(&mut self, cx: &mut Context<Self>) {
        self.filled = false;
        self.expanded.clear();
        self.mine = false;
        self.before_page = None;
        cx.notify();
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
        let k = self.camera.2;
        let curves: Vec<(Point<Pixels>, Point<Pixels>, bool)> = edges.iter().map(|(a, b, hot)| (point(px((cells[*a].x + cells[*a].w) * k), px((cells[*a].y + cells[*a].h / 2.) * k)), point(px(cells[*b].x * k), px((cells[*b].y + cells[*b].h / 2.) * k)), *hot)).collect();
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
        // A page's details: the canvas a strip over the page. At the core level the card you're on carries its code.
        let paged = level == 2 && review.focus != crate::model::DONE;
        let body = level == 1 && review.get(&review.focus).is_some();
        self.code_at.set(None);
        // The camera, unless you've placed it: the overview fits the stage's width; a core fits its tree; a page
        // frames its card and those an edge away, left-aligned.
        let (sw, sh) = self.stage.map_or((1200., 500.), |b| (f32::from(b.size.width), f32::from(b.size.height)));
        if !self.mine {
            let focus = cells.iter().position(|c| match &c.kind {
                CellKind::Page(pid) => review.canonical(pid) == review.focus,
                _ => false,
            });
            self.camera = match (level, focus) {
                (2, Some(f)) => {
                    let near: Vec<usize> = std::iter::once(f).chain(edges.iter().filter(|e| e.0 == f || e.1 == f).map(|e| if e.0 == f { e.1 } else { e.0 })).collect();
                    let (x0, y0) = near.iter().fold((f32::MAX, f32::MAX), |(x, y), i| (x.min(cells[*i].x - 20.), y.min(cells[*i].y - 16.)));
                    let (x1, y1) = near.iter().fold((f32::MIN, f32::MIN), |(x, y), i| (x.max(cells[*i].x + cells[*i].w + 20.), y.max(cells[*i].y + cells[*i].h + 16.)));
                    let s = ((sw - 2. * PAD) / (x1 - x0)).min((sh - 16.) / (y1 - y0)).clamp(0.3, 0.9);
                    (PAD - x0 * s, (sh - (y1 - y0) * s) / 2. - y0 * s, s)
                }
                // Like Diff: the card with its code fills the stage, at the scale that fits it.
                (1, Some(f)) if body => {
                    let c = &cells[f];
                    let s = ((sw - 2. * FRAME) / c.w).min((sh - 2. * FRAME) / c.h);
                    (sw / 2. - (c.x + c.w / 2.) * s, sh / 2. - (c.y + c.h / 2.) * s, s)
                }
                (1, focus) => {
                    // The open core's tree, with the map to its left as far as it fits.
                    let left = cells.iter().filter(|c| matches!(c.kind, CellKind::Page(_) | CellKind::More(..))).map(|c| c.x).fold(f32::MAX, f32::min);
                    let whole = ((sw - 40.) / width).min((sh - 40.) / height).clamp(0.45, 1.);
                    let (s, tx) = if left < f32::MAX && width * whole > sw {
                        let s = ((sw - 40.) / (width - left + PAD)).min((sh - 40.) / height).clamp(0.45, 1.);
                        (s, (PAD - left) * s)
                    } else {
                        (whole, 0.)
                    };
                    let mut ty = 0.;
                    // The card you're on, in sight.
                    if let Some(f) = focus {
                        let bottom = (cells[f].y + cells[f].h) * s;
                        if bottom > sh - 20. {
                            ty = sh / 2. - (cells[f].y + cells[f].h / 2.) * s;
                        }
                    }
                    (tx, ty, s)
                }
                _ => (0., 0., ((sw - 80.) / width).clamp(0.4, 1.5)),
            };
        }
        let (tx, ty, s) = self.camera;
        let world = super::canvas::Scaled {
            rem: px(16. * s),
            child: div().relative().w(px(width * s)).h(px(height * s)).flex_none().child(wires).children(cells.iter().enumerate().map(|(i, cell)| self.card(i, cell, cx.weak_entity(), cx))).into_any_element(),
        };
        let this = cx.entity();
        let pannable = level < 2;
        let stage = div()
            .id("flow")
            .relative()
            .size_full()
            .overflow_hidden()
            .child(canvas(move |bounds, _, cx| this.update(cx, |this, cx| if this.stage != Some(bounds) { this.stage = Some(bounds); cx.notify(); }), |_, _, _, _| {}).absolute().size_full())
            .child(div().absolute().left(px(tx)).top(px(ty)).child(world))
            .when(pannable, |stage| {
                stage
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                        let d = event.delta.pixel_delta(window.line_height());
                        let (tx, ty, s) = this.camera;
                        let zoom = event.modifiers.platform || event.modifiers.control;
                        // Over the focused card's code, a scroll scrolls the code; a pinch still zooms.
                        if !zoom && this.code_at.get().is_some_and(|b| b.contains(&event.position)) {
                            return;
                        }
                        if zoom {
                            // Zoom about the pointer.
                            let Some(stage) = this.stage else { return };
                            let k = (f32::from(d.y) * 0.01).exp();
                            let s2 = (s * k).clamp(0.15, s.max(2.));
                            let (px_, py) = (f32::from(event.position.x - stage.origin.x), f32::from(event.position.y - stage.origin.y));
                            this.camera = (px_ - (px_ - tx) * s2 / s, py - (py - ty) * s2 / s, s2);
                        } else {
                            this.camera = (tx + f32::from(d.x), ty + f32::from(d.y), s);
                        }
                        this.mine = true;
                        cx.notify();
                    }))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                        let Some(stage) = this.stage else { return };
                        let (tx, ty, s) = this.camera;
                        let s2 = (s * (1. + event.delta)).clamp(0.15, s.max(2.));
                        let (px_, py) = (f32::from(event.position.x - stage.origin.x), f32::from(event.position.y - stage.origin.y));
                        this.camera = (px_ - (px_ - tx) * s2 / s, py - (py - ty) * s2 / s, s2);
                        this.mine = true;
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                        // A press in the code selects it; it doesn't pan.
                        if !this.code_at.get().is_some_and(|b| b.contains(&event.position)) {
                            this.drag = Some((event.position, (this.camera.0, this.camera.1)));
                        }
                    }))
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let Some((start, (x, y))) = this.drag else { return };
                        if event.pressed_button != Some(MouseButton::Left) {
                            this.drag = None;
                            return;
                        }
                        let (dx, dy) = (f32::from(event.position.x - start.x), f32::from(event.position.y - start.y));
                        // A drag starts once the pointer has moved a little: less is a click.
                        if this.mine || dx.abs() > 4. || dy.abs() > 4. {
                            this.camera = (x + dx, y + dy, this.camera.2);
                            this.mine = true;
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None))
            });
        // f: the card you're on, with its code, takes the whole view.
        let filled = self.filled && body;
        v_flex()
            .size_full()
            .when(!filled, |view| view.child(div().w_full().when(!paged, |s| s.flex_1().min_h_0()).when(paged, |s| s.h(px(200.)).flex_none()).child(stage)))
            .when(paged || filled, |view| view.child(div().flex_1().min_h_0().when(!filled, |code| code.border_t_1()).border_color(border).child(super::code::kept(&self.page))))
    }
}

fn cell_members(kind: &CellKind) -> usize {
    match kind {
        CellKind::Concern(_, members) => members.len(),
        _ => 0,
    }
}

/// Which rows of a tree (each with its parent's row) fold away: a card with more than six children shows five, the
/// one on the way to the focus and the focus's neighbours (`near`) first among them, and the rest go, all under them
/// too, unless the card is opened (`expanded`). The rows that go, and for each card that folds, how many of its
/// children went.
fn fold(parent_of: &[Option<usize>], focus_row: Option<usize>, near: &std::collections::HashSet<usize>, expanded: impl Fn(usize) -> bool) -> (std::collections::HashSet<usize>, std::collections::HashMap<usize, usize>) {
    let under = |root: usize, mut i: usize| loop {
        if i == root {
            return true;
        }
        match parent_of[i] {
            Some(p) => i = p,
            None => return false,
        }
    };
    let mut hidden: std::collections::HashSet<usize> = Default::default();
    let mut more: std::collections::HashMap<usize, usize> = Default::default();
    for parent in 0..parent_of.len() {
        let kids: Vec<usize> = (0..parent_of.len()).filter(|i| parent_of[*i] == Some(parent)).collect();
        if kids.len() <= 6 || expanded(parent) {
            continue;
        }
        let keep = |k: &usize| focus_row.is_some_and(|f| under(*k, f)) || near.contains(k);
        let must = kids.iter().filter(|k| keep(k)).count();
        let spare: std::collections::HashSet<usize> = kids.iter().copied().filter(|k| !keep(k)).take(5usize.saturating_sub(must)).collect();
        let rest: Vec<usize> = kids.iter().copied().filter(|k| !keep(k) && !spare.contains(k)).collect();
        for i in 0..parent_of.len() {
            if rest.iter().any(|k| under(*k, i)) {
                hidden.insert(i);
            }
        }
        more.insert(parent, rest.len());
    }
    (hidden, more)
}

/// The cores by module: each core under the folder its core change is in, cut at the depth that leaves at most
/// fifteen groups. A core alone in its module joins the one it shares the most code with; the largest module first.
fn concerns(review: &Review, cores: &[usize]) -> Vec<(String, Vec<usize>)> {
    let dir_of = |ci: usize| -> Vec<String> {
        let core = &review.graph.cores[ci];
        let pl = review.band(core, Band::Core).next().or_else(|| review.core_placements(core).next());
        let path = pl.and_then(|pl| review.node_of(&pl.id)).map(|n| n.path().to_string()).unwrap_or_default();
        let mut parts: Vec<String> = path.split('/').map(str::to_string).collect();
        parts.pop();
        parts
    };
    let dirs: Vec<Vec<String>> = cores.iter().map(|ci| dir_of(*ci)).collect();
    let groups = group_by_folder(&dirs).into_iter().map(|(name, members)| (name, members.into_iter().map(|i| cores[i]).collect())).collect();
    // Two cores share code where one shows again what the other shows: a pair for each such page.
    let mut links = Vec::new();
    for ci in cores {
        for pl in review.core_placements(&review.graph.cores[*ci]) {
            if let Some(other) = pl.repeat_of.as_ref().and_then(|pid| review.get(pid)).map(|p| p.ci).filter(|o| o != ci && cores.contains(o)) {
                links.push((*ci, other));
            }
        }
    }
    settle(groups, &links)
}

/// Groups of cores, settled: a core alone in its group joins the group it is linked to most (`links` pairs two
/// cores, once for each thing they share), then the largest group comes first, ties in the cores' own order.
fn settle(groups: Vec<(String, Vec<usize>)>, links: &[(usize, usize)]) -> Vec<(String, Vec<usize>)> {
    let mut cores: Vec<usize> = groups.iter().flat_map(|g| g.1.iter().copied()).collect();
    cores.sort_unstable();
    let mut module: std::collections::HashMap<usize, String> = groups.iter().flat_map(|g| g.1.iter().map(|c| (*c, g.0.clone()))).collect();
    for c in &cores {
        let alone = module.values().filter(|m| **m == module[c]).count() == 1;
        // What it's linked to, in the order met: the first of the most linked wins.
        let mut tally: Vec<(String, usize)> = Vec::new();
        for other in links.iter().filter_map(|(a, b)| if a == c { Some(b) } else if b == c { Some(a) } else { None }) {
            let Some(name) = module.get(other).cloned() else { continue };
            match tally.iter_mut().find(|t| t.0 == name) {
                Some(t) => t.1 += 1,
                None => tally.push((name, 1)),
            }
        }
        let most = tally.iter().map(|t| t.1).max();
        if let (true, Some(to)) = (alone, tally.into_iter().find(|t| Some(t.1) == most)) {
            module.insert(*c, to.0);
        }
    }
    let mut settled: Vec<(String, Vec<usize>)> = Vec::new();
    for c in cores {
        match settled.iter_mut().find(|g| g.0 == module[&c]) {
            Some(group) => group.1.push(c),
            None => settled.push((module[&c].clone(), vec![c])),
        }
    }
    settled.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.1[0].cmp(&b.1[0])));
    settled
}

/// Folders grouped below what they share, as deep as leaves at most fifteen groups: each group's folder, and the
/// places of its members.
fn group_by_folder(dirs: &[Vec<String>]) -> Vec<(String, Vec<usize>)> {
    if dirs.is_empty() {
        return Vec::new();
    }
    let common = (0..).take_while(|d| dirs.iter().all(|p| p.len() > *d && p[*d] == dirs[0][*d])).count();
    let key = |parts: &[String], d: usize| if parts.is_empty() { ".".to_string() } else { parts[..d.min(parts.len())].join("/") };
    let mut depth = common + 1;
    loop {
        let keys: std::collections::HashSet<String> = dirs.iter().map(|p| key(p, depth + 1)).collect();
        if keys.len() > 15 || dirs.iter().all(|p| p.len() <= depth) {
            break;
        }
        depth += 1;
    }
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, parts) in dirs.iter().enumerate() {
        let k = key(parts, depth);
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(group) => group.1.push(i),
            None => groups.push((k, vec![i])),
        }
    }
    groups
}

/// A length the camera's zoom scales: `x` pixels at a zoom of one.
fn r(x: f32) -> Rems {
    rems(x / 16.)
}

#[cfg(test)]
mod tests {
    use super::{fold, group_by_folder, settle};

    /// A card (row 0) with eight children (rows 1 to 8), the last with a child of its own (row 9).
    fn wide() -> Vec<Option<usize>> {
        let mut parent_of = vec![None];
        parent_of.extend((1..=8).map(|_| Some(0)));
        parent_of.push(Some(8));
        parent_of
    }

    #[test]
    fn a_card_with_more_than_six_children_shows_five() {
        let (hidden, more) = fold(&wide(), None, &Default::default(), |_| false);
        assert_eq!(hidden, [6, 7, 8, 9].into_iter().collect());
        assert_eq!(more.get(&0), Some(&3));
    }

    #[test]
    fn the_folded_child_you_are_on_stays_with_its_way_there() {
        let (hidden, more) = fold(&wide(), Some(9), &Default::default(), |_| false);
        assert_eq!(hidden, [5, 6, 7].into_iter().collect());
        assert_eq!(more.get(&0), Some(&3));
    }

    #[test]
    fn the_neighbours_of_where_you_are_stay_too() {
        let (hidden, more) = fold(&wide(), Some(1), &[7, 8].into_iter().collect(), |_| false);
        assert_eq!(hidden, [4, 5, 6].into_iter().collect());
        assert_eq!(more.get(&0), Some(&3));
    }

    #[test]
    fn an_opened_card_folds_nothing() {
        let (hidden, more) = fold(&wide(), None, &Default::default(), |row| row == 0);
        assert!(hidden.is_empty() && more.is_empty());
    }

    fn dirs(paths: &[&str]) -> Vec<Vec<String>> {
        paths.iter().map(|p| p.split('/').map(str::to_string).collect()).collect()
    }

    #[test]
    fn few_cores_group_by_their_own_folders() {
        let groups = group_by_folder(&dirs(&["src/a/x", "src/a/x", "src/b"]));
        assert_eq!(groups, vec![("src/a/x".to_string(), vec![0, 1]), ("src/b".to_string(), vec![2])]);
    }

    #[test]
    fn many_cores_group_higher_up_to_stay_under_fifteen() {
        let paths: Vec<String> = (0..20).map(|i| format!("src/a{}/m{i}", i % 3)).collect();
        let groups = group_by_folder(&dirs(&paths.iter().map(String::as_str).collect::<Vec<_>>()));
        assert_eq!(groups.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["src/a0", "src/a1", "src/a2"]);
        assert_eq!(groups.iter().map(|g| g.1.len()).sum::<usize>(), 20);
    }

    #[test]
    fn a_core_alone_joins_the_group_it_shares_most_with() {
        let groups = vec![("a".to_string(), vec![0, 1]), ("b".to_string(), vec![2]), ("c".to_string(), vec![3, 4])];
        let settled = settle(groups, &[(2, 0), (2, 3), (4, 2)]);
        assert_eq!(settled, vec![("c".to_string(), vec![2, 3, 4]), ("a".to_string(), vec![0, 1])]);
    }

    #[test]
    fn the_largest_group_comes_first() {
        let groups = vec![("a".to_string(), vec![0]), ("b".to_string(), vec![1, 2, 3]), ("c".to_string(), vec![4, 5])];
        assert_eq!(settle(groups, &[]).iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
    }

    #[test]
    fn no_cores_make_no_groups() {
        assert!(group_by_folder(&[]).is_empty());
    }
}
