//! Diff's canvas: a diff viewer per file, placed as a left-to-right graph, each file one column right of the files
//! that lead into it, on a stage you pan and zoom. The file you're reading draws labelled edges to the files it's
//! tied to; the rest are faint lines (native/WEBAPP.md §4.1).
use super::code::CodePane;
use super::layered::layered;
use crate::api::{Band, GNode, BANDS};
use crate::model::{Changed, Review};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};

/// The gap between columns, the gap between viewers in a column, and the room above each viewer.
const GX: f32 = 200.;
const GY: f32 = 64.;
const TOP: f32 = 34.;
const FRAME_PAD: f32 = 40.;
/// A viewer's own header, in the world's pixels.
const HEAD: f32 = 36.;
/// Below this zoom a viewer's code is too small to read (under six pixels): it's drawn in miniature, a bar a line.
/// Many files fit the stage only at such zooms, and a bar costs next to nothing where a line of text doesn't.
const MIN_CODE: f32 = 0.5;
/// The most the text of a viewer is magnified.
const MAX_TEXT: f32 = 1.1;
/// How long the camera takes to glide somewhere, in seconds: the web app's --dur.
const GLIDE: f32 = 0.32;

/// Draws its child with the rem that many pixels wide: everything the child sizes in rems, the diff viewer's
/// code included, scales with it. This is how the canvas zooms.
pub(super) struct Scaled {
    pub rem: Pixels,
    pub child: AnyElement,
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (window.with_rem_size(Some(self.rem), |window| self.child.request_layout(window, cx)), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        window.with_rem_size(Some(self.rem), |window| {
            self.child.prepaint(window, cx);
        });
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        window.with_rem_size(Some(self.rem), |window| self.child.paint(window, cx));
    }
}

/// A length the zoom scales: `x` pixels at a zoom of one.
fn r(x: f32) -> Rems {
    rems(x / 16.)
}

