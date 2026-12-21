//! Diff's canvas: a diff viewer per file, placed as a left-to-right graph, each file one column right of the files
//! that lead into it, on a stage you pan and zoom. The file you're reading draws labelled edges to the files it's
//! tied to; the rest are faint lines (native/WEBAPP.md §4.1).
use super::code::{CodePane, Drawn, FAR};
use super::layered::layered;
use crate::api::{Band, GNode, BANDS};
use crate::model::{Changed, Review};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The gap between columns, the gap between viewers in a column, and the room above each viewer.
const GX: f32 = 200.;
const GY: f32 = 64.;
const TOP: f32 = 34.;
const FRAME_PAD: f32 = 40.;
/// The margin round a fitted viewer, on all four sides: room to read, and stage enough round it to grab and pan.
const FIT_PAD: f32 = 32.;
/// A viewer's own header, in the world's pixels.
const HEAD: f32 = 36.;
/// Below this zoom a viewer's code is too small to read (under six pixels): it's drawn in miniature, a bar a line.
/// Many files fit the stage only at such zooms, and a bar costs next to nothing where a line of text doesn't.
const MIN_CODE: f32 = 0.5;
/// The most the text of a viewer is magnified.
const MAX_TEXT: f32 = 1.1;
/// How long the camera takes to glide somewhere, in seconds: the web app's --dur.
const GLIDE: f32 = 0.32;
/// Past this many ties between pages, the faint lines are one per pair of files.
const BG_CAP: usize = 300;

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

/// The steps the zoom moves in under `MAX_TEXT`, to a doubling: about 2% each.
const STEPS: f32 = 32.;

/// The size code is drawn at for a zoom: a step at or under the zoom's own, and no larger than `MAX_TEXT` allows.
/// Text at a size it wasn't at last frame is shaped again line by line, and at a size it has never been at its
/// letters are drawn from nothing: with a few sizes, each is paid for once.
fn text_step(zoom: f32) -> f32 {
    2f32.powf(((zoom.min(MAX_TEXT).max(0.01).log2() * STEPS) + 0.001).floor() / STEPS)
}

/// The zoom the camera is sent to for one asked for: the step under it, so text and frame are the same size and
/// what was to fit still fits. Past `MAX_TEXT` the text doesn't grow, and any zoom will do.
fn rest(zoom: f32) -> f32 {
    if zoom >= MAX_TEXT { zoom } else { text_step(zoom) }
}

/// The step nearest a zoom a pinch has reached: the frame and its text move together, a step at a time, where
/// text in steps under a frame moving freely jumped about inside it.
fn nearest_step(zoom: f32) -> f32 {
    if zoom >= MAX_TEXT { zoom } else { 2f32.powf((zoom.max(0.01).log2() * STEPS).round() / STEPS).min(MAX_TEXT) }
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
    /// Its column in the layout: where it stays for ↑ ↓ and ← →, wherever you drag it.
    col: usize,
    x: f32,
    y: f32,
    /// Where it was laid out, or put by a drag: a viewer above that grows pushes it down from here, and it comes
    /// back when that one shrinks.
    y0: f32,
    w: f32,
    h: f32,
    /// How tall all its code is, by the same estimate: `h` is no more than a stage shows.
    full: f32,
}

/// A way a key frames the file you're in: across the whole stage, or as wide as it goes with its top at the top.
#[derive(Clone, Copy, PartialEq)]
enum Framing {
    Fill,
    Fit,
}

/// A fill or fit in place: which, the camera before it and the file that was on, and the file it frames now.
struct Kept {
    how: Framing,
    before: Camera,
    from: String,
    on: String,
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
    /// Ties between files (from, to): what lays them out.
    links: Vec<(usize, usize)>,
    /// Ties between pages (from, to, label), each once: what the edges are drawn for.
    pairs: Rc<Vec<(String, String, Option<String>)>>,
    /// Each tie's hover text, by its place in `pairs`: both ends' titles and how they relate.
    tips: Rc<Vec<SharedString>>,
    /// Each page's file, and its place among the file's pages.
    at: Rc<HashMap<String, (usize, usize)>>,
    /// Reading the focus from a scroll of the file you're in, a moment after the scroll stops.
    reading: Option<Task<()>>,
    /// Where the file you're in had scrolled to last frame: its path, the zoom, and its headings' places down its
    /// body. A change the canvas didn't make is you scrolling.
    scrolled: Option<(String, f32, Vec<(usize, i32)>)>,
    /// Till when a change in scroll is the canvas's own doing: it just scrolled a viewer to a page.
    quiet: Option<std::time::Instant>,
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
    /// The zoom a pinch has asked for, which the camera's is the nearest step to; and the camera's zoom when it
    /// was last asked, to tell when something else has moved the camera since.
    zoom_want: (f32, f32),
    /// The text size each file was last drawn at, for the frames log's count of the frames that changed it.
    rems: HashMap<usize, f32>,
    /// You're in a file: clicking into one, or stepping, engages; the background disengages.
    engaged: bool,
    /// A drag of the background: where it started, and the camera then.
    drag: Option<(Point<Pixels>, Camera)>,
    /// A fill or fit still in place, and what to go back to.
    before_fit: Option<Kept>,
    /// The camera when you left the canvas for a page's details, to come back to; and the level last seen.
    before_page: Option<Camera>,
    last_level: u8,
    /// A fill or fit asked for from the details: done once the canvas is back.
    then: Option<Framing>,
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
    /// A viewer held by its header: which, where the pointer went down, where the viewer was, and whether it has
    /// moved yet (a press that never does is a click on the header).
    moving: Option<(usize, Point<Pixels>, (f32, f32), bool)>,
    /// The section each viewer was last scrolled to, by its file: where its body starts, for anchoring edges.
    revealed: HashMap<String, String>,
    /// The faint lines last painted, in the window, with what they stand for: what the pointer is tested against.
    painted: Rc<RefCell<Vec<([Point<Pixels>; 4], f32, Tip)>>>,
    /// The hover text of the faint line under the pointer, and where the pointer is on the stage.
    edge_tip: Option<(f32, f32, SharedString)>,
    /// The tallest a viewer is: what a stage shows at the zoom that fits its width.
    cap: f32,
    /// Each file's viewer as tall as it was last drawn, and all its code: kept for when the files are laid out again.
    measured: HashMap<String, (f32, f32)>,
    /// The viewers whose code was drawn last frame: those that can be measured.
    drawn_last: HashSet<usize>,
    /// The settings a viewer's height goes with: text size, reading font, word spacing, layout.
    look: String,
    /// Each pane's asks to bring what you're writing on stage.
    stagers: HashMap<String, Subscription>,
    _subscription: Subscription,
}

