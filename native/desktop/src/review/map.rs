//! Map (public/app/views/map.js): how the PR changes what the system does, as diagrams before and after. Claude draws
//! it (`/api/map`) in layers of abstraction it defines for the PR, from an overview in plain words down to the code.
//! Each layer is one graph whose parts are marked same, added, removed or changed, laid out once: a slider runs from
//! before to after, fading out what the PR removes and in what it adds, so nothing moves as you compare; or split,
//! before and after side by side. A part's code opens in a window.
use super::map_layout::{self, Edge, Node};
use crate::model::Review;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::rc::Rc;

/// A box's width (a step or an outcome is as wide as its words, up to this), and the steps the loader shows.
const W: f32 = 236.;
const STEPS: usize = 8;
const PAD: f32 = 40.;
const MIN: f32 = 0.2;
const MAX: f32 = 2.;
/// Room a label is measured short of its box by: text shaped at a zoomed size isn't exactly the width it was at 1.
const SLACK: f32 = 4.;
/// A box's border: a pixel whatever the zoom, so the padding gives up what the border takes beyond its share.
const BORDER: f32 = 1.;

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct MapData {
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub started_at: f64,
    pub error: Option<String>,
    pub map: Option<MapDoc>,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Deserialize, Clone, Default)]
pub struct MapDoc {
    #[serde(default)]
    pub at: String,
    pub cost: Option<f64>,
    #[serde(default)]
    pub layers: Vec<MapLayer>,
}

#[derive(Deserialize, Clone, Default)]
pub struct MapLayer {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub nodes: Vec<MapNode>,
    #[serde(default)]
    pub edges: Vec<MapEdge>,
}

#[derive(Deserialize, Clone, Default)]
pub struct MapNode {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub status: String,
    pub group: Option<String>,
    pub note: Option<String>,
    pub points: Option<Vec<String>>,
    pub before: Option<Vec<String>>,
    #[serde(rename = "ref")]
    pub code: Option<String>,
}

#[derive(Deserialize, Clone, Default)]
pub struct MapEdge {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub status: String,
    pub before: Option<String>,
}

fn kind_name(kind: &str) -> &str {
    match kind {
        "function" => "function",
        "module" => "module",
        "service" => "service",
        "actor" => "person",
        "screen" => "screen",
        "store" => "data store",
        "queue" => "queue",
        "external" => "outside system",
        "infra" => "infra",
        other => other,
    }
}

/// A box that's only its words.
fn plain(kind: &str) -> bool {
    kind == "step" || kind == "outcome"
}

/// A box's padding at the sides, and above and below (as laid out, at a scale of 1).
fn pad_x(kind: &str) -> f32 {
    if kind == "actor" { 16. } else { 12. }
}
/// A zoom on the steps the camera keeps to, 48 to a doubling: text is shaped and drawn afresh for every size it's
/// shown at, so sizes that come round again cost nothing, where a size for every frame of a pinch costs them all.
/// Fine enough that a pinch moves a step most frames: at 24 it moved every other, half the display's rate.
fn snap(scale: f32, down: bool) -> f32 {
    let steps = scale.max(0.01).log2() * 48.;
    2f32.powf(if down { (steps + 0.001).floor() } else { steps.round() } / 48.).clamp(MIN, MAX)
}

const PAD_TOP: f32 = 8.;
const PAD_BOTTOM: f32 = 9.;
/// The kind's line above a box's label, and the gap below it.
const KIND_LINE: f32 = 15.;
const KIND_GAP: f32 = 3.;

/// One side's drawing of a layer, laid out: each node's place and size, each edge's path and label.
struct Drawing {
    nodes: Vec<(usize, f32, f32, f32, f32)>,
    edges: Vec<(usize, Vec<(f32, f32)>, Option<(f32, f32, f32, f32)>)>,
    width: f32,
    height: f32,
}