/// A file on the canvas: its sections, and where its viewer sits in the world.
struct FileBox {
    path: String,
    /// The band of its most central section: a label, not a column.
    band: Band,
    changed: bool,
    core: bool,
    /// Its pages, by where they are in the file.
    sections: Vec<String>,
    added: usize,
    removed: usize,
    /// Where each section starts down the viewer's body, by an estimate of its rows.
    tops: Vec<f32>,
    /// Its code in miniature: for each line, how far down the body, where its text starts, how long it is, and
    /// whether it's added (1), removed (2), or a section's heading (3).
    mini: std::rc::Rc<Vec<(f32, f32, f32, u8)>>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Camera {
    tx: f32,
    ty: f32,
    s: f32,
}

pub struct DiffCanvas {
    review: Entity<Review>,
    files: Vec<FileBox>,
    /// Ties between files (from, to), with the label of the first edge that makes each.
    /// … and the sections the tie is between, to anchor its edge at them.
    links: Vec<(usize, usize, Option<String>, String, String)>,
    /// A heading over each group of files: where it sits in the world, and what it says.
    headings: Vec<(f32, String)>,
    panes: HashMap<String, Entity<CodePane>>,
    camera: Camera,
    /// Where the stage is in the window; nothing until it's first drawn.
    stage: Option<Bounds<Pixels>>,
    /// The stage size the files were laid out for: a viewer is never taller than fits it.
    built_for: Size<Pixels>,
    /// Whether the camera has been set for what's shown: false after a rebuild, a level change, a new stage.
    framed: bool,
    /// You're in a file: clicking into one, or stepping, engages; the background disengages.
    engaged: bool,
    /// A drag of the background: where it started, and the camera then.
    drag: Option<(Point<Pixels>, Camera)>,
    /// The camera before `fit`, to go back to.
    before_fit: Option<Camera>,
    /// Counts the camera's moves: none yet means the first frame of a stage, which doesn't glide.
    moves: usize,
    /// How many viewers' code was first drawn this frame, and whether more are waiting their turn: a file's first
    /// drawing reads and colours its code, and a stage full of them at once is a frame you'd see.
    fresh: usize,
    waiting: bool,
    /// A glide under way: from, to, and when it set off.
    glide: Option<(Camera, Camera, std::time::Instant)>,
    /// Viewers you've dragged somewhere: where, in the world. Kept while the review is open.
    placed: HashMap<String, (f32, f32)>,
    /// A viewer being dragged by its header: which, where the pointer went down, and where the viewer was.
    moving: Option<(usize, Point<Pixels>, (f32, f32))>,
    /// The section each viewer was last scrolled to, by its file: where its body starts, for anchoring edges.
    revealed: HashMap<String, String>,
    _subscription: Subscription,
}

impl DiffCanvas {
    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| {
            match change {
                Changed::Graph => this.build(cx),
                Changed::Settings => {
                    // Split viewers are wider: lay the files out again.
                    let w = Self::width(review.read(cx));
                    if this.files.first().is_some_and(|f| f.w != w) {
                        this.build(cx);
                    }
                }
                Changed::Focus => {
                    this.engaged = true;
                    this.track(cx);
                    this.follow(cx);
                }
                Changed::Level => {
                    if review.read(cx).level == 0 {
                        this.engaged = false;
                    }
                    this.framed = false;
                }
                _ => {}
            }
            cx.notify();
        });
        let mut canvas = Self {
            review,
            files: Vec::new(),
            links: Vec::new(),
            headings: Vec::new(),
            panes: HashMap::new(),
            camera: Camera { tx: 0., ty: 0., s: 1. },
            stage: None,
            built_for: size(px(1440.), px(900.)),
            framed: false,
            engaged: true,
            drag: None,
            before_fit: None,
            moves: 0,
            glide: None,
            fresh: 0,
            waiting: false,
            placed: HashMap::new(),
            moving: None,
            revealed: HashMap::new(),
            _subscription: subscription,
        };
        canvas.build(cx);
        canvas
    }

    fn width(review: &Review) -> f32 {
        if review.setting("diffLayout", "split") == "split" { 1280. } else { 840. }
    }

    /// The zoom at which a viewer spans the stage, less its padding.
    fn fit_scale(&self, w: f32) -> f32 {
        ((f32::from(self.built_for.width) - 2. * FRAME_PAD) / w).max(0.3)
    }

    /// Reads the files and their ties from the walk, and places them.
    fn build(&mut self, cx: &mut Context<Self>) {
        let review = self.review.read(cx);
        let w = Self::width(review);
        // A viewer is never taller than the stage shows at the zoom that fits its width.
        let cap = ((f32::from(self.built_for.height) - 2. * FRAME_PAD) / self.fit_scale(w)).max(240.).round();
        // Each node once: at its first placement along the walk.
        let mut first: HashMap<&str, &str> = HashMap::new();
        let mut files: Vec<FileBox> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut order: Vec<(usize, u32)> = Vec::new(); // each section's file and line, beside `sections`
        let mut section_file: HashMap<String, usize> = HashMap::new();
        for pid in &review.ix.walk {
            let (Some(placed), Some(node)) = (review.get(pid), review.node_of(pid)) else { continue };
            if first.contains_key(placed.pl.node.as_str()) {
                continue;
            }
            first.insert(&placed.pl.node, pid);
            let path = node.path().to_string();
            let f = *at.entry(path.clone()).or_insert_with(|| {
                files.push(FileBox { path, band: placed.pl.band, changed: false, core: false, sections: Vec::new(), added: 0, removed: 0, tops: Vec::new(), mini: Default::default(), x: 0., y: 0., w, h: 0. });
                files.len() - 1
            });
            let file = &mut files[f];
            if (placed.pl.band.index() as i32 - 2).abs() < (file.band.index() as i32 - 2).abs() {
                file.band = placed.pl.band;
            }
            file.changed |= node.is_change();
            file.core |= placed.pl.band == Band::Core;
            let (a, d) = review.stat(pid);
            file.added += a;
            file.removed += d;
            let line = match node {
                GNode::Context { location, .. } => location.line,
                _ => review.hunks_of(pid).iter().map(|h| h.new_start).min().unwrap_or(0),
            };
            file.sections.push(pid.clone());
            order.push((f, line));
            section_file.insert(pid.clone(), f);
        }
        // Sections by where they are in their file.
        for (f, file) in files.iter_mut().enumerate() {
            let mut lines: Vec<(u32, String)> = Vec::new();
            let mut all = order.iter().filter(|o| o.0 == f).map(|o| o.1);
            for pid in file.sections.drain(..) {
                lines.push((all.next().unwrap_or(0), pid));
            }
            lines.sort_by_key(|l| l.0);
            file.sections = lines.into_iter().map(|l| l.1).collect();
        }
        // How tall each wants to be: its lines, and a header and a reason per section. And its code in miniature: a
        // bar per line, for when the letters would be too small to read.
        for file in &mut files {
            let mut rows = 0.;
            let mut mini: Vec<(f32, f32, f32, u8)> = Vec::new();
            let mut bar = |rows: f32, text: &str, kind: u8| {
                let indent = text.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 2. } else { 1. }).sum::<f32>();
                let len = text.trim().chars().count() as f32;
                if rows < cap && (len > 0. || kind > 0) {
                    let x = 96. + indent * 7.2;
                    mini.push((rows, x, (len * 7.2).min((w - x - 16.).max(0.)), kind));
                }
            };
            file.tops.clear();
            for pid in &file.sections {
                file.tops.push(rows);
                bar(rows + 30., &"x".repeat(30), 3);
                rows += 84.;
                match review.node_of(pid) {
                    Some(GNode::Context { snippet, .. }) => {
                        for line in &snippet.lines {
                            bar(rows, line, 0);
                            rows += 19.2;
                        }
                    }
                    _ => {
                        for hunk in review.hunks_of(pid) {
                            rows += 24.;
                            for line in &hunk.lines {
                                bar(rows, &line.s, match line.t.as_str() {
                                    "+" => 1,
                                    "-" => 2,
                                    _ => 0,
                                });
                                rows += 19.2;
                            }
                        }
                    }
                }
            }
            file.mini = std::rc::Rc::new(mini);
            file.h = HEAD + rows.min(cap);
        }
        // Ties between files: every edge whose ends are sections of two different files.
        let section = |pid: &str| review.get(pid).and_then(|p| first.get(p.pl.node.as_str())).map(|c| c.to_string());
        let canon = |pid: &str| section(pid).and_then(|c| section_file.get(&c).copied());
        let mut links: Vec<(usize, usize, Option<String>, String, String)> = Vec::new();
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        for edge in &review.graph.edges {
            if let (Some(a), Some(b)) = (canon(&edge.from), canon(&edge.to)) {
                if a != b && seen.insert((a, b)) {
                    links.push((a, b, edge.label.clone().filter(|l| !l.is_empty()), section(&edge.from).unwrap_or_default(), section(&edge.to).unwrap_or_default()));
                }
            }
        }
        // Preferred order: by band, then by the walk.
        let mut by: Vec<usize> = (0..files.len()).collect();
        by.sort_by_key(|&f| (BANDS.iter().position(|b| *b == files[f].band).unwrap_or(2), f));
        let rank_of: HashMap<usize, usize> = by.iter().enumerate().map(|(i, &f)| (f, i)).collect();
        let heights: Vec<f32> = by.iter().map(|&f| files[f].h).collect();
        let edges: Vec<(usize, usize)> = links.iter().map(|(a, b, ..)| (rank_of[a], rank_of[b])).collect();
        let placed = layered(by.len(), &edges, &heights, GY, GY * 2. + TOP);
        for (i, &f) in by.iter().enumerate() {
            files[f].x = placed.rank[i] as f32 * (w + GX);
            files[f].y = placed.y[i] + TOP;
            // Where you dragged it wins over where the layout would put it.
            if let Some((x, y)) = self.placed.get(&files[f].path) {
                (files[f].x, files[f].y) = (*x, *y);
            }
        }
        // A heading over each group: the cores whose changes are in it, or that nothing links its files.
        let mut headings = Vec::new();
        for (top, linked, members) in &placed.groups {
            if !*linked {
                headings.push((*top, "Not linked to other files".to_string()));
                continue;
            }
            let mut cores: Vec<usize> = members.iter().flat_map(|&i| files[by[i]].sections.iter()).filter_map(|pid| review.get(pid)).filter(|p| p.pl.band == Band::Core).map(|p| p.ci).collect();
            cores.sort();
            cores.dedup();
            if cores.is_empty() {
                continue;
            }
            let mut text = cores.iter().take(3).map(|ci| format!("core {} · {}", ci + 1, review.graph.cores[*ci].title)).collect::<Vec<_>>().join("   ·   ");
            if cores.len() > 3 {
                text.push_str(&format!("   +{}", cores.len() - 3));
            }
            headings.push((*top, text));
        }
        let paths: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
        self.panes.retain(|path, _| paths.contains(path.as_str()));
        let pages: Vec<(String, Vec<String>)> = files.iter().map(|f| (f.path.clone(), f.sections.clone())).collect();
        self.files = files;
        self.links = links;
        self.headings = headings;
        self.framed = false;
        for (path, sections) in pages {
            if let Some(pane) = self.panes.get(&path) {
                pane.update(cx, |pane, cx| {
                    if pane.pages() != sections.as_slice() {
                        pane.set_pages(sections, cx);
                    }
                });
            }
        }
        cx.notify();
    }

    /// Moves the camera: at once, or (`glide`) over a third of a second, unless motion is off. A glide is drawn a
    /// frame at a time, each placed by the clock: a slow frame makes it coarser, never longer.
    fn go(&mut self, to: Camera, glide: bool, cx: &mut Context<Self>) {
        self.moves += 1;
        let from = self.camera;
        if !glide || self.review.read(cx).setting("motion", "system") == "off" || from == to {
            self.camera = to;
            self.glide = None;
        } else {
            self.glide = Some((from, to, std::time::Instant::now()));
        }
        cx.notify();
    }

    /// Where a glide has got to, if one is under way; and whether it has further to go.
    fn advance(&mut self) -> bool {
        let Some((from, to, start)) = self.glide else { return false };
        let t = (start.elapsed().as_secs_f32() / GLIDE).min(1.);
        // Ease out: fast away, slow to rest.
        let e = 1. - (1. - t).powi(3);
        let mix = |a: f32, b: f32| a + (b - a) * e;
        self.camera = if t >= 1. { to } else { Camera { tx: mix(from.tx, to.tx), ty: mix(from.ty, to.ty), s: mix(from.s, to.s) } };
        if t >= 1. {
            self.glide = None;
        }
        t < 1.
    }

    /// The file the focus is in.
    fn active(&self, cx: &App) -> Option<usize> {
        let review = self.review.read(cx);
        let path = review.node_of(&review.focus)?.path();
        self.files.iter().position(|f| f.path == path)
    }

    fn stage_size(&self) -> (f32, f32) {
        let size = self.stage.map(|s| s.size).unwrap_or(self.built_for);
        (f32::from(size.width), f32::from(size.height))
    }

    /// Sets the camera for the level: the whole canvas at the overview, else the file you're in.
    fn frame(&mut self, cx: &mut Context<Self>) {
        // The first frame of a stage is where it starts; after that the camera travels.
        let glide = self.stage.is_some() && self.moves > 0;
        let (sw, sh) = self.stage_size();
        let level = self.review.read(cx).level;
        match self.active(cx).filter(|_| level > 0) {
            Some(f) => {
                let file = &self.files[f];
                let s = self.fit_scale(file.w).min((sh - 2. * FRAME_PAD) / file.h);
                let ty = if file.h * s <= sh - 2. * FRAME_PAD { (sh - file.h * s) / 2. - file.y * s } else { FRAME_PAD - file.y * s };
                self.go(Camera { s, tx: (sw - file.w * s) / 2. - file.x * s, ty }, glide, cx);
            }
            None => {
                let (right, bottom) = self.files.iter().fold((1f32, 1f32), |(r, b), f| (r.max(f.x + f.w), b.max(f.y + f.h)));
                let s = ((sw - 2. * FRAME_PAD) / right).min((sh - 2. * FRAME_PAD) / bottom).clamp(0.2, 1.);
                let ty = if bottom * s <= sh - 2. * FRAME_PAD { (sh - bottom * s) / 2. } else { FRAME_PAD };
                self.go(Camera { s, tx: ((sw - right * s) / 2.).max(FRAME_PAD), ty }, glide, cx);
            }
        }
        self.before_fit = None;
        self.framed = true;
    }

    /// After the focus moves: keeps the zoom, and brings the file it moved to on stage if it isn't wholly there.
    fn track(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.active(cx) else { return };
        let (sw, sh) = self.stage_size();
        let (file, c) = (&self.files[f], self.camera);
        let (x, y, w, h) = (file.x * c.s + c.tx, file.y * c.s + c.ty, file.w * c.s, file.h * c.s);
        let mut to = c;
        if x < 0. || x + w > sw {
            to.tx = (sw - w) / 2. - file.x * c.s;
        }
        if y < 0. || y + h > sh {
            to.ty = if h <= sh - 2. * FRAME_PAD { (sh - h) / 2. - file.y * c.s } else { FRAME_PAD - file.y * c.s };
        }
        self.go(to, true, cx);
    }

    /// Scrolls the focus's viewer to it, and every viewer an edge reaches to the section it reaches.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let review = self.review.read(cx);
        let focus = review.focus.clone();
        let (up, down) = review.neighbours(&focus);
        let mut reveal: Vec<String> = if review.from_code { Vec::new() } else { vec![focus] };
        reveal.extend(up.iter().map(|e| review.canonical(&e.from)));
        reveal.extend(down.iter().map(|e| review.canonical(&e.to)));
        for pid in reveal {
            let file = self.files.iter().find(|f| f.sections.contains(&pid)).map(|f| f.path.clone());
            if let Some(path) = &file {
                self.revealed.insert(path.clone(), pid.clone());
            }
            let pane = file.and_then(|path| self.panes.get(&path)).cloned();
            if let Some(pane) = pane {
                pane.update(cx, |pane, cx| pane.reveal(&pid, cx));
            }
        }
    }

    /// Zooms by `k` about a point of the stage, which stays where it is.
    fn zoom_at(&mut self, k: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(stage) = self.stage else { return };
        let (px_, py) = (f32::from(at.x - stage.origin.x), f32::from(at.y - stage.origin.y));
        let max = self.files.first().map_or(1., |f| self.fit_scale(f.w)).max(self.camera.s);
        let s = (self.camera.s * k).clamp(0.15, max);
        let k = s / self.camera.s;
        self.glide = None;
        self.camera = Camera { s, tx: px_ - (px_ - self.camera.tx) * k, ty: py - (py - self.camera.ty) * k };
        self.before_fit = None;
        cx.notify();
    }

    /// The viewer of the file you're in, once it has been drawn.
    pub fn active_pane(&self, cx: &App) -> Option<Entity<CodePane>> {
        self.active(cx).and_then(|f| self.panes.get(&self.files[f].path)).cloned()
    }

    /// The arrows: to a file that leads into this one (left) or that it leads into (right), or the file above or
    /// below in its column. Answers whether there was one.
    pub fn move_file(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) -> bool {
        let Some(a) = self.active(cx) else { return false };
        let here = &self.files[a];
        let target = if dx != 0 {
            let mut ends: Vec<usize> = self.links.iter().filter_map(|(x, y, ..)| if dx < 0 && *y == a { Some(*x) } else if dx > 0 && *x == a { Some(*y) } else { None }).collect();
            // The nearest in height first; with no tie that way, the nearest file in the next column over.
            ends.sort_by(|p, q| (self.files[*p].y - here.y).abs().partial_cmp(&(self.files[*q].y - here.y).abs()).unwrap_or(std::cmp::Ordering::Equal));
            ends.first().copied().or_else(|| {
                (0..self.files.len())
                    .filter(|&f| if dx < 0 { self.files[f].x < here.x - 1. } else { self.files[f].x > here.x + 1. })
                    .min_by(|&p, &q| {
                        let d = |f: usize| ((self.files[f].x - here.x).abs(), (self.files[f].y - here.y).abs());
                        d(p).partial_cmp(&d(q)).unwrap_or(std::cmp::Ordering::Equal)
                    })
            })
        } else {
            (0..self.files.len())
                .filter(|&f| f != a && (self.files[f].x - here.x).abs() < 1. && if dy < 0 { self.files[f].y < here.y } else { self.files[f].y > here.y })
                .min_by(|&p, &q| (self.files[p].y - here.y).abs().partial_cmp(&(self.files[q].y - here.y).abs()).unwrap_or(std::cmp::Ordering::Equal))
        };
        let Some(f) = target else { return false };
        let review = self.review.read(cx);
        let pid = self.files[f].sections.iter().find(|pid| !review.is_reviewed(pid)).or(self.files[f].sections.first()).cloned();
        if let Some(pid) = pid {
            self.review.update(cx, |r, cx| {
                let level = r.level.max(1);
                r.set_focus(&pid, Some(level), cx)
            });
        }
        true
    }

    /// Fill: the file you're on across the whole stage, flush with its top-left. Again, back to where you were.
    pub fn fill(&mut self, cx: &mut Context<Self>) {
        if let Some(before) = self.before_fit.take() {
            return self.go(before, true, cx);
        }
        let Some(f) = self.active(cx) else { return };
        let (sw, _) = self.stage_size();
        let (file, before) = (&self.files[f], self.camera);
        let s = sw / file.w;
        let to = Camera { s, tx: -file.x * s, ty: -file.y * s };
        self.before_fit = Some(before);
        self.engaged = true;
        self.go(to, true, cx);
    }

    /// Zooms by `k` about the middle of the stage; `None` frames the level's usual view again.
    pub fn zoom_by(&mut self, k: Option<f32>, cx: &mut Context<Self>) {
        match (k, self.stage) {
            (Some(k), Some(stage)) => self.zoom_at(k, stage.center(), cx),
            _ => {
                self.framed = false;
                cx.notify();
            }
        }
    }

    /// Fit: the file you're on as wide as it goes, its top at the top. Again, back to where the camera was.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        if let Some(before) = self.before_fit.take() {
            return self.go(before, true, cx);
        }
        let Some(f) = self.active(cx) else { return };
        let (sw, _) = self.stage_size();
        let (file, before) = (&self.files[f], self.camera);
        let s = self.fit_scale(file.w);
        let to = Camera { s, tx: (sw - file.w * s) / 2. - file.x * s, ty: FRAME_PAD - file.y * s };
        self.before_fit = Some(before);
        self.engaged = true;
        self.go(to, true, cx);
    }

    /// Where a file's viewer is on the stage: left, top, width, height.
    fn on_stage(&self, f: usize) -> (f32, f32, f32, f32) {
        let (file, c) = (&self.files[f], self.camera);
        (file.x * c.s + c.tx, file.y * c.s + c.ty, file.w * c.s, file.h * c.s)
    }

    fn viewer(&mut self, f: usize, active: bool, related: bool, cx: &mut Context<Self>) -> AnyElement {
        let (x, y, w, h) = self.on_stage(f);
        let s = self.camera.s;
        let with_code = s >= MIN_CODE;
        // The file you're in is drawn at once; of the others, two new ones a frame, the rest in miniature till then.
        let pane = match self.panes.get(&self.files[f].path) {
            _ if !with_code => None,
            Some(pane) => Some(pane.clone()),
            None if !active && self.fresh >= 2 => {
                self.waiting = true;
                None
            }
            None => {
                self.fresh += 1;
                let (path, sections, review) = (self.files[f].path.clone(), self.files[f].sections.clone(), self.review.clone());
                Some(self.panes.entry(path).or_insert_with(|| cx.new(|cx| CodePane::new(review, sections, cx).in_file())).clone())
            }
        };
        let review = self.review.read(cx);
        let file = &self.files[f];
        let theme = cx.theme();
        let (muted, border, accent, ok, danger, panel, background) = (theme.muted_foreground, theme.border, theme.blue, theme.green, theme.red, theme.muted, theme.background);
        let level = review.level;
        let in_core = review.get(&review.focus).map(|p| p.ci).is_some_and(|ci| file.sections.iter().any(|pid| review.get(pid).is_some_and(|p| p.ci == ci)));
        // How much a viewer stands out: the one you're in and the ones it reaches; then changed files (of the
        // core you're in, zoomed to it); then the rest.
        let opacity = if active || (self.engaged && related) {
            1.
        } else if file.changed && (level != 1 || in_core) {
            if self.engaged { 0.85 } else { 1. }
        } else {
            0.5
        };
        let read = review.is_file_read(&file.path);
        let (dir, name) = file.path.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), file.path.clone()));
        let (mark_review, mark_path) = (self.review.clone(), file.path.clone());
        let details_review = self.review.clone();
        let first = file.sections.iter().find(|pid| !review.is_reviewed(pid)).or(file.sections.first()).cloned();
        let l = crate::ui::look(cx);
        let header = h_flex()
            .id(("handle", f))
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.moving = Some((f, event.position, (this.files[f].x, this.files[f].y)));
                    cx.notify();
                }),
            )
            .h(r(HEAD))
            .flex_none()
            .pl(r(10.))
            .pr(r(6.))
            .gap(r(8.))
            .bg(l.raised)
            .border_b_1()
            .border_color(l.line)
            .font_family(l.mono.clone())
            .text_size(r(12.))
            .child(div().flex_none().size(r(9.)).rounded_full().when(file.changed, |g| g.bg(l.muted)).when(!file.changed, |g| g.border_1().border_color(l.muted)))
            .child(h_flex().flex_1().min_w_0().child(div().truncate().child(dir)).child(div().flex_none().font_weight(FontWeight::BOLD).child(name)))
            .child(div().flex_none().px(r(5.)).rounded(px(2.)).border_1().border_color(if file.band == Band::Core { l.text } else { l.line }).text_size(r(10.)).text_color(if file.band == Band::Core { l.text } else { l.muted }).child(file.band.label().to_uppercase()))
            .child(if file.changed { h_flex().flex_none().gap(r(5.)).child(div().text_color(l.ok).child(format!("+{}", file.added))).child(div().text_color(l.risk).child(format!("−{}", file.removed))).into_any_element() } else { div().flex_none().text_color(l.muted).child("untouched").into_any_element() })
            .child(div().id(("viewed", f)).font_family(l.sans.clone()).child(crate::ui::check("Mark viewed", read, &l)).on_click(move |_, _, cx| mark_review.update(cx, |r, cx| r.mark_file(&mark_path, cx))))
            .when_some(pane.clone().filter(|pane| active && pane.read(cx).talk(cx) > 0), |row, pane| {
                let (talk, quiet) = (pane.read(cx).talk(cx), pane.read(cx).is_quiet());
                row.child(Button::new(("talk", f)).xsmall().ghost().label(format!("◂ {talk}")).when(quiet, |b| b.opacity(0.5)).tooltip(if quiet { "Show the comments in this file" } else { "Collapse the comments in this file" }).on_click(move |_, _, cx| pane.update(cx, |pane, cx| pane.toggle_comments(cx))))
            })
            .when_some(pane.clone().filter(|_| active), |row, pane| {
                let split = pane.read(cx).is_split(cx);
                row.child(Button::new(("layout", f)).xsmall().ghost().label(if split { "▤" } else { "◫" }).tooltip(if split { "Show this file inline · l for every file" } else { "Show this file split · l for every file" }).on_click(move |_, _, cx| pane.update(cx, |pane, cx| pane.toggle_layout(cx))))
            })
            .when_some(pane.clone().filter(|_| active), |row, pane| {
                row.child(Button::new(("note", f)).xsmall().ghost().label("✎").tooltip("Private note on this file · only you see it").on_click(move |_, window, cx| pane.update(cx, |pane, cx| pane.note_on_file(window, cx))))
            })
            .when(active && with_code, |row| row.child(Button::new(("details", f)).xsmall().ghost().icon(IconName::Maximize).tooltip("Details: this file on its own · or g").on_click(move |_, _, cx| details_review.update(cx, |r, cx| r.set_level(2, cx)))));
        let _ = (muted, border, accent, ok, danger, panel);
        let body = match pane {
            Some(pane) => div().flex_1().min_h_0().child(pane).into_any_element(),
            None => {
                let (mini, l) = (file.mini.clone(), l.clone());
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let (o, line) = (bounds.origin, (19.2 * s * 0.5).max(1.));
                        for (top, x, len, kind) in mini.iter() {
                            let y = o.y + px(top * s + 19.2 * s * 0.25);
                            if y > bounds.bottom() {
                                break;
                            }
                            let (ink, tint) = match kind {
                                1 => (l.ok.opacity(0.7), Some(l.ok.opacity(0.12))),
                                2 => (l.risk.opacity(0.7), Some(l.risk.opacity(0.12))),
                                3 => (l.muted.opacity(0.7), None),
                                _ => (l.faint.opacity(0.45), None),
                            };
                            if let Some(tint) = tint {
                                window.paint_quad(fill(Bounds::new(point(o.x, o.y + px(top * s)), size(bounds.size.width, px(19.2 * s))), tint));
                            }
                            if *len > 0. {
                                window.paint_quad(fill(Bounds::new(point(o.x + px(x * s), y), size(px(len * s), px(line))), ink));
                            }
                        }
                    },
                )
                .flex_1()
                .into_any_element()
            }
        };
        // Past 1.1× the viewer grows and its text doesn't: more of the file, not bigger letters.
        let rem = window_rem() * s.min(MAX_TEXT);
        let content = Scaled { rem: px(rem), child: v_flex().size_full().child(header).child(body).into_any_element() };
        let mut frame = div()
            .id(("file", f))
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .rounded(px(4.))
            .border_1()
            .border_color(if active { accent } else { border })
            .when(!file.changed, |v| v.border_dashed())
            .when(active || (self.engaged && related), |v| v.shadow_lg())
            .bg(background)
            .opacity(opacity)
            .overflow_hidden()
            .child(content);
        if !active {
            // A viewer you're not in is one thing to click: the click takes you into it. The wheel over it moves
            // the canvas, as over the background.
            let model = self.review.clone();
            frame = frame.child(
                div()
                    .id(("enter", f))
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        if let Some(pid) = &first {
                            model.update(cx, |r, cx| {
                                let level = r.level.max(1);
                                r.set_focus(pid, Some(level), cx)
                            });
                        }
                    })
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| this.wheel(event, window, cx)))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.zoom_at(1. + event.delta, event.position, cx))),
            );
        }
        frame.into_any_element()
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        if event.modifiers.platform || event.modifiers.control {
            return self.zoom_at((f32::from(delta.y) * 0.01).exp(), event.position, cx);
        }
        self.glide = None;
        self.camera.tx += f32::from(delta.x);
        self.camera.ty += f32::from(delta.y);
        self.before_fit = None;
        cx.notify();
    }
}