impl DiffCanvas {
    pub fn new(review: Entity<Review>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| {
            match change {
                Changed::Graph => this.build(cx),
                Changed::Settings => {
                    // Split viewers are wider, and text of another size, font or spacing is another height: the
                    // files are measured and laid out again.
                    let look = Self::look(review.read(cx));
                    if look != this.look {
                        this.look = look;
                        this.measured.clear();
                        this.build(cx);
                    }
                }
                Changed::Focus => {
                    this.engaged = true;
                    // Reading on in a file moves the focus, not the camera.
                    if !review.read(cx).from_code {
                        this.track(cx);
                    }
                    this.follow(cx);
                }
                Changed::Level => {
                    let level = review.read(cx).level;
                    if level == 0 {
                        this.engaged = false;
                    }
                    let was = std::mem::replace(&mut this.last_level, level);
                    match (was, level, this.before_page) {
                        // Into a page's details: the canvas is kept as you left it.
                        (0 | 1, 2, _) => this.before_page = Some(this.aim()),
                        // Back from them: as you left it, unless the file you're on now isn't in sight.
                        (2, 1, Some(camera)) if this.framed => {
                            this.before_page = None;
                            this.glide = None;
                            this.camera = camera;
                            if !this.in_sight(cx) {
                                this.framed = false;
                            }
                        }
                        _ => {
                            this.before_page = None;
                            this.framed = false;
                        }
                    }
                    if level < 2 {
                        if let Some(how) = this.then.take() {
                            this.framed = true;
                            this.reframe(how, true, cx);
                        }
                    }
                }
                _ => {}
            }
            cx.notify();
        });
        let last_level = review.read(cx).level;
        let mut canvas = Self {
            review,
            files: Vec::new(),
            links: Vec::new(),
            pairs: Default::default(),
            tips: Default::default(),
            at: Default::default(),
            reading: None,
            scrolled: None,
            quiet: None,
            headings: Vec::new(),
            panes: HashMap::new(),
            camera: Camera { tx: 0., ty: 0., s: 1. },
            stage: None,
            built_for: size(px(1440.), px(900.)),
            framed: false,
            zoom_want: (1., 0.),
            rems: HashMap::new(),
            engaged: false,
            drag: None,
            before_fit: None,
            before_page: None,
            last_level,
            then: None,
            moves: 0,
            glide: None,
            fresh: 0,
            waiting: false,
            placed: HashMap::new(),
            moving: None,
            revealed: HashMap::new(),
            painted: Default::default(),
            edge_tip: None,
            cap: 0.,
            measured: HashMap::new(),
            drawn_last: HashSet::new(),
            look: String::new(),
            stagers: HashMap::new(),
            _subscription: subscription,
        };
        canvas.look = Self::look(canvas.review.read(cx));
        canvas.build(cx);
        canvas
    }

    fn look(review: &Review) -> String {
        ["size", "font", "spacing", "diffLayout"].map(|key| review.setting(key, "")).join(" ")
    }

    fn width(review: &Review) -> f32 {
        if review.setting("diffLayout", "split") == "split" { 1280. } else { 840. }
    }

    /// The zoom at which a viewer spans the stage, less its padding.
    fn fit_scale(&self, w: f32) -> f32 {
        ((f32::from(self.built_for.width) - 2. * FRAME_PAD) / w).max(0.3)
    }

    /// Reads the files and their ties from the walk, and places them.
    /// Ties between pages (from, to, label), across cores, each once.
    pub fn pairs(&self) -> Rc<Vec<(String, String, Option<String>)>> {
        self.pairs.clone()
    }

    /// The hover text of the faint line under the pointer, if the pointer is on one and not over a viewer.
    fn edge_tip_at(&self, at: Point<Pixels>) -> Option<SharedString> {
        let stage = self.stage?;
        let (sx, sy) = (f32::from(at.x - stage.origin.x), f32::from(at.y - stage.origin.y));
        let over_file = (0..self.files.len()).any(|f| {
            let (x, y, w, h) = self.on_stage(f);
            sx >= x && sx <= x + w && sy >= y && sy <= y + h
        });
        if over_file {
            return None;
        }
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        // The curve as 24 straight stretches; on it means within a few pixels of one.
        let near = |pts: &[Point<Pixels>; 4], reach: f32| {
            let [p0, p1, p2, p3] = pts.map(|p| (f32::from(p.x), f32::from(p.y)));
            let at = |t: f32| {
                let u = 1. - t;
                let (a, b, c, d) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
                (a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1)
            };
            let mut last = p0;
            (1..=24).any(|i| {
                let next = at(i as f32 / 24.);
                let (dx, dy) = (next.0 - last.0, next.1 - last.1);
                let t = (((x - last.0) * dx + (y - last.1) * dy) / (dx * dx + dy * dy).max(0.001)).clamp(0., 1.);
                let (cx_, cy) = (last.0 + t * dx, last.1 + t * dy);
                last = next;
                (x - cx_).powi(2) + (y - cy).powi(2) <= reach * reach
            })
        };
        let tip = self.painted.borrow().iter().rev().find(|(pts, w, _)| near(pts, w / 2. + 4.)).map(|(_, _, tip)| *tip)?;
        let name = |f: usize| self.files.get(f).map_or("", |file| file.path.rsplit('/').next().unwrap_or(""));
        let many = |n: usize| format!("{n} relationship{}", if n == 1 { "" } else { "s" });
        Some(match tip {
            Tip::Pair(k) => self.tips.get(k)?.clone(),
            Tip::Between(n, a, b) => format!("{} between {} and {}", many(n), name(a), name(b)).into(),
            Tip::Pinned(n, ends) => {
                let place = ends.iter().filter(|(_, pin)| *pin != 0).map(|(f, pin)| format!("{} in {}", if *pin < 0 { "↑" } else { "↓" }, name(*f))).collect::<Vec<_>>().join(", ");
                format!("{} scrolled {place}", many(n)).into()
            }
        })
    }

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
                files.push(FileBox { path, band: placed.pl.band, changed: false, core: false, sections: Vec::new(), added: 0, removed: 0, tops: Vec::new(), mini: Default::default(), col: 0, x: 0., y: 0., y0: 0., w, h: 0., full: 0. });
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
        let split = review.setting("diffLayout", "split") == "split";
        // A line of code is 1.6 times the code's font, which the text size setting sets; a section's heading and
        // its reason, the hunk's heading, go with the text.
        let (line_h, text_k) = (1.6 * f32::from(cx.theme().mono_font_size), f32::from(cx.theme().font_size) / 15.);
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
                rows += 84. * text_k;
                match review.node_of(pid) {
                    Some(GNode::Context { snippet, .. }) => {
                        for line in &snippet.lines {
                            bar(rows, line, 0);
                            rows += line_h;
                        }
                    }
                    _ => {
                        for hunk in review.hunks_of(pid) {
                            rows += 24. * text_k;
                            // Side by side, lines taken out and the lines put in for them share rows: a run of
                            // each is as tall as the longer, where inline it's as tall as both.
                            let (mut out, mut put) = (0u32, 0u32);
                            for line in &hunk.lines {
                                let kind = match line.t.as_str() {
                                    "+" => 1,
                                    "-" => 2,
                                    _ => 0,
                                };
                                let shares = split && kind == 1 && put < out;
                                match kind {
                                    1 => put += 1,
                                    2 if put > 0 => (out, put) = (1, 0),
                                    2 => out += 1,
                                    _ => (out, put) = (0, 0),
                                }
                                if shares {
                                    continue;
                                }
                                bar(rows, &line.s, kind);
                                rows += line_h;
                            }
                        }
                    }
                }
            }
            file.mini = std::rc::Rc::new(mini);
            file.h = HEAD + rows.min(cap);
            file.full = HEAD + rows;
            // As tall as it was last drawn, once it has been: its comments and notes and all.
            if let Some(&(h, full)) = self.measured.get(&file.path) {
                (file.h, file.full) = (h.min(HEAD + cap), full);
            }
        }
        // Ties between files: every edge whose ends are sections of two different files.
        let section = |pid: &str| review.get(pid).and_then(|p| first.get(p.pl.node.as_str())).map(|c| c.to_string());
        let canon = |pid: &str| section(pid).and_then(|c| section_file.get(&c).copied());
        let mut links: Vec<(usize, usize)> = Vec::new();
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        for edge in &review.graph.edges {
            if let (Some(a), Some(b)) = (canon(&edge.from), canon(&edge.to)) {
                if a != b && seen.insert((a, b)) {
                    links.push((a, b));
                }
            }
        }
        // … and between pages, a file's own included: each once, by its first edge's label.
        let mut pairs: Vec<(String, String, Option<String>)> = Vec::new();
        let mut tied: HashSet<(String, String)> = HashSet::new();
        for edge in &review.graph.edges {
            if let (Some(a), Some(b)) = (section(&edge.from), section(&edge.to)) {
                if a != b && section_file.contains_key(&a) && section_file.contains_key(&b) && tied.insert((a.clone(), b.clone())) {
                    pairs.push((a, b, edge.label.clone().filter(|l| !l.is_empty())));
                }
            }
        }
        // Hover names both ends and how they relate, as the web app's faint lines do.
        let title = |pid: &str| review.get(pid).map_or("", |p| p.pl.title.as_str());
        let tips: Vec<SharedString> = pairs.iter().map(|(a, b, label)| format!("{} → {}{}", title(a), title(b), label.as_ref().map_or(String::new(), |l| format!(" · {}", l.replace('`', "")))).into()).collect();
        let at: HashMap<String, (usize, usize)> = files.iter().enumerate().flat_map(|(f, file)| file.sections.iter().enumerate().map(move |(i, pid)| (pid.clone(), (f, i)))).collect();
        // Preferred order: by band, then by the walk.
        let mut by: Vec<usize> = (0..files.len()).collect();
        by.sort_by_key(|&f| (BANDS.iter().position(|b| *b == files[f].band).unwrap_or(2), f));
        let rank_of: HashMap<usize, usize> = by.iter().enumerate().map(|(i, &f)| (f, i)).collect();
        let heights: Vec<f32> = by.iter().map(|&f| files[f].h).collect();
        let edges: Vec<(usize, usize)> = links.iter().map(|(a, b)| (rank_of[a], rank_of[b])).collect();
        let placed = layered(by.len(), &edges, &heights, GY, GY * 2. + TOP);
        for (i, &f) in by.iter().enumerate() {
            files[f].col = placed.rank[i];
            files[f].x = placed.rank[i] as f32 * (w + GX);
            files[f].y = placed.y[i] + TOP;
            // Where you dragged it wins over where the layout would put it.
            if let Some((x, y)) = self.placed.get(&files[f].path) {
                (files[f].x, files[f].y) = (*x, *y);
            }
            files[f].y0 = files[f].y;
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
        self.stagers.retain(|path, _| paths.contains(path.as_str()));
        self.cap = cap;
        let pages: Vec<(String, Vec<String>)> = files.iter().map(|f| (f.path.clone(), f.sections.clone())).collect();
        self.files = files;
        self.links = links;
        self.pairs = Rc::new(pairs);
        self.tips = Rc::new(tips);
        self.at = Rc::new(at);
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
        // Wherever it's sent, it rests on a step, about the middle of the stage.
        let to = self.rested(to, None);
        if !glide || !crate::ui::moves(&self.review.read(cx).setting("motion", "system")) || from == to {
            self.camera = to;
            self.glide = None;
        } else {
            self.glide = Some((from, to, std::time::Instant::now()));
        }
        cx.notify();
    }

    /// A camera at the zoom it would rest at, the point `about` (or the middle of the stage) kept where it is.
    fn rested(&self, camera: Camera, about: Option<(f32, f32)>) -> Camera {
        let s = rest(camera.s);
        if s == camera.s {
            return camera;
        }
        let (sw, sh) = self.stage_size();
        let ((x, y), k) = (about.unwrap_or((sw / 2., sh / 2.)), s / camera.s);
        Camera { s, tx: x - (x - camera.tx) * k, ty: y - (y - camera.ty) * k }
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
        // Still filled: the file you moved to fills the stage the same way.
        if self.before_fit.as_ref().is_some_and(|k| k.how == Framing::Fill) {
            let (to, path) = (self.framed_as(Framing::Fill, f), self.files[f].path.clone());
            if let Some(kept) = &mut self.before_fit {
                kept.on = path;
            }
            return self.go(to, true, cx);
        }
        let (sw, sh) = self.stage_size();
        let (file, c) = (&self.files[f], self.aim());
        let (x, y, w, h) = (file.x * c.s + c.tx, file.y * c.s + c.ty, file.w * c.s, file.h * c.s);
        // At the overview a file wholly in sight stays where it is; at a core the camera centres the one you're on.
        if self.review.read(cx).level == 0 && x >= 0. && y >= 0. && x + w <= sw && y + h <= sh {
            return;
        }
        let ty = if h <= sh - 2. * FRAME_PAD { (sh - h) / 2. - file.y * c.s } else { FRAME_PAD - file.y * c.s };
        self.go(Camera { s: c.s, tx: (sw - w) / 2. - file.x * c.s, ty }, true, cx);
    }

    /// Scrolls the focus's viewer to it, and every viewer an edge reaches to the section it reaches.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let review = self.review.read(cx);
        let focus = review.focus.clone();
        let (up, down) = review.neighbours(&focus);
        let mut reveal: Vec<String> = if review.from_code { Vec::new() } else { vec![focus] };
        reveal.extend(up.iter().map(|e| review.canonical(&e.from)));
        reveal.extend(down.iter().map(|e| review.canonical(&e.to)));
        let review_focus = review.focus.clone();
        let focus_at = self.at.get(&review.focus).map(|a| a.0);
        for pid in reveal {
            let Some(&(f, i)) = self.at.get(&pid) else { continue };
            let Some(pane) = self.panes.get(&self.files[f].path).cloned() else {
                self.revealed.insert(self.files[f].path.clone(), pid.clone());
                continue;
            };
            // The page you've read before opens where you left it.
            if pid == review_focus {
                if pane.update(cx, |pane, cx| pane.come_back(&pid, cx)) {
                    self.revealed.insert(self.files[f].path.clone(), pid.clone());
                    self.quiet = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
                    continue;
                }
            } else if Some(f) == focus_at {
                // The viewer you're reading is yours: a neighbour in the same file doesn't scroll it away.
                continue;
            }
            // A page already in sight stays where it is: another file's, or one new to you.
            {
                let mut drawn = pane.read(cx).drawn.borrow_mut();
                let (top, bottom) = (f32::from(drawn.body.top()), f32::from(drawn.body.bottom()));
                if drawn.spans(self.files[f].sections.len()).get(i).is_some_and(|(start, end)| *start < bottom - 28. && *end > top + 28.) {
                    continue;
                }
            }
            self.revealed.insert(self.files[f].path.clone(), pid.clone());
            self.quiet = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
            pane.update(cx, |pane, cx| pane.reveal(&pid, cx));
        }
    }

    /// Zooms by `k` about a point of the stage, which stays where it is.
    fn zoom_at(&mut self, k: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.edge_tip = None;
        let Some(stage) = self.stage else { return };
        let (px_, py) = (f32::from(at.x - stage.origin.x), f32::from(at.y - stage.origin.y));
        let max = self.files.first().map_or(1., |f| self.fit_scale(f.w)).max(self.camera.s);
        // What's asked for adds up between steps: a slow pinch still gets there.
        let (want, was) = self.zoom_want;
        let want = (if was == self.camera.s { want } else { self.camera.s } * k).clamp(0.15, max);
        let s = nearest_step(want).clamp(0.15, max);
        self.zoom_want = (want, s);
        if s == self.camera.s {
            return;
        }
        let k = s / self.camera.s;
        self.glide = None;
        self.camera = Camera { s, tx: px_ - (px_ - self.camera.tx) * k, ty: py - (py - self.camera.ty) * k };
        self.before_fit = None;
        cx.notify();
    }

    /// The viewer of the file you're in, once it has been drawn.
    /// The file you're in's viewer, if it's drawn with its code: zoomed far out, viewers are drawn in miniature.
    pub fn shown_pane(&self, cx: &App) -> Option<Entity<CodePane>> {
        self.active_pane(cx).filter(|_| self.camera.s >= MIN_CODE)
    }

    pub fn active_pane(&self, cx: &App) -> Option<Entity<CodePane>> {
        self.active(cx).and_then(|f| self.panes.get(&self.files[f].path)).cloned()
    }

    /// The arrows: to a file that leads into this one (left) or that it leads into (right), or the file above or
    /// below in its column. Columns are the layout's: a file you dragged elsewhere stays in its own. Answers
    /// whether there was one.
    pub fn move_file(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) -> bool {
        let Some(a) = self.active(cx) else { return false };
        let here = &self.files[a];
        // How far, where the viewers are now: across counts four times down.
        let far = |f: usize| (self.files[f].x - here.x).abs() * 4. + (self.files[f].y - here.y).abs();
        let nearest = |list: &mut dyn Iterator<Item = usize>| list.min_by(|&p, &q| far(p).total_cmp(&far(q)));
        let target = if dx != 0 {
            // The nearest tied file that way; with none, the nearest file in the next column over.
            let ends = self.links.iter().filter_map(|(x, y)| if dx < 0 && *y == a { Some(*x) } else if dx > 0 && *x == a { Some(*y) } else { None });
            let next = here.col.checked_add_signed(dx as isize);
            nearest(&mut { ends }).or_else(|| nearest(&mut (0..self.files.len()).filter(|&f| Some(self.files[f].col) == next)))
        } else {
            // Above or below in its column, as the viewers are now, after any dragging.
            let mut col: Vec<usize> = (0..self.files.len()).filter(|&f| self.files[f].col == here.col).collect();
            col.sort_by(|&p, &q| self.files[p].y.total_cmp(&self.files[q].y));
            col.iter().position(|&f| f == a).and_then(|i| i.checked_add_signed(dy as isize)).and_then(|i| col.get(i).copied())
        };
        let Some(f) = target else { return false };
        let review = self.review.read(cx);
        let pid = self.files[f].sections.iter().find(|pid| !review.is_reviewed(pid)).or(self.files[f].sections.first()).cloned();
        if let Some(pid) = pid {
            // At the level you're at: the overview stays the overview.
            self.review.update(cx, |r, cx| r.set_focus(&pid, None, cx));
        }
        true
    }

    /// Fill: the file you're on across the whole stage, flush with its top-left. Again, back to where you were.
    pub fn fill(&mut self, cx: &mut Context<Self>) {
        self.frame_as(Framing::Fill, cx)
    }

    /// Fit: the file you're on as wide as it goes, its top at the top. Again, back to where the camera was.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.frame_as(Framing::Fit, cx)
    }

    /// Fits the file you're on, whatever came before: a double click on it in the file tree.
    pub fn fit_now(&mut self, cx: &mut Context<Self>) {
        self.reframe(Framing::Fit, true, cx)
    }

    /// Leaves a fill, if the file you're on fills the stage; answers whether it did.
    pub fn leave_fill(&mut self, cx: &mut Context<Self>) -> bool {
        let filled = self.review.read(cx).level < 2 && self.before_fit.as_ref().is_some_and(|k| k.how == Framing::Fill);
        if filled {
            self.reframe(Framing::Fill, false, cx);
        }
        filled
    }

    /// A fill or fit, by its key. From a page's details it goes back to the canvas first, and frames it there.
    fn frame_as(&mut self, how: Framing, cx: &mut Context<Self>) {
        if self.review.read(cx).level == 2 {
            self.then = Some(how);
            return self.review.update(cx, |r, cx| r.set_level(1, cx));
        }
        self.reframe(how, false, cx)
    }

    /// Where the camera is, or is gliding to.
    fn aim(&self) -> Camera {
        self.glide.map_or(self.camera, |(_, to, _)| to)
    }

    /// Whether the middle of the file you're on is on the stage.
    fn in_sight(&self, cx: &App) -> bool {
        let Some(f) = self.active(cx) else { return false };
        let ((sw, sh), file, c) = (self.stage_size(), &self.files[f], self.camera);
        let (x, y) = ((file.x + file.w / 2.) * c.s + c.tx, (file.y + file.h.min(400.) / 2.) * c.s + c.ty);
        x > 0. && x < sw && y > 0. && y < sh
    }

    /// The camera that frames a file one way.
    fn framed_as(&self, how: Framing, f: usize) -> Camera {
        let ((sw, _), file) = (self.stage_size(), &self.files[f]);
        match how {
            Framing::Fill => {
                let s = sw / file.w;
                Camera { s, tx: -file.x * s, ty: -file.y * s }
            }
            // Inside the stage less its margin on every side: a file shorter than that sits in the middle.
            Framing::Fit => {
                let sh = self.stage_size().1;
                let s = (sw - 2. * FIT_PAD) / file.w;
                let ty = if file.h * s <= sh - 2. * FIT_PAD { (sh - file.h * s) / 2. - file.y * s } else { FIT_PAD - file.y * s };
                Camera { s, tx: FIT_PAD - file.x * s, ty }
            }
        }
    }

    /// Frames the file you're on one way, or, asked the same way while that still holds, goes back to where the
    /// camera was before either: each key undoes itself, and one pressed after the other frames its own way.
    /// Having moved to another file since, back is the zoom you had, on the file you're on now. `force` only frames.
    fn reframe(&mut self, how: Framing, force: bool, cx: &mut Context<Self>) {
        let Some(f) = self.active(cx) else { return };
        let (path, now) = (self.files[f].path.clone(), self.aim());
        match self.before_fit.take() {
            Some(kept) if kept.how == how && kept.on == path && !force => {
                if kept.from == path {
                    return self.go(kept.before, true, cx);
                }
                let ((sw, sh), file, s) = (self.stage_size(), &self.files[f], rest(kept.before.s));
                let ty = if file.h * s <= sh - 2. * FRAME_PAD { (sh - file.h * s) / 2. - file.y * s } else { FRAME_PAD - file.y * s };
                self.go(Camera { s, tx: (sw - file.w * s) / 2. - file.x * s, ty }, true, cx);
            }
            kept => {
                // A fit left behind on another file is over: this one starts from where the camera is.
                let (before, from) = kept.filter(|k| k.on == path || k.how == Framing::Fill).map_or((now, path.clone()), |k| (k.before, k.from));
                self.before_fit = Some(Kept { how, before, from, on: path });
                self.engaged = true;
                self.go(self.framed_as(how, f), true, cx);
            }
        }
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

    /// Where a file's viewer is on the stage: left, top, width, height.
    fn on_stage(&self, f: usize) -> (f32, f32, f32, f32) {
        let (file, c) = (&self.files[f], self.camera);
        // Past the zoom its text stops growing at, a viewer grows to show more of its file, and no further than
        // all of it: a short file isn't left with blank space under its code.
        let h = if c.s > MAX_TEXT { (file.h * c.s).min((file.full * text_step(c.s)).max(file.h * MAX_TEXT)) } else { file.h * c.s };
        // Filled, the viewer takes the whole stage however long the file, as the web pins it; fitted, the stage less
        // its margin, or less if the file is shorter. Either way its code scrolls inside. Kept in the canvas's units,
        // so it grows and shrinks with the camera as it glides.
        let h = match &self.before_fit {
            Some(kept) if kept.on == file.path => {
                let (sh, pad) = (self.stage_size().1, if kept.how == Framing::Fit { FIT_PAD } else { 0. });
                let room = (sh - 2. * pad) / self.framed_as(kept.how, f).s * c.s;
                if kept.how == Framing::Fit { h.min(room) } else { room }
            }
            _ => h,
        };
        (file.x * c.s + c.tx, file.y * c.s + c.ty, file.w * c.s, h)
    }

    /// A viewer's code pane, made now if it hasn't been yet.
    fn pane_of(&mut self, f: usize, cx: &mut Context<Self>) -> Entity<CodePane> {
        let path = self.files[f].path.clone();
        if let Some(pane) = self.panes.get(&path) {
            return pane.clone();
        }
        let (sections, review) = (self.files[f].sections.clone(), self.review.clone());
        // A page asked for before its viewer had code: it opens there.
        let wanted = self.revealed.get(&path).cloned();
        let pane = cx.new(|cx| CodePane::new(review, sections, cx).in_file());
        self.stagers.insert(path.clone(), cx.subscribe(&pane, |_, _, _: &super::code::OnStage, cx| cx.notify()));
        self.panes.insert(path, pane.clone());
        if let Some(pid) = wanted {
            self.quiet = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
            pane.update(cx, |pane, cx| pane.reveal(&pid, cx));
        }
        pane
    }

    /// A click on a viewer's header: you're in that file now, on the section showing there (a third of the way down
    /// its code), which stays where it is.
    fn read_file(&mut self, f: usize, cx: &mut Context<Self>) {
        self.engaged = true;
        if Some(f) != self.active(cx) {
            let file = &self.files[f];
            let reading = self.panes.get(&file.path).and_then(|pane| pane.read(cx).drawn.borrow_mut().reading(file.sections.len())).and_then(|i| file.sections.get(i));
            if let Some(pid) = reading.or(self.revealed.get(&file.path)).or(file.sections.first()).cloned() {
                self.review.update(cx, |r, cx| r.focus_from_code(&pid, cx));
            }
        }
        cx.notify();
    }

    /// The viewers drawn last frame whose height isn't that of what they show (their code, its comments, the box
    /// you're writing in), with the height they should be and how tall all of it is: no taller than a stage shows,
    /// and, while some of it is still to be drawn, no shorter than they are. As the web app measures its viewers.
    fn measure(&self, cx: &App) -> Vec<(usize, f32, f32)> {
        let mut out = Vec::new();
        for &f in &self.drawn_last {
            let file = &self.files[f];
            let Some(pane) = self.panes.get(&file.path) else { continue };
            let k = f32::from(pane.read(cx).drawn.borrow().rem()) / 16.;
            let Some((height, all)) = pane.read(cx).content_height(cx).filter(|_| k > 0.) else { continue };
            // Its header and code scale with the zoom; its border, a pixel above and below, doesn't.
            let content = HEAD + (f32::from(height) + 2.) / k;
            let (h, full) = if all { (content.min(HEAD + self.cap), content) } else { (content.min(HEAD + self.cap).max(file.h), file.full.max(content)) };
            if (h - file.h).abs() > 0.5 || (full - file.full).abs() > 0.5 {
                out.push((f, h, full));
            }
        }
        out
    }

    /// Each viewer measured takes its height; one that grows moves only the viewers right below it in its column,
    /// and as far as they must, and they go back when it shrinks. Answers whether any changed.
    fn remeasure(&mut self, cx: &App) -> bool {
        let changed = self.measure(cx);
        for &(f, h, full) in &changed {
            let file = &mut self.files[f];
            (file.h, file.full) = (h, full);
            self.measured.insert(file.path.clone(), (h, full));
        }
        if changed.is_empty() {
            return false;
        }
        let mut columns: HashMap<i64, Vec<usize>> = HashMap::new();
        for (f, file) in self.files.iter().enumerate() {
            columns.entry(file.x.round() as i64).or_default().push(f);
        }
        for (_, mut column) in columns {
            column.sort_by(|a, b| self.files[*a].y0.total_cmp(&self.files[*b].y0));
            let mut floor = f32::MIN;
            for f in column {
                let file = &mut self.files[f];
                file.y = file.y0.max(floor);
                floor = file.y + file.h + GY;
            }
        }
        true
    }

    /// What you're writing stays on the stage: the camera moves for it as little as it can, 12 px in from the stage's
    /// edges, and if the box doesn't fit, its top stays in sight. Not in a page's details, not while a file fills
    /// the stage, and not while the camera is on its way: the box isn't where it's going yet. Answers whether an ask
    /// is still waiting.
    fn keep_on_stage(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(stage) = self.stage else { return false };
        let asked: Vec<Entity<CodePane>> = self.panes.values().filter(|pane| pane.read(cx).stage_me.get() > 0).cloned().collect();
        if asked.is_empty() {
            return false;
        }
        if self.review.read(cx).level == 2 || self.before_fit.as_ref().is_some_and(|k| k.how == Framing::Fill) {
            for pane in asked {
                pane.read(cx).stage_me.set(0);
            }
            return false;
        }
        if self.glide.is_some() {
            return true;
        }
        let along = |lo: Pixels, hi: Pixels, min: Pixels, max: Pixels| {
            let (lo, hi, min, max, pad) = (f32::from(lo), f32::from(hi), f32::from(min), f32::from(max), 12.);
            if lo < min + pad {
                lo - min - pad
            } else if hi > max - pad {
                (hi - max + pad).min(lo - min - pad)
            } else {
                0.
            }
        };
        for pane in asked {
            let pane = pane.read(cx);
            pane.stage_me.set(pane.stage_me.get() - 1);
            let Some(at) = *pane.box_at.borrow() else { continue };
            let (dx, dy) = (along(at.left(), at.right(), stage.left(), stage.right()), along(at.top(), at.bottom(), stage.top(), stage.bottom()));
            if dx != 0. || dy != 0. {
                self.camera.tx -= dx;
                self.camera.ty -= dy;
                self.before_fit = None;
            }
        }
        cx.notify();
        true
    }

    /// The pointer moved with a viewer or the stage held: the one held follows it, once it has moved a little.
    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some((f, start, (x, y), moved)) = self.moving {
            if event.pressed_button != Some(MouseButton::Left) {
                self.moving = None;
                return;
            }
            let (dx, dy) = (f32::from(event.position.x - start.x), f32::from(event.position.y - start.y));
            if moved || dx.abs() > 4. || dy.abs() > 4. {
                self.moving = Some((f, start, (x, y), true));
                let s = self.camera.s;
                (self.files[f].x, self.files[f].y) = (x + dx / s, y + dy / s);
                self.files[f].y0 = self.files[f].y;
                self.placed.insert(self.files[f].path.clone(), (self.files[f].x, self.files[f].y));
                cx.notify();
            }
            return;
        }
        let Some((start, camera)) = self.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        self.camera = Camera { tx: camera.tx + f32::from(event.position.x - start.x), ty: camera.ty + f32::from(event.position.y - start.y), ..camera };
        self.before_fit = None;
        cx.notify();
    }

    /// The pointer let go: a viewer or the stage held is put down. A press on a header that never moved is a click
    /// on it, and one on the background leaves the file you were in.
    fn pointer_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if let Some((f, _, _, moved)) = self.moving.take() {
            if !moved {
                self.read_file(f, cx);
            }
            return cx.notify();
        }
        if let Some((start, _)) = self.drag.take() {
            if f32::from((event.position.x - start.x).abs()) < 4. && f32::from((event.position.y - start.y).abs()) < 4. {
                self.engaged = false;
            }
            cx.notify();
        }
    }

    fn viewer(&mut self, f: usize, active: bool, related: bool, cx: &mut Context<Self>) -> AnyElement {
        let (x, y, w, h) = self.on_stage(f);
        let s = self.camera.s;
        let with_code = s >= MIN_CODE;
        // The file you're in is drawn at once; of the others, two new ones a frame, the rest in miniature till then.
        let pane = match self.panes.get(&self.files[f].path) {
            // Too small to read, it's drawn in miniature; but what you're writing in it is drawn, small as it is.
            Some(pane) if !with_code => pane.read(cx).writing().then(|| pane.clone()),
            _ if !with_code => None,
            Some(pane) => Some(pane.clone()),
            None if !active && self.fresh >= 2 => {
                self.waiting = true;
                None
            }
            None => {
                self.fresh += 1;
                Some(self.pane_of(f, cx))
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
        let talk = review.talk_on(&file.path);
        // A press on a header's button is the button's: it doesn't take hold of the viewer, or read the file.
        let own = |button: Button| div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(button);
        let quiet = pane.as_ref().is_some_and(|pane| pane.read(cx).is_quiet());
        let split = pane.as_ref().map_or(review.setting("diffLayout", "split") == "split", |pane| pane.read(cx).is_split(cx));
        let header = h_flex()
            .id(("handle", f))
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.moving = Some((f, event.position, (this.files[f].x, this.files[f].y), false));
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
            .child(h_flex().flex_1().min_w_0().child(div().truncate().child(dir)).child(div().flex_none().font_weight(FontWeight::BOLD).child(name)).children(review.moved_from(&file.path).map(|old| super::code::moved(old, r(8.), l.faint))))
            .child(div().flex_none().px(r(5.)).rounded(px(2.)).border_1().border_color(if file.band == Band::Core { l.text } else { l.line }).text_size(r(10.)).text_color(if file.band == Band::Core { l.text } else { l.muted }).child(file.band.label().to_uppercase()))
            .child(if file.changed { h_flex().flex_none().gap(r(5.)).child(div().text_color(l.ok).child(format!("+{}", file.added))).child(div().text_color(l.risk).child(format!("−{}", file.removed))).into_any_element() } else { div().flex_none().text_color(l.muted).child("untouched").into_any_element() })
            .child(div().id(("viewed", f)).font_family(l.sans.clone()).child(crate::ui::check("Mark viewed", read, &l)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(move |_, _, cx| mark_review.update(cx, |r, cx| r.mark_file(&mark_path, cx))))
            // The buttons work at any zoom, and before the code is drawn: the viewer's pane is made when one asks.
            .when(talk > 0, |row| {
                row.child(own(Button::new(("talk", f)).xsmall().ghost().label(format!("◂ {talk}")).when(quiet, |b| b.opacity(0.5)).tooltip(if quiet { "Show the comments in this file" } else { "Collapse the comments in this file" }).on_click(cx.listener(move |this, _, _, cx| {
                    let pane = this.pane_of(f, cx);
                    pane.update(cx, |pane, cx| pane.toggle_comments(cx));
                }))))
            })
            .child(own(Button::new(("layout", f)).xsmall().ghost().label(if split { "▤" } else { "◫" }).tooltip(super::keys::layout_tip(split, cx)).on_click(cx.listener(move |this, _, _, cx| {
                let pane = this.pane_of(f, cx);
                pane.update(cx, |pane, cx| pane.toggle_layout(cx));
            }))))
            .child(own(Button::new(("note", f)).xsmall().ghost().label("✎").tooltip("Private note on this file · only you see it").on_click(cx.listener(move |this, _, window, cx| {
                // Writing in a file is being in it: the file you're reading now, its code shown whatever else is.
                this.read_file(f, cx);
                let pane = this.pane_of(f, cx);
                pane.update(cx, |pane, cx| pane.note_on_file(window, cx));
                cx.notify();
            }))))
            .child({
                let first = first.clone();
                own(Button::new(("details", f)).xsmall().ghost().icon(IconName::Maximize).tooltip("Details: this file on its own · or double-click the header").on_click(move |_, _, cx| {
                    details_review.update(cx, |r, cx| match first.as_ref().filter(|_| !active) {
                        Some(pid) => r.set_focus(pid, Some(2), cx),
                        None => r.set_level(2, cx),
                    })
                }))
            });
        // A double click on the header opens the file's details.
        let header = {
            let (model, first, here) = (self.review.clone(), first.clone(), Some(f) == self.active(cx));
            header.on_click(move |event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    model.update(cx, |r, cx| match first.as_ref().filter(|_| !here) {
                        Some(pid) => r.set_focus(pid, Some(2), cx),
                        None => r.set_level(2, cx),
                    })
                }
            })
        };
        let _ = (muted, border, accent, ok, danger, panel);
        // While you're in a file, one nothing ties to it is only its title bar.
        let pane = pane.filter(|_| active || related || !self.engaged);
        if pane.is_some() {
            self.drawn_last.insert(f);
        }
        let blank = self.engaged && !active && !related;
        let body = match pane {
            // Kept from the last frame while the viewer and its place are as they were: its rows aren't laid out
            // again for a frame something else asked for.
            Some(pane) => div().flex_1().min_h_0().child(super::code::kept(&pane)).into_any_element(),
            None if blank => div().flex_1().into_any_element(),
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
        // Past 1.1× the viewer grows and its text doesn't: more of the file, not bigger letters. Under it the zoom
        // is on a step and the text is its size; in a glide between two zooms, the step under where it has got to.
        let rem = window_rem() * text_step(s);
        if crate::frames::on() && self.rems.insert(f, rem) != Some(rem) && with_code {
            crate::frames::tally("text resized");
        }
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
            // A viewer you're not in is one thing to click: the click takes you into it, at the level you're at;
            // a double click opens its details. The wheel over it moves the canvas, as over the background.
            let model = self.review.clone();
            let here = Some(f) == self.active(cx);
            frame = frame.child(
                div()
                    .id(("enter", f))
                    .absolute()
                    .inset_0()
                    // Its header stays its own: the buttons on it work, and it drags, from any file.
                    .top(px(HEAD * text_step(s)))
                    .occlude()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.engaged = true;
                        cx.notify();
                        let details = event.click_count() >= 2;
                        // The file the focus is already in: you're back in it, where you were.
                        if here && !details {
                            return;
                        }
                        if let Some(pid) = &first {
                            model.update(cx, |r, cx| if here { r.set_level(2, cx) } else { r.set_focus(pid, details.then_some(2), cx) });
                        }
                    }))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| this.wheel(event, window, cx)))
                    .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.zoom_at(1. + event.delta, event.position, cx))),
            );
        }
        frame.into_any_element()
    }

    /// Scrolling the file you're in moves the focus to the page you're reading, 90 ms after the scroll stops
    /// (native/WEBAPP.md §4.1.7): the last page whose heading is at or above a third of the way down.
    fn read_soon(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(90)).await;
            this.update(cx, |this, cx| this.read_focus(cx)).ok();
        }));
    }

    /// Tells a scroll of the file you're in from where its headings were drawn last frame (the wheel itself is
    /// the code's own, never heard out here): moved, and not by the canvas, it reads the page you're on soon.
    fn watch_scroll(&mut self, active: Option<usize>, cx: &mut Context<Self>) {
        let now = active.filter(|_| self.engaged).and_then(|f| {
            let pane = self.panes.get(&self.files[f].path)?;
            let drawn = pane.read(cx).drawn.borrow();
            let top = drawn.body.top();
            let s = self.camera.s;
            Some((self.files[f].path.clone(), s, drawn.heads.iter().map(|(i, b)| (*i, (f32::from(b.top() - top) / s).round() as i32)).collect::<Vec<_>>()))
        });
        let moved = match (&self.scrolled, &now) {
            (Some((path, s, heads)), Some((now_path, now_s, now_heads))) => path == now_path && s == now_s && heads != now_heads,
            _ => false,
        };
        let quiet = self.glide.is_some() || self.quiet.is_some_and(|until| std::time::Instant::now() < until);
        self.scrolled = now;
        if moved && !quiet {
            self.read_soon(cx);
        }
    }

    fn read_focus(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.active(cx) else { return };
        let file = &self.files[f];
        let Some(pane) = self.panes.get(&file.path) else { return };
        let Some(i) = pane.read(cx).drawn.borrow_mut().reading(file.sections.len()) else { return };
        let pid = file.sections[i].clone();
        self.revealed.insert(file.path.clone(), pid.clone());
        // Where its viewer stands now is where this page opens the next time you come to it.
        pane.clone().update(cx, |pane, cx| pane.leave(&pid, cx));
        self.review.update(cx, |r, cx| {
            if r.focus != pid {
                r.focus_from_code(&pid, cx)
            }
        });
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.edge_tip = None;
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

/// A viewer, for drawing edges: where it is on the stage; where each page's heading is down it by estimate, in the
/// world's pixels; and, when its code is drawn this frame, where the headings really are.
struct Place {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    est: Vec<f32>,
    drawn: Option<Rc<RefCell<Drawn>>>,
}

/// An edge to paint: its curve in the window, how thick and faint, and whether it has an arrowhead and a label.
struct Line {
    points: [Point<Pixels>; 4],
    width: f32,
    opacity: f32,
    arrow: bool,
    label: Option<String>,
    /// A faint line's hover text, worked out only when the pointer is on it.
    tip: Option<Tip>,
}

/// What a faint line stands for, for its hover text.
#[derive(Clone, Copy)]
enum Tip {
    /// One tie, by its place in `pairs`.
    Pair(usize),
    /// How many ties between two files: past `BG_CAP` ties, a line is one per pair of files.
    Between(usize, usize, usize),
    /// How many ties whose ends are alike, each a page or a viewer's border (-1 top, 1 bottom) it's pinned to.
    Pinned(usize, [(usize, i8); 2]),
}

/// What the edges are worked out from, when they're painted.
struct Edges {
    places: Rc<Vec<Place>>,
    pairs: Rc<Vec<(String, String, Option<String>)>>,
    at: Rc<HashMap<String, (usize, usize)>>,
    /// The file you're in, whose pages in sight draw their ties; none in Details.
    active: Option<usize>,
    /// Whether the faint lines for every other tie are drawn: not while you're in a file, nor in Details.
    background: bool,
}

impl Edges {
    /// The edges, on a stage at `stage` in the window (native/WEBAPP.md §4.1.9): from each page in sight in the
    /// file you're in to each page it's tied to, with an arrow downstream and its label; then, faintly, every
    /// other tie. A tie whose end is scrolled out of its viewer pins to that viewer's border, and ties that pin
    /// alike become one line, thicker with how many.
    fn lines(&self, stage: Bounds<Pixels>) -> Vec<Line> {
        let (ox, oy) = (f32::from(stage.origin.x), f32::from(stage.origin.y));
        let places = &self.places;
        // Where each drawn viewer's pages run, its body's top and bottom, and how tall a heading is.
        let runs: Vec<Option<(Vec<(f32, f32)>, f32, f32, f32)>> = places
            .iter()
            .map(|p| {
                p.drawn.as_ref().map(|drawn| {
                    let mut d = drawn.borrow_mut();
                    let spans = d.spans(p.est.len());
                    let head = d.heads.first().map_or(28. * p.s, |h| f32::from(h.1.size.height));
                    (spans, f32::from(d.body.top()), f32::from(d.body.bottom()), head)
                })
            })
            .collect();
        // A page's heading: its height down the window, kept inside its viewer, and whether it's pinned to the top
        // (-1) or bottom (1), scrolled out of sight.
        let anchor = |f: usize, i: usize| -> (f32, i8) {
            let p = &places[f];
            let hi = oy + p.y + p.h - 10. * p.s;
            let (y, lo) = match &runs[f] {
                Some((spans, top, _, head)) => {
                    let (start, end) = spans.get(i).copied().unwrap_or((FAR, FAR));
                    let half = head.min(40. * p.s) / 2.;
                    let y = if start.abs() < FAR {
                        start + half
                    } else if start < 0. && end > *top {
                        // You're inside it: its heading stays at the top, till the next one pushes it out.
                        (top + half).min(end - half)
                    } else {
                        start
                    };
                    (y, top + 10. * p.s)
                }
                None => (oy + p.y + p.est.get(i).copied().unwrap_or(0.) * p.s, oy + p.y + (HEAD + 10.) * p.s),
            };
            if y < lo {
                (lo, -1)
            } else if y > hi {
                (hi.max(lo), 1)
            } else {
                (y, 0)
            }
        };
        // A page in sight: at least 28 pixels of it showing, a sliver at the edge doesn't count.
        let seen = |f: usize, i: usize| match &runs[f] {
            Some((spans, top, bottom, _)) => spans.get(i).is_some_and(|(start, end)| end.min(*bottom) - start.max(*top) >= 28. * places[f].s),
            None => anchor(f, i).1 == 0,
        };
        // Between two viewers: out of facing sides, or round the right of a column.
        let curve = |fa: usize, ya: f32, fb: usize, yb: f32| -> [Point<Pixels>; 4] {
            let (a, b) = (&places[fa], &places[fb]);
            let pt = |x: f32, y: f32| point(px(x), px(y));
            if (a.x - b.x).abs() < a.w / 2. {
                let (x1, x2) = (ox + a.x + a.w, ox + b.x + b.w);
                let bx = x1.max(x2) + 70. * a.s;
                [pt(x1, ya), pt(bx, ya), pt(bx, yb), pt(x2, yb)]
            } else {
                let (x1, x2) = if b.x > a.x { (ox + a.x + a.w, ox + b.x) } else { (ox + a.x, ox + b.x + b.w) };
                let mx = (x1 + x2) / 2.;
                [pt(x1, ya), pt(mx, ya), pt(mx, yb), pt(x2, yb)]
            }
        };
        let ends = |a: &str, b: &str| Some((*self.at.get(a)?, *self.at.get(b)?));
        let mut out = Vec::new();
        let mut focused: HashSet<usize> = HashSet::new();
        let mut hot = Vec::new();
        if let Some(act) = self.active {
            let sights: Vec<bool> = (0..places[act].est.len()).map(|i| seen(act, i)).collect();
            for (k, (a, b, label)) in self.pairs.iter().enumerate() {
                let Some(((fa, ia), (fb, ib))) = ends(a, b) else { continue };
                if !((fa == act && sights[ia]) || (fb == act && sights[ib])) {
                    continue;
                }
                focused.insert(k);
                let ((ya, _), (yb, _)) = (anchor(fa, ia), anchor(fb, ib));
                hot.push(Line { points: curve(fa, ya, fb, yb), width: 2., opacity: 1., arrow: true, label: label.as_ref().map(|l| l.replace('`', "")), tip: None });
            }
        }
        if self.background {
            // Each end: a page, or a viewer's top or bottom border.
            let mut groups: HashMap<((usize, i8, usize), (usize, i8, usize)), (usize, f32, f32)> = HashMap::new();
            let by_file = self.pairs.len() > BG_CAP;
            for (k, (a, b, _)) in self.pairs.iter().enumerate() {
                let Some(((fa, ia), (fb, ib))) = ends(a, b) else { continue };
                if focused.contains(&k) {
                    continue;
                }
                if by_file {
                    if fa == fb {
                        continue;
                    }
                    let (x, y) = (fa.min(fb), fa.max(fb));
                    let (yx, yy) = (oy + places[x].y + 18. * places[x].s, oy + places[y].y + 18. * places[y].s);
                    groups.entry(((x, 2, 0), (y, 2, 0))).or_insert((0, yx, yy)).0 += 1;
                    continue;
                }
                let ((ya, pa), (yb, pb)) = (anchor(fa, ia), anchor(fb, ib));
                if pa == 0 && pb == 0 {
                    out.push(Line { points: curve(fa, ya, fb, yb), width: 1.5, opacity: 0.16, arrow: false, label: None, tip: Some(Tip::Pair(k)) });
                    continue;
                }
                let key = |f: usize, i: usize, pin: i8| if pin == 0 { (f, 0, i) } else { (f, pin, 0) };
                let (mut ka, mut kb, mut y1, mut y2) = (key(fa, ia, pa), key(fb, ib, pb), ya, yb);
                if ka == kb {
                    continue;
                }
                if ka > kb {
                    (ka, kb, y1, y2) = (kb, ka, y2, y1);
                }
                groups.entry((ka, kb)).or_insert((0, y1, y2)).0 += 1;
            }
            for ((ka, kb), (n, ya, yb)) in groups {
                let tip = if ka.1 == 2 { Tip::Between(n, ka.0, kb.0) } else { Tip::Pinned(n, [(ka.0, ka.1), (kb.0, kb.1)]) };
                out.push(Line { points: curve(ka.0, ya, kb.0, yb), width: 1.5 + (n as f32).ln(), opacity: 0.24, arrow: false, label: None, tip: Some(tip) });
            }
        }
        out.extend(hot);
        // An edge wholly off the stage isn't drawn: a curve is costly to make.
        let (l, t, r, b) = (ox, oy, ox + f32::from(stage.size.width), oy + f32::from(stage.size.height));
        out.retain(|line| {
            let (xs, ys) = (line.points.map(|p| f32::from(p.x)), line.points.map(|p| f32::from(p.y)));
            xs.iter().any(|x| *x >= l) && xs.iter().any(|x| *x <= r) && ys.iter().any(|y| *y >= t) && ys.iter().any(|y| *y <= b)
        });
        out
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
        if self.remeasure(cx) || self.keep_on_stage(cx) {
            window.request_animation_frame();
        }
        self.drawn_last.clear();
        let active = self.active(cx);
        let (sw, sh) = self.stage_size();
        self.watch_scroll(active, cx);
        let heading_fg = crate::ui::look(cx).faint;
        let level = self.review.read(cx).level;
        let related: HashSet<usize> = active.map_or_else(HashSet::new, |a| self.links.iter().filter(|(x, y)| *x == a || *y == a).map(|(x, y)| if *x == a { *y } else { *x }).collect());
        let visible: Vec<usize> = (0..self.files.len())
            .filter(|&f| {
                let (x, y, w, h) = self.on_stage(f);
                x < sw && x + w > 0. && y < sh && y + h > 0.
            })
            .collect();
        (self.fresh, self.waiting) = (0, false);
        let viewers: Vec<AnyElement> = visible.iter().map(|&f| self.viewer(f, Some(f) == active && self.engaged, related.contains(&f), cx)).collect();
        if self.waiting {
            window.request_animation_frame();
        }
        // Each viewer for the edges: where it is, where its pages' headings are by estimate, and, when its code is
        // drawn this frame, where they really are. The edges are worked out as they're painted, after the frame is
        // laid out, so they're where the code is drawn, scroll and all.
        let c = self.camera;
        let shown: HashSet<usize> = visible.iter().copied().filter(|_| c.s >= MIN_CODE).collect();
        let places: Rc<Vec<Place>> = Rc::new(
            self.files
                .iter()
                .enumerate()
                .map(|(f, file)| {
                    let (x, y, w, h) = self.on_stage(f);
                    let top = |pid: &str| file.sections.iter().position(|s| s == pid).and_then(|i| file.tops.get(i)).copied();
                    let scrolled = self.revealed.get(&file.path).and_then(|pid| top(pid)).unwrap_or(0.);
                    let drawn = shown.contains(&f).then(|| self.panes.get(&file.path).map(|pane| pane.read(cx).drawn.clone())).flatten();
                    Place { x, y, w, h, s: c.s, est: file.tops.iter().map(|t| HEAD + 22. + t - scrolled).collect(), drawn }
                })
                .collect(),
        );
        let edges = Edges { places, pairs: self.pairs.clone(), at: self.at.clone(), active: active.filter(|_| level < 2), background: level != 2 && !self.engaged && self.review.read(cx).setting("edges", "all") != "focus" };
        let labels: Rc<RefCell<Vec<(Point<Pixels>, String)>>> = Default::default();
        let this = cx.entity();
        let (stroke, painted, hits) = (cx.theme().muted_foreground, labels.clone(), self.painted.clone());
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
                let lines = edges.lines(bounds);
                *hits.borrow_mut() = lines.iter().filter_map(|line| Some((line.points, line.width, line.tip?))).collect();
                // Paths aren't clipped to the stage by themselves, and a long edge would run over the file tree.
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for line in lines {
                        let [p0, p1, p2, p3] = line.points;
                        let mut path = PathBuilder::stroke(px(line.width));
                        path.move_to(p0);
                        path.cubic_bezier_to(p3, p1, p2);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, stroke.opacity(line.opacity));
                        }
                        if line.arrow {
                            // An arrowhead at the downstream end, along the curve's last stretch.
                            let (dx, dy) = (f32::from(p3.x - p2.x), f32::from(p3.y - p2.y));
                            let n = (dx * dx + dy * dy).sqrt().max(0.001);
                            let (ux, uy) = (dx / n, dy / n);
                            let back = |by: f32, side: f32| point(p3.x - px(ux * by - uy * side), p3.y - px(uy * by + ux * side));
                            let mut head = PathBuilder::fill();
                            head.move_to(p3);
                            head.line_to(back(9., 4.5));
                            head.line_to(back(9., -4.5));
                            head.close();
                            if let Ok(head) = head.build() {
                                window.paint_path(head, stroke);
                            }
                        }
                        if let Some(label) = line.label {
                            let mid = point((p0.x + p1.x * 3. + p2.x * 3. + p3.x) / 8., (p0.y + p1.y * 3. + p2.y * 3. + p3.y) / 8.);
                            painted.borrow_mut().push((mid, label));
                        }
                    }
                });
            },
        )
        .absolute()
        .size_full();
        // The edges' labels, over the viewers: painted once the edges have said where they go.
        let (label_bg, label_line, label_fg, label_font) = (cx.theme().background, cx.theme().border, cx.theme().muted_foreground, crate::ui::look(cx).sans.clone());
        let me = cx.entity();
        let tags = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                // The viewers' code is laid out by now: one that is another height than its viewer asks for
                // another frame, to be measured in.
                me.update(cx, |this, cx| {
                    if !this.measure(cx).is_empty() {
                        cx.notify();
                    }
                });
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (at, label) in labels.borrow_mut().drain(..) {
                        let run = |len| TextRun { len, font: font(label_font.clone()), color: label_fg, background_color: None, underline: None, strikethrough: None };
                        let mut text = label;
                        let mut line = window.text_system().shape_line(text.clone().into(), px(11.5), &[run(text.len())], None);
                        while line.width() > px(240.) && text.chars().count() > 2 {
                            text.pop();
                            let cut = format!("{}…", text.trim_end());
                            line = window.text_system().shape_line(cut.clone().into(), px(11.5), &[run(cut.len())], None);
                        }
                        let size = size(line.width() + px(14.), px(18.));
                        let origin = point(at.x - size.width / 2., at.y - size.height / 2.);
                        window.paint_quad(fill(Bounds::new(origin, size), label_bg).border_widths(px(1.)).border_color(label_line).corner_radii(px(1.)));
                        line.paint(point(origin.x + px(7.), origin.y + px(1.)), px(16.), TextAlign::Left, None, window, cx).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full();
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
                        this.edge_tip = None;
                        this.drag = Some((event.position, this.camera));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                // Hover text on a faint line, where it was first shown till the pointer is on another or off it.
                if this.moving.is_some() || this.drag.is_some() {
                    return;
                }
                let tip = if event.pressed_button.is_none() { this.edge_tip_at(event.position) } else { None };
                if tip.as_ref() != this.edge_tip.as_ref().map(|(_, _, t)| t) {
                    this.edge_tip = tip.zip(this.stage).map(|(tip, stage)| (f32::from(event.position.x - stage.origin.x), f32::from(event.position.y - stage.origin.y), tip));
                    cx.notify();
                }
            }))
            // A viewer held by its header, or the stage held, follows the pointer wherever it goes: over another
            // viewer too, which would otherwise take the pointer for its own.
            .child({
                let this = cx.entity();
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let held = this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                held.update(cx, |this, cx| this.pointer_moved(event, cx));
                            }
                        });
                        let held = this.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                                held.update(cx, |this, cx| this.pointer_up(event, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0()
            })
            .child(wires)
            .children(self.headings.iter().map(|(top, text)| {
                div().absolute().left(px(4. * c.s + c.tx)).top(px(*top * c.s + c.ty + 6. * c.s)).whitespace_nowrap().text_size(px((11. * c.s).max(7.))).text_color(heading_fg).child(text.to_uppercase())
            }))
            .children(viewers)
            .child(tags)
            .when_some(self.edge_tip.clone(), |stage, (x, y, tip)| {
                // Left of the pointer near the stage's right, above it near the bottom.
                let left = (x + 12.).min(sw - 372.).max(4.);
                let top = if y > sh - 64. { y - 40. } else { y + 18. };
                stage.child(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .max_w(px(360.))
                        .px_2()
                        .py_0p5()
                        .bg(cx.theme().tokens.popover)
                        .text_color(cx.theme().popover_foreground)
                        .border_1()
                        .border_color(cx.theme().border)
                        .shadow_md()
                        .rounded(cx.theme().radius)
                        .text_sm()
                        .child(tip),
                )
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered && this.edge_tip.take().is_some() {
                    cx.notify();
                }
            }))
            .into_any_element()
    }
}