pub struct MapView {
    review: Entity<Review>,
    pub data: Option<MapData>,
    pub layer: usize,
    /// The slider: 0 before the PR, 1 after.
    pub t: f32,
    pub slider: Entity<SliderState>,
    /// The camera: offset and scale; framed to fit until you pan or zoom (`mine`), then yours until another map,
    /// layer or mode is drawn.
    camera: (f32, f32, f32),
    /// The zoom asked for, which the camera's is the nearest step to.
    want: f32,
    mine: bool,
    framed: String,
    stage: Option<Bounds<Pixels>>,
    drag: Option<(Point<Pixels>, (f32, f32))>,
    dragged: std::rc::Rc<std::cell::Cell<bool>>,
    /// The view the review was last seen in: coming to the map reads it again.
    seen_view: String,
    /// Drawings by map, layer and side, laid out once.
    drawings: HashMap<String, Rc<Drawing>>,
    /// Bumped by each load, so only the latest goes on polling.
    loads: usize,
    /// While Claude draws: a tick a second, so the drawing card's clock moves between polls. One at a time: dropped
    /// (and so stopped) once the drawing ends.
    ticker: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl MapView {
    pub fn new(review: Entity<Review>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let slider = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.01).default_value(1.));
        let subscriptions = vec![
            cx.subscribe_in(&slider, window, |this: &mut Self, _, event: &SliderEvent, _, cx| {
                let value = match event {
                    SliderEvent::Change(v) | SliderEvent::Release(v) => v.end(),
                };
                this.t = value.clamp(0., 1.);
                cx.notify();
            }),
            // Coming to the map from another view reads it again (it may have been drawn, or gone stale, since)
            // and starts at its first layer, fitted.
            cx.observe(&review, |this: &mut Self, review, cx| {
                let view = review.read(cx).view.clone();
                if view != this.seen_view {
                    this.seen_view = view.clone();
                    if view == "map" && this.data.is_some() {
                        this.layer = 0;
                        this.mine = false;
                        this.framed.clear();
                        this.load(cx);
                    }
                }
                cx.notify()
            }),
        ];
        let mut view = Self { review, data: None, layer: 0, t: 1., slider, camera: (0., 0., 1.), want: 1., mine: false, framed: String::new(), stage: None, drag: None, dragged: Default::default(), seen_view: String::new(), drawings: HashMap::new(), loads: 0, ticker: None, _subscriptions: subscriptions };
        view.load(cx);
        view
    }

    fn split(&self, cx: &App) -> bool {
        self.review.read(cx).setting("diffLayout", "split") == "split"
    }

    /// Asks how the map stands; again every 1.5 s while Claude draws it.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.loads += 1;
        let turn = self.loads;
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.review::<MapData>(&id, "map") }).await;
            let again = this
                .update(cx, |this, cx| {
                    if this.loads != turn {
                        return false;
                    }
                    let data = answer.unwrap_or_else(|error| MapData { error: Some(error), ..Default::default() });
                    let running = data.running;
                    if let Some(map) = &data.map {
                        this.layer = this.layer.min(map.layers.len().saturating_sub(1));
                    }
                    this.data = Some(data);
                    this.tick(running, cx);
                    cx.notify();
                    running
                })
                .unwrap_or(false);
            if again {
                cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                this.update(cx, |this, cx| if this.loads == turn { this.load(cx) }).ok();
            }
        })
        .detach();
    }

    /// Starts the clock's tick while Claude draws, and stops it once it's done.
    fn tick(&mut self, running: bool, cx: &mut Context<Self>) {
        if !running {
            self.ticker = None;
            return;
        }
        if self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }));
    }

    /// Asks Claude to draw the map, or draw it again.
    pub fn draw(&mut self, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move { client.send::<serde_json::Value>(&id, "map/start", serde_json::json!({})) }).await;
            this.update(cx, |this, cx| match started {
                Ok(_) => {
                    this.layer = 0;
                    this.load(cx);
                }
                Err(error) => {
                    if let Some(data) = &mut this.data {
                        data.error = Some(error);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { client.send::<serde_json::Value>(&id, "map/cancel", serde_json::json!({})) }).await.ok();
            this.update(cx, |this, cx| this.load(cx)).ok();
        })
        .detach();
    }

    /// Moves the slider to before (0) or after (1).
    pub fn slide(&mut self, to: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.t = to.clamp(0., 1.);
        self.slider.update(cx, |s, cx| s.set_value(self.t, window, cx));
        cx.notify();
    }

    /// Goes to a layer of the map.
    pub fn to_layer(&mut self, layer: usize, cx: &mut Context<Self>) {
        let n = self.data.as_ref().and_then(|d| d.map.as_ref()).map_or(0, |m| m.layers.len());
        if layer < n && layer != self.layer {
            self.layer = layer;
            cx.notify();
        }
    }

    /// One side of a layer laid out ("" for both, inline), measured with the text system: once per map.
    fn drawing(&mut self, map: &MapDoc, side: &str, window: &mut Window, cx: &App) -> Rc<Drawing> {
        let key = format!("{} {} {side}", map.at, self.layer);
        if let Some(d) = self.drawings.get(&key) {
            return d.clone();
        }
        let l = crate::ui::look(cx);
        let layer = &map.layers[self.layer];
        let keep = |status: &str| match side {
            "before" => status != "added",
            "after" => status != "removed",
            _ => true,
        };
        let nodes: Vec<usize> = (0..layer.nodes.len()).filter(|i| keep(&layer.nodes[*i].status)).collect();
        let ids: std::collections::HashSet<&str> = nodes.iter().map(|i| layer.nodes[*i].id.as_str()).collect();
        let edges: Vec<usize> = (0..layer.edges.len()).filter(|i| {
            let e = &layer.edges[*i];
            keep(&e.status) && ids.contains(e.from.as_str()) && ids.contains(e.to.as_str())
        })
        .collect();
        let text = window.text_system().clone();
        let measure = |s: &str, size: f32, family: &SharedString, weight: FontWeight, wrap: Option<f32>, line: f32| -> (f32, f32) {
            if s.is_empty() {
                return (0., 0.);
            }
            let run = TextRun { len: s.len(), font: Font { family: family.clone(), weight, ..font(family.clone()) }, color: l.text, background_color: None, underline: None, strikethrough: None };
            match text.shape_text(SharedString::from(s.to_string()), px(size), &[run], wrap.map(px), None) {
                Ok(lines) => lines.iter().fold((0f32, 0f32), |(w, h), line_| {
                    let size = line_.size(px(size * line));
                    (w.max(f32::from(size.width)), h + f32::from(size.height))
                }),
                Err(_) => (s.len() as f32 * size * 0.55, size * line),
            }
        };
        let list_height = |items: &[String], wrap: f32| -> f32 { if items.is_empty() { 0. } else { 6. + items.iter().map(|p| measure(&format!("· {p}"), 12., &l.prose, FontWeight::NORMAL, Some(wrap), 1.45).1).sum::<f32>() } };
        let sized: Vec<Node> = nodes
            .iter()
            .map(|i| {
                let n = &layer.nodes[*i];
                let mono = n.kind == "function" || n.kind == "module";
                let (size, line, family) = if mono { (12., 1.35, &l.mono) } else { (13.5, 1.3, &l.prose) };
                let chrome = 2. * (pad_x(&n.kind) + BORDER);
                let tall = PAD_TOP + PAD_BOTTOM + 2. * BORDER + if n.kind == "store" { BORDER } else { 0. };
                if plain(&n.kind) {
                    let (w1, _) = measure(&n.label, size, family, FontWeight::SEMIBOLD, None, line);
                    let w = (w1 + chrome + SLACK).clamp(104., W);
                    let (_, h) = measure(&n.label, size, family, FontWeight::SEMIBOLD, Some(w - chrome - SLACK), line);
                    return Node { id: n.id.clone(), w, h: h + tall };
                }
                let inner = W - chrome - SLACK;
                let (_, label) = measure(&n.label, size, family, FontWeight::SEMIBOLD, Some(inner), line);
                let points = list_height(n.points.as_deref().unwrap_or(&[]), inner).max(list_height(n.before.as_deref().unwrap_or(&[]), inner));
                Node { id: n.id.clone(), w: W, h: tall + KIND_LINE + KIND_GAP + label + points }
            })
            .collect();
        let labels: Vec<Option<(f32, f32)>> = edges
            .iter()
            .map(|i| {
                let e = &layer.edges[*i];
                let two = e.status == "changed" && e.before.as_deref().is_some_and(|b| b != e.label);
                if e.label.is_empty() && !two {
                    return None;
                }
                let one = |s: &str| {
                    let (w, _) = measure(s, 11.5, &l.sans, FontWeight::NORMAL, None, 1.35);
                    let w = (w + 12.).min(168.);
                    let (_, h) = measure(s, 11.5, &l.sans, FontWeight::NORMAL, Some(w - 12.), 1.35);
                    (w, h + 2.)
                };
                let (w, h) = one(&e.label);
                Some(match e.before.as_deref().filter(|_| two) {
                    Some(before) => {
                        let (w2, h2) = one(before);
                        (w.max(w2), h.max(h2))
                    }
                    None => (w, h),
                })
            })
            .collect();
        let laid = map_layout::layout(&sized, &edges.iter().zip(&labels).map(|(i, label)| Edge { from: layer.edges[*i].from.clone(), to: layer.edges[*i].to.clone(), label: *label }).collect::<Vec<_>>());
        let drawing = Rc::new(Drawing {
            nodes: nodes.iter().zip(&sized).map(|(i, n)| {
                let (x, y) = laid.nodes[&n.id];
                (*i, x, y, n.w, n.h)
            })
            .collect(),
            edges: edges.iter().zip(&labels).zip(laid.edges).filter_map(|((i, size), placed)| {
                let placed = placed?;
                Some((*i, placed.points, placed.label.zip(*size).map(|((x, y), (w, h))| (x, y, w, h))))
            })
            .collect(),
            width: laid.width,
            height: laid.height,
        });
        self.drawings.insert(key, drawing.clone());
        drawing
    }

    /// The whole map in view, centred; never bigger than life.
    fn fitted(&self, w: f32, h: f32) -> (f32, f32, f32) {
        let (sw, sh) = self.stage.map_or((1000., 600.), |b| (f32::from(b.size.width), f32::from(b.size.height)));
        let s = snap(((sw - 2. * PAD) / w.max(1.)).min((sh - 2. * PAD) / h.max(1.)).min(1.), true);
        ((sw - w * s) / 2., ((sh - h * s) / 2.).max(PAD), s)
    }

    fn zoom(&mut self, k: f32, at: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let (sw, sh) = self.stage.map_or((1000., 600.), |b| (f32::from(b.size.width), f32::from(b.size.height)));
        let (tx, ty, s) = self.camera;
        self.want = (self.want * k).clamp(MIN, MAX);
        let s2 = snap(self.want, false);
        if s2 == s {
            return;
        }
        let (px_, py) = at.unwrap_or((sw / 2., sh / 2.));
        self.camera = (px_ - (px_ - tx) / s * s2, py - (py - ty) / s * s2, s2);
        self.mine = true;
        cx.notify();
    }

    /// A point of the window, within the pane it's over: the panes share the camera, each from its own corner.
    fn within(&self, at: Point<Pixels>) -> Option<(f32, f32)> {
        let stage = self.stage?;
        let (x, w) = (f32::from(at.x - stage.origin.x), f32::from(stage.size.width).max(1.));
        Some((x.rem_euclid(w), f32::from(at.y - stage.origin.y)))
    }

    /// Before there's a map, or while Claude draws it: one card near the top.
    fn intro(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = crate::ui::look(cx);
        let data = self.data.clone().unwrap_or_default();
        let card = v_flex().w(px(600.)).gap_2().p(px(24.)).rounded(px(6.)).border_1().border_color(l.line).bg(l.raised);
        let para = |t: &'static str| div().text_size(px(14.)).text_color(l.muted).font_family(l.prose.clone()).child(t);
        let card = if data.running {
            let steps: Vec<String> = if data.steps.is_empty() { vec!["Starting".into()] } else { data.steps.clone() };
            let shown = &steps[steps.len().saturating_sub(STEPS)..];
            let last = shown.len() - 1;
            let secs = ((std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.) - data.started_at) / 1000.).max(0.).round() as u64;
            let clock = if secs < 60 { format!("{secs}s") } else { format!("{}m {:02}s", secs / 60, secs % 60) };
            card.child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("Drawing the map"))
                .child(para("Claude is reading the PR and the code around it."))
                .child(v_flex().h(px(STEPS as f32 * 24.)).pt_2().font_family(l.mono.clone()).text_size(px(12.5)).children(shown.iter().enumerate().map(|(k, step)| {
                    let now = k == last;
                    let short = if step.chars().count() <= 68 { step.clone() } else { format!("{}…{}", step.chars().take(26).collect::<String>(), step.chars().skip(step.chars().count() - 41).collect::<String>()) };
                    h_flex()
                        .h(px(24.))
                        .gap_2()
                        .opacity(if now { 1. } else { (1. - (last - k) as f32 * 0.09).max(0.35) })
                        .text_color(if now { l.text } else { l.faint })
                        .child(div().w(px(18.)).flex_none().child(if now { "◌" } else { "·" }))
                        .child(div().truncate().child(short))
                })))
                .child(
                    h_flex()
                        .gap_3()
                        .pt_3()
                        .border_t_1()
                        .border_color(l.line_soft)
                        .text_size(px(12.5))
                        .text_color(l.faint)
                        .child(div().text_color(l.muted).child(clock))
                        .child("usually a minute or two")
                        .child(div().flex_1())
                        .child(Button::new("map-stop").small().label("Stop").on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))),
                )
        } else {
            card.child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("Map"))
                .child(para("How this PR changes what the system does, drawn before and after. Claude works out what the change touches and how far its effect reaches, then draws it in layers: an overview in plain words first, then each layer opening up where the change is, down to the code."))
                .child(para("It reads the PR and the code around it, reading only, in a minute or two."))
                .child(h_flex().pt_3().child(Button::new("map-draw").primary().label("Draw the map").on_click(cx.listener(|this, _, _, cx| this.draw(cx)))))
                .children(data.error.map(|e| div().text_size(px(14.)).text_color(l.risk).child(e)))
        };
        div().size_full().flex().items_start().justify_center().pt(relative(0.12)).child(card).into_any_element()
    }

    /// One pane's drawing: the boxes, the labels and the lines between them, at the camera's scale; `t` fades what's
    /// only before or only after.
    fn plane(&self, map: &MapDoc, d: &Drawing, t: f32, cx: &mut Context<Self>) -> AnyElement {
        let l = crate::ui::look(cx);
        let layer = &map.layers[self.layer];
        let (tx, ty, s) = self.camera;
        let r = |x: f32| px(x * s);
        // places and sizes on whole pixels, so a box and its words keep together as the camera moves
        let whole = |x: f32| px((x * s).round());
        let fade = |status: &str| match status {
            "added" => t,
            "removed" => 1. - t,
            _ => 1.,
        };
        let line_color = l.faint;
        let paths: Vec<(Vec<Point<Pixels>>, f32)> = d.edges.iter().map(|(i, points, _)| (points.iter().map(|(x, y)| point(px(x * s), px(y * s))).collect(), fade(&layer.edges[*i].status))).collect();
        let wires = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                for (points, opacity) in &paths {
                    if *opacity <= 0.01 || points.len() < 2 {
                        continue;
                    }
                    let color = line_color.opacity(*opacity);
                    let at = |p: Point<Pixels>| bounds.origin + p;
                    let mut path = PathBuilder::stroke(px(1.2));
                    path.move_to(at(points[0]));
                    // through each point in turn, leaving and arriving upright, so each bend is a soft S
                    for w in points.windows(2) {
                        let my = (w[0].y + w[1].y) / 2.;
                        path.cubic_bezier_to(at(w[1]), at(point(w[0].x, my)), at(point(w[1].x, my)));
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                    // the arrowhead, arriving upright
                    let (tip, before) = (at(points[points.len() - 1]), at(points[points.len() - 2]));
                    let dir = if tip.y >= before.y { 1. } else { -1. };
                    let mut head = PathBuilder::fill();
                    head.move_to(tip);
                    head.line_to(point(tip.x - px(3.5), tip.y - px(7. * dir)));
                    head.line_to(point(tip.x + px(3.5), tip.y - px(7. * dir)));
                    head.close();
                    if let Ok(head) = head.build() {
                        window.paint_path(head, color);
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let review = self.review.clone();
        let boxes = d.nodes.iter().map(|(i, x, y, w, h)| {
            let n = &layer.nodes[*i];
            let o = fade(&n.status);
            // What the slider has faded out is out of reach, as the web's `pointer-events: none` on the end it's
            // nearer: no click, hover or tooltip. A part only after is there from halfway; one only before, until it.
            let live = match n.status.as_str() {
                "added" => t >= 0.5,
                "removed" => t < 0.5,
                _ => true,
            };
            let mono = n.kind == "function" || n.kind == "module";
            let list = |items: &[String], opacity: f32| v_flex().pt(r(6.)).opacity(opacity).text_size(r(12.)).line_height(r(12. * 1.45)).text_color(l.muted).children(items.iter().map(|p| div().child(format!("· {p}"))));
            let points: Option<AnyElement> = match (&n.before, &n.points) {
                (Some(before), now) => Some(div().relative().child(list(before, 1. - t)).child(div().absolute().top_0().left_0().right_0().child(list(now.as_deref().unwrap_or(&[]), t))).into_any_element()),
                (None, Some(now)) if !now.is_empty() => Some(list(now, 1.).into_any_element()),
                _ => None,
            };
            let tip = [n.note.clone().unwrap_or_default(), if n.code.is_some() { "Click to open its code".into() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
            let (code, dragged) = (n.code.clone(), self.dragged.clone());
            let review = review.clone();
            let outcome = n.kind == "outcome";
            let store = n.kind == "store";
            // the border is a pixel at any zoom: the padding makes up the difference, so the words keep their room
            let pad = |at_one: f32, borders: f32| (r(at_one + borders * BORDER) - px(borders * BORDER)).max(px(0.));
            let line = if mono { 12. * 1.35 } else { 13.5 * 1.3 };
            let one_line = plain(&n.kind) && *h - (PAD_TOP + PAD_BOTTOM + 2. * BORDER) < line * 1.5;
            div()
                .id(SharedString::from(format!("mn:{}", n.id)))
                .absolute()
                .left(whole(*x))
                .top(whole(*y))
                .w(whole(*w))
                .h(whole(*h))
                .opacity(o)
                .px(pad(pad_x(&n.kind), 1.))
                .pt(pad(PAD_TOP, 1.))
                .pb(pad(PAD_BOTTOM, if store { 2. } else { 1. }))
                .rounded(r(if n.kind == "actor" { 20. } else { 3. }))
                .border_1()
                .border_color(if outcome { gpui_kit::transparent_black() } else { l.line })
                .when(store, |b| b.border_b_2())
                .when(matches!(n.kind.as_str(), "external" | "infra"), |b| b.border_dashed())
                .bg(if outcome { l.bg } else { l.raised })
                .overflow_hidden()
                .when(plain(&n.kind), |b| b.flex().flex_col().items_center().text_center())
                .when(!plain(&n.kind), |b| {
                    b.child(h_flex().h(r(KIND_LINE)).gap(r(6.)).text_size(r(11.)).line_height(r(KIND_LINE)).text_color(l.faint).font_weight(FontWeight::MEDIUM).whitespace_nowrap().child(kind_name(&n.kind).to_string()).children(n.group.clone().map(|g| div().min_w_0().truncate().child(format!("· {g}")))))
                })
                .child(
                    div()
                        .mt(r(if plain(&n.kind) { 0. } else { KIND_GAP }))
                        .text_size(r(if mono { 12. } else { 13.5 }))
                        .line_height(r(line))
                        .when(one_line, |b| b.whitespace_nowrap())
                        .font_family(if mono { l.mono.clone() } else { l.prose.clone() })
                        .font_weight(if outcome { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD })
                        .text_color(if outcome { l.muted } else { l.text })
                        .child(n.label.clone()),
                )
                .children(points)
                .when(live && code.is_some(), |b| b.cursor_pointer().hover(|b| b.border_color(l.muted)))
                .when(live && !tip.is_empty(), |b| b.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)))
                .on_click(move |_, window, cx| {
                    // Not the end of a pan, nor a part the slider has faded out.
                    if dragged.get() || !live {
                        return;
                    }
                    if let Some((side, path, from, to)) = code.as_deref().and_then(super::dialogs::parse_ref) {
                        super::dialogs::open_ref(review.clone(), path, side == "base", from, to, window, cx);
                    }
                })
        });
        let labels = d.edges.iter().filter_map(|(i, _, label)| {
            let (x, y, w, h) = (*label)?;
            let e = &layer.edges[*i];
            let o = fade(&e.status);
            let two = e.status == "changed" && e.before.as_deref().is_some_and(|b| b != e.label);
            let text = |s: String, opacity: f32| div().absolute().inset_0().flex().items_center().justify_center().text_center().opacity(opacity).child(s);
            Some(
                div()
                    .absolute()
                    .left(whole(x - w / 2.))
                    .top(whole(y - h / 2.))
                    .w(whole(w))
                    .h(whole(h))
                    .opacity(o)
                    .rounded(r(3.))
                    .bg(l.bg)
                    .text_size(r(11.5))
                    .line_height(r(11.5 * 1.35))
                    .text_color(l.muted)
                    .when(two, |b| b.child(text(e.before.clone().unwrap_or_default(), 1. - t)).child(text(e.label.clone(), t)))
                    .when(!two, |b| b.child(text(e.label.clone(), 1.))),
            )
        });
        div().absolute().left(px(tx.round())).top(px(ty.round())).w(px(d.width * s)).h(px(d.height * s)).child(wires).children(boxes).children(labels).into_any_element()
    }
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        let Some(map) = self.data.as_ref().and_then(|d| d.map.clone()).filter(|m| !m.layers.is_empty()) else {
            return self.intro(cx);
        };
        self.layer = self.layer.min(map.layers.len() - 1);
        let data = self.data.clone().unwrap_or_default();
        let split = self.split(cx);
        let sides: Vec<(&str, &str)> = if split { vec![("before", "Before"), ("after", "After")] } else { vec![("", "")] };
        let drawings: Vec<Rc<Drawing>> = sides.iter().map(|(side, _)| self.drawing(&map, side, window, cx)).collect();
        let (w, h) = drawings.iter().fold((0f32, 0f32), |(w, h), d| (w.max(d.width), h.max(d.height)));
        // A new map, layer or mode is framed afresh.
        let key = format!("{} {} {split}", map.at, self.layer);
        if self.framed != key {
            self.framed = key;
            self.mine = false;
        }
        if !self.mine {
            self.camera = self.fitted(w, h);
            self.want = self.camera.2;
        }
        let banner: Option<AnyElement> = if data.running {
            Some(h_flex().gap_3().child(format!("Redrawing the map: {}…", data.steps.last().cloned().unwrap_or_else(|| "starting".into()))).child(Button::new("map-stop").xsmall().ghost().label("Stop").on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))).into_any_element())
        } else if let Some(error) = &data.error {
            Some(div().child(format!("Couldn't redraw it: {error}")).into_any_element())
        } else if data.stale {
            Some(h_flex().gap_3().child("Drawn for an earlier commit of this PR.").child(Button::new("map-redraw").xsmall().label("Redraw it").on_click(cx.listener(|this, _, _, cx| this.draw(cx)))).into_any_element())
        } else {
            None
        };
        let this = cx.entity();
        let panes = sides.iter().zip(&drawings).enumerate().map(|(k, ((side, name), d))| {
            let t = match *side {
                "before" => 0.,
                "after" => 1.,
                _ => self.t,
            };
            div()
                .relative()
                .flex_1()
                .h_full()
                .min_w_0()
                .overflow_hidden()
                .when(k > 0, |p| p.border_l_1().border_color(l.line_soft))
                .child(self.plane(&map, d, t, cx))
                .when(!name.is_empty(), |p| p.child(div().absolute().left(px(16.)).top(px(12.)).text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(l.faint).child(name.to_uppercase())))
        });
        let pct = format!("{}%", (self.camera.2 * 100.).round());
        let stage = h_flex()
            .id("map-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(canvas(move |bounds, _, cx| this.update(cx, |this, cx| {
                // one pane's size: they share the camera
                let panes = if this.split(cx) { 2. } else { 1. };
                let pane = Bounds { origin: bounds.origin, size: size(bounds.size.width / panes, bounds.size.height) };
                if this.stage != Some(pane) {
                    this.stage = Some(pane);
                    cx.notify();
                }
            }), |_, _, _, _| {}).absolute().size_full())
            .children(panes)
            .child(
                h_flex()
                    .absolute()
                    .left(px(16.))
                    .bottom(px(16.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(l.line)
                    .bg(l.raised)
                    .child(Button::new("map-out").xsmall().ghost().label("−").tooltip("Zoom out").on_click(cx.listener(|this, _, _, cx| this.zoom(0.8, None, cx))))
                    .child(Button::new("map-fit").xsmall().ghost().label(pct).tooltip("Fit the map to the canvas").on_click(cx.listener(|this, _, _, cx| {
                        this.mine = false;
                        cx.notify();
                    })))
                    .child(Button::new("map-in").xsmall().ghost().label("+").tooltip("Zoom in").on_click(cx.listener(|this, _, _, cx| this.zoom(1.25, None, cx)))),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let d = event.delta.pixel_delta(window.line_height());
                if event.modifiers.platform || event.modifiers.control {
                    this.zoom((f32::from(d.y) * 0.01).exp(), this.within(event.position), cx);
                } else {
                    let (tx, ty, s) = this.camera;
                    this.camera = (tx + f32::from(d.x), ty + f32::from(d.y), s);
                    this.mine = true;
                    cx.notify();
                }
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.zoom(1. + event.delta, this.within(event.position), cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                this.drag = Some((event.position, (this.camera.0, this.camera.1)));
                this.dragged.set(false);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some((start, (x, y))) = this.drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                    return;
                }
                let (dx, dy) = (f32::from(event.position.x - start.x), f32::from(event.position.y - start.y));
                // Under 4 pixels it's still a click on a part, as on the web.
                if this.dragged.get() || dx.hypot(dy) >= 4. {
                    this.dragged.set(true);
                    this.camera = (x + dx, y + dy, this.camera.2);
                    this.mine = true;
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None));
        v_flex()
            .size_full()
            .children(banner.map(|b| h_flex().flex_none().min_h(px(34.)).px(px(24.)).text_size(px(13.)).text_color(l.muted).bg(l.raised).border_b_1().border_color(l.line_soft).child(b)))
            .child(stage)
            .into_any_element()
    }
}