/// The window's own rem, in pixels: what a zoom of one draws at.
fn window_rem() -> f32 {
    16.
}

impl Render for DiffCanvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.files.is_empty() {
            return super::code::empty("Nothing to show", cx).into_any_element();
        }
        if !self.framed {
            self.frame(cx);
        }
        if self.advance() {
            window.request_animation_frame();
        }
        let active = self.active(cx);
        let (sw, sh) = self.stage_size();
        let theme = cx.theme();
        let (line, hot, label_bg, label_fg, border) = (theme.border, theme.muted_foreground, theme.background, theme.muted_foreground, theme.border);
        let heading_fg = crate::ui::look(cx).faint;
        let level = self.review.read(cx).level;
        let related: HashSet<usize> = active.map_or_else(HashSet::new, |a| self.links.iter().filter(|(x, y, ..)| *x == a || *y == a).map(|(x, y, ..)| if *x == a { *y } else { *x }).collect());
        // Edges: from a file's right side to the next file's left, at the height of their headers; two files of
        // one column are tied round their right sides.
        let c = self.camera;
        let mut curves: Vec<(Point<Pixels>, Point<Pixels>, Point<Pixels>, Point<Pixels>, bool)> = Vec::new();
        let mut labels: Vec<(f32, f32, String)> = Vec::new();
        // Where down a viewer a section's heading is: by its estimated start, less that of the section the viewer
        // was last scrolled to; kept inside the viewer, so a section scrolled out pins its edge to that border.
        let anchor = |f: usize, pid: &str| {
            let file = &self.files[f];
            let top = |pid: &str| file.sections.iter().position(|s| s == pid).and_then(|i| file.tops.get(i)).copied();
            let scrolled = self.revealed.get(&file.path).and_then(|pid| top(pid)).unwrap_or(0.);
            (HEAD + 22. + top(pid).unwrap_or(0.) - scrolled).clamp(HEAD / 2., file.h - 10.)
        };
        for (a, b, label, from_pid, to_pid) in &self.links {
            let is_hot = self.engaged && (Some(*a) == active || Some(*b) == active);
            let ((ax, ay, aw, _), (bx, by, _, _)) = (self.on_stage(*a), self.on_stage(*b));
            let (ay, by) = (ay + anchor(*a, from_pid) * c.s, by + anchor(*b, to_pid) * c.s);
            let head = 0.;
            let (from, to, c1, c2) = if (self.files[*a].x - self.files[*b].x).abs() < self.files[*a].w / 2. {
                let bulge = ax + aw + 70. * c.s;
                (point(px(ax + aw), px(ay + head)), point(px(ax + aw), px(by + head)), point(px(bulge), px(ay + head)), point(px(bulge), px(by + head)))
            } else {
                let mid = (ax + aw + bx) / 2.;
                (point(px(ax + aw), px(ay + head)), point(px(bx), px(by + head)), point(px(mid), px(ay + head)), point(px(mid), px(by + head)))
            };
            if let (true, Some(label)) = (is_hot, label) {
                labels.push(((f32::from(from.x) + f32::from(to.x)) / 2., (f32::from(from.y) + f32::from(to.y)) / 2., label.replace('`', "")));
            }
            // An edge wholly off the stage isn't drawn: a curve is costly to make.
            let (xs, ys) = ([from.x, to.x, c1.x, c2.x].map(f32::from), [from.y, to.y, c1.y, c2.y].map(f32::from));
            let (lo, hi) = (|v: &[f32; 4]| v.iter().copied().fold(f32::MAX, f32::min), |v: &[f32; 4]| v.iter().copied().fold(f32::MIN, f32::max));
            if hi(&xs) < 0. || lo(&xs) > sw || hi(&ys) < 0. || lo(&ys) > sh {
                continue;
            }
            curves.push((from, to, c1, c2, is_hot));
        }
        let this = cx.entity();
        let wires = canvas(
            // The stage's place in the window, for turning the pointer's position into the stage's.
            move |bounds, _, cx| {
                this.update(cx, |this, cx| {
                    if this.stage != Some(bounds) {
                        let first = this.stage.is_none();
                        this.stage = Some(bounds);
                        let (dw, dh) = (f32::from(bounds.size.width - this.built_for.width).abs(), f32::from(bounds.size.height - this.built_for.height).abs());
                        if dw > 4. || dh > 4. {
                            this.built_for = bounds.size;
                            this.build(cx);
                        } else if first {
                            this.framed = false;
                        }
                        cx.notify();
                    }
                })
            },
            move |bounds, _, window, _| {
                // Paths aren't clipped to the stage by themselves, and a long edge would run over the file tree.
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (from, to, c1, c2, is_hot) in curves {
                    let o = bounds.origin;
                    let mut path = PathBuilder::stroke(px(if is_hot { 2. } else { 1.5 }));
                    path.move_to(o + from);
                    path.cubic_bezier_to(o + to, o + c1, o + c2);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, if is_hot { hot } else { line.opacity(0.6) });
                    }
                }
                });
            },
        )
        .absolute()
        .size_full();
        let visible: Vec<usize> = (0..self.files.len())
            .filter(|&f| {
                let (x, y, w, h) = self.on_stage(f);
                x < sw && x + w > 0. && y < sh && y + h > 0.
            })
            .collect();
        (self.fresh, self.waiting) = (0, false);
        let viewers: Vec<AnyElement> = visible.into_iter().map(|f| self.viewer(f, Some(f) == active && self.engaged, related.contains(&f), cx)).collect();
        if self.waiting {
            window.request_animation_frame();
        }
        let active_rect = active.filter(|_| self.engaged).map(|f| self.on_stage(f));
        div()
            .id("canvas")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, window, cx| {
                // Over the file you're in, the wheel is its own: it scrolls its code.
                if let (Some(stage), Some((x, y, w, h)), false) = (this.stage, active_rect, event.modifiers.platform || event.modifiers.control) {
                    let (px_, py) = (f32::from(event.position.x - stage.origin.x), f32::from(event.position.y - stage.origin.y));
                    if px_ >= x && px_ <= x + w && py >= y && py <= y + h {
                        return;
                    }
                }
                this.wheel(event, window, cx)
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.zoom_at(1. + event.delta, event.position, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let Some(stage) = this.stage else { return };
                    let (px_, py) = (f32::from(event.position.x - stage.origin.x), f32::from(event.position.y - stage.origin.y));
                    let over_file = (0..this.files.len()).any(|f| {
                        let (x, y, w, h) = this.on_stage(f);
                        px_ >= x && px_ <= x + w && py >= y && py <= y + h
                    });
                    if !over_file {
                        this.glide = None;
                        this.drag = Some((event.position, this.camera));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                // A viewer held by its header follows the pointer, once it has moved a little.
                if let Some((f, start, (x, y))) = this.moving {
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.moving = None;
                        return;
                    }
                    let (dx, dy) = (f32::from(event.position.x - start.x), f32::from(event.position.y - start.y));
                    if dx.abs() > 4. || dy.abs() > 4. || this.placed.contains_key(&this.files[f].path) {
                        let s = this.camera.s;
                        (this.files[f].x, this.files[f].y) = (x + dx / s, y + dy / s);
                        this.placed.insert(this.files[f].path.clone(), (this.files[f].x, this.files[f].y));
                        cx.notify();
                    }
                    return;
                }
                let Some((start, camera)) = this.drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                    return;
                }
                this.camera = Camera { tx: camera.tx + f32::from(event.position.x - start.x), ty: camera.ty + f32::from(event.position.y - start.y), ..camera };
                this.before_fit = None;
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    if this.moving.take().is_some() {
                        return cx.notify();
                    }
                    // A click on the background, not a drag of it, leaves the file you were in.
                    if let Some((start, _)) = this.drag.take() {
                        if f32::from((event.position.x - start.x).abs()) < 4. && f32::from((event.position.y - start.y).abs()) < 4. {
                            this.engaged = false;
                        }
                        cx.notify();
                    }
                }),
            )
            .child(wires)
            .children(self.headings.iter().map(|(top, text)| {
                div().absolute().left(px(4. * c.s + c.tx)).top(px(*top * c.s + c.ty + 6. * c.s)).whitespace_nowrap().text_size(px((11. * c.s).max(7.))).text_color(heading_fg).child(text.to_uppercase())
            }))
            .children(viewers)
            .children(labels.into_iter().filter(|_| level < 2).map(|(x, y, label)| {
                div().absolute().left(px(x - 70.)).top(px(y - 9.)).w(px(140.)).flex().justify_center().child(div().px_1p5().rounded_sm().border_1().border_color(border).bg(label_bg).text_xs().text_color(label_fg).max_w(px(140.)).truncate().child(label))
            }))
            .into_any_element()
    }
}
