//! A review: the bar on top, where you are, the file tree, and the view you've chosen (native/WEBAPP.md §3).
mod agent;
mod canvas;
pub mod code;
mod conversation;
mod dialogs;
mod diff_view;
mod flow;
pub mod keys;
mod layered;
mod map;
mod map_layout;
mod lens;
mod outline;

use crate::api::{Band, GNode};
use crate::app::Bobby;
use crate::model::{Changed, Review, DONE, LEVELS, LOW};
use conversation::ConversationView;
use diff_view::DiffView;
use flow::FlowView;
use lens::LensView;
use outline::OutlineView;
use crate::ui::{glyph, kbd, look, pill, seg, Look};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use std::collections::BTreeMap;

actions!(
    review,
    [
        Next, Prev, Left, Right, Up, Down, Back, Forth, NextCore, PrevCore, Entry, NextUnreviewed, NextFlagged, NextUnresolved, ZoomIn, ZoomOut,
        Fill, Fit, FullScreen, Expand, NextView, PrevView, ViewConversation, ViewMap, ViewLens, ViewOutline, ViewFlow, ViewDiff, Layout, Files, Tests,
        Generated, Untouched, Comments, Reviewed, Unmark, Flag, LineDown, LineUp, LineDownMore, LineUpMore, Comment, Note, NotesDialog, ParkThought,
        Submit, OpenSettings, Help, Palette, CanvasIn, CanvasOut, CanvasFrame, GoHome, SwitchTree, AskClaude, ClaudeReview, TreeUp, TreeDown
    ]
);

/// The views, in the switcher's order: id, name, and what it is.
pub const VIEWS: [(&str, &str, &str); 6] = [
    ("conversation", "Conversation", "The PR's description, comments, reviews and checks, as on GitHub"),
    ("map", "Map", "How behaviour changes, before and after"),
    ("lens", "Lens", "Focus-centred: neighbours only"),
    ("outline", "Outline", "Document outline + reading pane"),
    ("flow", "Flow", "Node-link canvas: relies on ← core → affects"),
    ("diff", "Diff", "A diff viewer per file; edges follow what you're reading"),
];

/// Binds the default keys; a review binds yours over them when it opens (`keys::bind`).
pub fn bind_keys(cx: &mut App) {
    keys::bind(&serde_json::Value::Null, cx);
}

/// A folder of the file tree: its folders, then its files (name, whole path).
#[derive(Default)]
struct Folder {
    folders: BTreeMap<String, Folder>,
    files: Vec<(String, String)>,
}

pub struct ReviewView {
    review: Entity<Review>,
    bobby: WeakEntity<Bobby>,
    diff: Entity<DiffView>,
    outline: Entity<OutlineView>,
    lens: Entity<LensView>,
    conversation: Entity<ConversationView>,
    flow: Entity<FlowView>,
    map: Entity<map::MapView>,
    filter: Entity<InputState>,
    focus_handle: FocusHandle,
    /// What held the keyboard outside the review when it last drew, with no dialog open: if it still does at the
    /// next draw, it's gone from the screen (the page you'd clicked into, left for the canvas) and the review takes
    /// the keyboard back. One draw's grace, so a box focused just before its first draw keeps it.
    stray: Option<FocusHandle>,
    /// The note in the corner: a bold line, lines under it, and whether it offers to undo a delete.
    toast: Option<Toast>,
    toasts: usize,
    /// Answers that came in while you were elsewhere, newest last: the question's id, until you look or dismiss it.
    notices: Vec<String>,
    /// The new head the toast last told of, so each is told once; and whether a refresh is under way.
    announced: String,
    refreshing: bool,
    /// The pages you were on before this one, and the ones you came back from: shift-← and shift-→.
    back: Vec<String>,
    forth: Vec<String>,
    /// The focus the trail last saw, and whether the move to it was a step along the trail.
    seen: String,
    tracing: bool,
    /// Folders of the file tree you've closed.
    closed: std::collections::HashSet<String>,
    /// The view last seen, to tell when you leave one.
    seen_view: String,
    /// The piece of news offered this launch: one a launch, however many are unseen.
    news: Option<(&'static str, &'static str, &'static str)>,
    /// The piece of news whose callout is open: seen when it closes.
    news_open: Option<&'static str>,
    /// The callouts showing, pointing at parts of the page: the tour's, or a piece of news; and which one it's on.
    callout: Option<(Vec<Step>, usize)>,
    /// The unresolved thread `N` last went to: the next press goes on from it.
    last_thread: Option<String>,
    /// The file tree's scroll, and the file it was last brought to.
    tree_scroll: ScrollHandle,
    tree_at: std::cell::RefCell<String>,
    /// The tree's rows as last drawn, by id, to find one's place.
    tree_rows: std::cell::RefCell<Vec<SharedString>>,
    /// How far each page of the core you're in is from its core change, for the tree's level tags: worked out
    /// once each time the tree is drawn.
    tree_levels: std::cell::RefCell<std::collections::HashMap<String, i32>>,
    /// The file tree, kept between frames: it's drawn again when this view changes, not when the canvas moves.
    tree: Entity<crate::ui::Island<Self>>,
    /// The bar on top and the keys along the bottom, kept the same way.
    bar: Entity<crate::ui::Island<Self>>,
    hints: Entity<crate::ui::Island<Self>>,
    /// The cores wholly reviewed when last looked: one more is news.
    done_cores: std::collections::HashSet<usize>,
    /// Minutes of this sitting, the minute a break was last suggested, and how long you've been on this page.
    minutes: u32,
    break_at: u32,
    on_page: (String, u32),
    /// Minutes since you last pressed a key or moved on, and the page the drift prompt was last shown on.
    idle: u32,
    /// When you last did anything here, and when the window last went behind another: by the clock, as minutes
    /// only tick while it's in front, and being away is mostly the time it isn't.
    last_input: std::time::Instant,
    hidden_at: Option<std::time::Instant>,
    /// The pages you were last on, newest last, as many as four.
    trail: Vec<String>,
    drifted: String,
    _subscriptions: Vec<Subscription>,
}

/// How the review stands, for a screenshot run's checks (`expect:` steps).
#[cfg(feature = "shots")]
pub struct Probe {
    pub view: String,
    pub level: u8,
    /// The review's keys reach it: it, or something drawn inside it, holds the keyboard, and no dialog is open.
    pub keys: bool,
    /// A dialog or sheet is open.
    pub dialog: bool,
}

impl ReviewView {
    /// For a screenshot run's checks.
    #[cfg(feature = "shots")]
    pub fn probe(&self, window: &mut Window, cx: &mut App) -> Probe {
        let dialog = gpui_kit::component::WindowExt::has_active_dialog(window, cx) || gpui_kit::component::WindowExt::has_active_sheet(window, cx);
        let review = self.review.read(cx);
        Probe { view: review.view.clone(), level: review.level, keys: !dialog && self.focus_handle.contains_focused(window, cx), dialog }
    }

    /// For a screenshot run: gives the keyboard to the code you're reading, as a click into it does.
    #[cfg(feature = "shots")]
    pub fn focus_code(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(pane) = self.pane(cx) else { return false };
        let handle = pane.read(cx).diff.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        true
    }

    pub fn new(review: Entity<Review>, bobby: WeakEntity<Bobby>, act: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffView::new(review.clone(), cx));
        let outline = cx.new(|cx| OutlineView::new(review.clone(), cx));
        let lens = cx.new(|cx| LensView::new(review.clone(), cx));
        let conversation = cx.new(|cx| ConversationView::new(review.clone(), window, cx));
        let flow = cx.new(|cx| FlowView::new(review.clone(), cx));
        let map = cx.new(|cx| map::MapView::new(review.clone(), window, cx));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files…"));
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let mut subscriptions = vec![
            cx.subscribe_in(&review, window, |this: &mut Self, _, change: &Changed, window, cx| {
                match change {
                    Changed::Tour => this.start_tour(cx),
                    Changed::News => this.show_news(cx),
                    _ => {}
                }
                if let Changed::Answered(ask) = change {
                    this.tell_answer(ask.clone(), window, cx);
                }
                if let Changed::ServerCard(id) = change {
                    dialogs::server_card(this.review.clone(), id.clone(), window, cx);
                }
                if let Changed::OpenPr(url) = change {
                    let number = url.rsplit('/').next().unwrap_or("").to_string();
                    let url = url.clone();
                    this.bobby.update(cx, |bobby, cx| bobby.open(serde_json::json!({ "arg": url }), format!("Opening #{number}…"), window, cx)).ok();
                }
            }),
            cx.subscribe(&review, |this: &mut Self, review, change: &Changed, cx| {
                match change {
                    Changed::Toast(text) => this.say(String::new(), text.clone(), 6, cx),
                    Changed::Release => this.tell_release(cx),
                    Changed::ClaudeReady => {
                        let key = keys::ACTIONS.iter().find(|a| a.id == "switchTree").and_then(|a| keys::keys_of(&review.read(cx).settings, a).into_iter().next()).map(|k| keys::key_name(&k)).unwrap_or_else(|| "R".into());
                        this.say_lines(String::new(), vec![Line::keyed("Claude's tree is ready. {key} switches; you keep your place.", key)], 0, cx);
                    }
                    Changed::Update => this.tell_update(cx),
                    Changed::Deleted(what) => {
                        this.say(String::new(), format!("{what}."), 8, cx);
                        if let Some(toast) = &mut this.toast {
                            toast.undo = true;
                        }
                    }
                    // Leaving a view lets go of what you'd set in it: it starts afresh when you come back.
                    Changed::Settings => {
                        let view = review.read(cx).view.clone();
                        if view != this.seen_view {
                            match std::mem::replace(&mut this.seen_view, view).as_str() {
                                "outline" => this.outline.update(cx, |v, cx| v.afresh(cx)),
                                "lens" => this.lens.update(cx, |v, cx| v.afresh(cx)),
                                "flow" => this.flow.update(cx, |v, cx| v.afresh(cx)),
                                _ => {}
                            }
                        }
                    }
                    Changed::Marks => {
                        // A core you've just finished: what you flagged and noted there, and what to look for next.
                        let done = Self::cores_done(review.read(cx));
                        let fresh: Vec<usize> = done.difference(&this.done_cores).copied().collect();
                        if let [ci] = fresh[..] {
                            let (title, lines) = Self::recap(review.read(cx), ci, &done);
                            this.say_lines(title, lines, 12, cx);
                        }
                        this.done_cores = done;
                    }
                    Changed::Focus => {
                        let r = review.read(cx);
                        let (focus, before) = (r.focus.clone(), this.seen.clone());
                        // The last few pages you were on, newest last: what a welcome back recalls.
                        if r.get(&focus).is_some() {
                            this.trail.retain(|pid| *pid != focus);
                            this.trail.push(focus.clone());
                            let over = this.trail.len().saturating_sub(4);
                            this.trail.drain(..over);
                        }
                        let same_file = r.view == "diff" && r.node_of(&before).map(|n| n.path()) == r.node_of(&focus).map(|n| n.path());
                        // Entering another core: say which, and what to look for in it.
                        let (core, was) = (r.get(&focus).map(|p| p.ci), r.get(&before).map(|p| p.ci));
                        let recap = this.toast.as_ref().is_some_and(|t| t.title.starts_with('✓'));
                        if let (Some(ci), true, false) = (core, core != was, recap) {
                            let c = &r.graph.cores[ci];
                            this.say(format!("Core {} of {} · {}", ci + 1, r.graph.cores.len(), c.title), c.hook.clone().unwrap_or_default(), 9, cx);
                        }
                        // One step back for each file you were in (the page you were reading there), not each page.
                        if !this.tracing && !before.is_empty() && before != focus && !same_file {
                            this.back.push(before);
                            if this.back.len() > 100 {
                                this.back.remove(0);
                            }
                            this.forth.clear();
                        }
                        this.tracing = false;
                        this.seen = focus;
                        this.save_trail(cx);
                    }
                    _ => {}
                }
                cx.notify();
            }),
            cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        if let Some(act) = act.clone() {
            let (review, bobby) = (review.clone(), bobby.clone());
            window.defer(cx, move |window, cx| match act.as_str() {
                "submit" => dialogs::Submit::open(review, window, cx),
                "notes" => dialogs::Notes::open(review, window, cx),
                "park" => dialogs::Park::open(review, window, cx),
                "settings" => dialogs::Settings::open(review, window, cx),
                "palette" => dialogs::open_palette(review, bobby, window, cx),
                "commits" => dialogs::Commits::open(review, bobby, window, cx),
                "stack" => dialogs::open_stack(review, bobby, window, cx),
                "tour" => review.update(cx, |_, cx| cx.emit(Changed::Tour)),
                "keys" => keys::KeysEditor::open(review, window, cx),
                // As if the status poll had seen new commits on the PR.
                "update" => cx
                    .spawn(async move |cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
                        review.update(cx, |r, cx| r.set_update(Some(crate::api::Update { head_sha: "f00dfeed1234".into(), detail: "new commits".into(), refresh: true, ..Default::default() }), cx));
                    })
                    .detach(),
                // As if Claude's tree had come ready after the review opened, or were still being made.
                "static" => review.update(cx, |r, cx| r.show_static(cx)),
                "organising" => review.update(cx, |r, cx| {
                    r.llm = "pending".into();
                    cx.notify();
                }),
                // As if the status poll had heard of a newer Bobby.
                "release" => cx
                    .spawn(async move |cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
                        review.update(cx, |r, cx| r.set_release(Some(crate::api::Release { version: "9.9.9".into(), url: "https://usebobby.app".into(), how: Some("bobby update".into()) }), cx));
                    })
                    .detach(),
                _ => dialogs::open_help(review.clone(), window, cx),
            });
        }
        // GitHub's CLI, then Claude Code, offered a moment in if either isn't set up: after the tour, if it's on.
        let me = cx.weak_entity();
        let touring = Box::new(move |_: &mut Window, cx: &mut App| me.upgrade().is_some_and(|view| view.read(cx).callout.is_some()));
        crate::claude::offer_setup(review.read(cx).client.clone(), std::time::Duration::from_millis(1500), touring, None, window, cx);
        // Once a minute, while the window is the one you're in: time for a break? Too long on one page?
        cx.spawn_in(window, async move |this, cx| loop {
            // $BOBBY_MINUTE_MS shortens the minute, for checking these without the wait.
            let fast = std::env::var("BOBBY_MINUTE_MS").ok().and_then(|ms| ms.parse::<u64>().ok());
            cx.background_executor().timer(std::time::Duration::from_millis(fast.unwrap_or(60_000))).await;
            if this.update_in(cx, |this: &mut Self, window, cx| if window.is_window_active() || fast.is_some() { this.minute(window, cx) }).is_err() {
                return;
            }
        })
        .detach();
        // Count each key you use, so its hint can go once you know it: saved when a count reaches five.
        let counted = review.clone();
        // A callout's keys come first, while no dialog is over it.
        let me = cx.weak_entity();
        let callout_keys = cx.intercept_keystrokes(move |event, window, cx| {
            if gpui_kit::component::WindowExt::has_active_dialog(window, cx) || event.keystroke.modifiers.modified() {
                return;
            }
            if me.update(cx, |this, cx| this.callout_key(&event.keystroke.key, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        let uses = cx.observe_keystrokes(move |this: &mut Self, event, _, cx| {
            this.touched(cx);
            let Some(id) = event.action.as_deref().and_then(keys::id_of) else { return };
            counted.update(cx, |r, cx| {
                let n = r.settings.get("hintUses").and_then(|u| u.get(id)).and_then(|n| n.as_u64()).unwrap_or(0) + 1;
                if n > 5 {
                    return;
                }
                let mut all = r.settings.get("hintUses").cloned().filter(|u| u.is_object()).unwrap_or_else(|| json!({}));
                all[id] = json!(n);
                if n == 5 {
                    r.save_settings(json!({ "hintUses": all }), cx);
                } else if let Some(settings) = r.settings.as_object_mut() {
                    settings.insert("hintUses".into(), all);
                }
            });
        });
        subscriptions.push(uses);
        subscriptions.push(callout_keys);
        let seen = review.read(cx).focus.clone();
        // Last sitting's trail: where you ended is one step back.
        let mut back: Vec<String> = Vec::new();
        if let Some(saved) = Self::trail_file(&review.read(cx).id).and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
            back = saved["back"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
            if let Some(at) = saved["at"].as_str().filter(|at| *at != seen) {
                back.push(at.to_string());
            }
        }
        let done_cores = Self::cores_done(review.read(cx));
        // How a review greets you: back where you'd started one, or at the entry point of a new one.
        {
            let r = review.read(cx);
            let returning = r.resume.as_ref().is_some_and(|pid| *pid != r.focus) && (r.progress().done > 0 || r.state.note.as_ref().is_some_and(|n| !n.trim().is_empty()));
            let entry = r.get(&r.focus).filter(|_| r.at_entry).map(|placed| {
                let core = &r.graph.cores[placed.ci];
                let deps: usize = crate::api::BANDS.iter().filter(|b| **b != Band::Core).map(|b| core.bands.get(b).map_or(0, Vec::len)).sum();
                (format!("Core {} of {} · {}", placed.ci + 1, r.graph.cores.len(), core.title), format!("Start here: the core with the least around it ({deps} thing{} it relies on or affects). {} for the overview. {}", if deps == 1 { "" } else { "s" }, keys::cap(&r.settings, "zoomOut"), core.hook.clone().unwrap_or_default()))
            });
            let fresh = r.setting("tour", "unseen") != "seen" && std::env::args().all(|a| a != "--shot");
            if fresh {
                let review = review.clone();
                let tour = review.clone();
                cx.defer(move |cx| tour.update(cx, |_, cx| cx.emit(Changed::Tour)));
                // New here: the tour covers what's new, so none of it is news.
                let news: Vec<&str> = dialogs::NEWS.iter().map(|n| n.0).collect();
                cx.defer(move |cx| review.update(cx, |r, cx| r.save_settings(json!({ "tour": "seen", "news": news }), cx)));
            } else if returning && act.is_none() && std::env::args().all(|a| a != "--focus") {
                let review = review.clone();
                window.defer(cx, move |window, cx| dialogs::open_welcome_back(review, window, cx));
            } else if let Some((title, text)) = entry {
                cx.spawn(async move |this, cx| {
                    this.update(cx, |this: &mut Self, cx| this.say(title, text, 9, cx)).ok();
                })
                .detach();
            }
        }
        // Whatever changes this view may change the tree; the canvas's own frames don't.
        let owner = cx.weak_entity();
        let tree = cx.new(|_| crate::ui::Island::new(owner, |this: &mut Self, cx| this.file_tree(cx).into_any_element()));
        let (owner_bar, owner_hints) = (cx.weak_entity(), cx.weak_entity());
        let bar = cx.new(|_| crate::ui::Island::new(owner_bar, |this: &mut Self, cx| v_flex().size_full().child(this.top_bar(cx)).into_any_element()));
        let hints = cx.new(|_| crate::ui::Island::new(owner_hints, |this: &mut Self, cx| v_flex().size_full().child(this.key_hints(cx)).into_any_element()));
        // Back in front after eight minutes behind another window: welcome back, as for any input after as long.
        subscriptions.push(cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if !window.is_window_active() {
                this.hidden_at = Some(std::time::Instant::now());
            } else if this.hidden_at.take().is_some_and(|at| at.elapsed() > away()) {
                this.idle = 0;
                this.last_input = std::time::Instant::now();
                this.welcome_back(cx);
            }
        }));
        let me = cx.entity();
        subscriptions.push(cx.observe(&me, |this: &mut Self, _, cx| {
            for island in [&this.tree, &this.bar, &this.hints] {
                island.update(cx, |_, cx| cx.notify());
            }
        }));
        let news = dialogs::unseen_news(review.read(cx));
        let seen_view = review.read(cx).view.clone();
        Self { tree, bar, hints, review, bobby, diff, outline, lens, conversation, flow, map, filter, focus_handle, stray: None, callout: None, toast: None, toasts: 0, notices: Vec::new(), announced: String::new(), refreshing: false, back, forth: Vec::new(), seen, tracing: false, closed: Default::default(), seen_view, news, news_open: None, last_thread: None, tree_scroll: ScrollHandle::new(), tree_at: Default::default(), tree_rows: Default::default(), tree_levels: Default::default(), done_cores, minutes: 0, break_at: 0, on_page: (String::new(), 0), idle: 0, last_input: std::time::Instant::now(), hidden_at: None, trail: Vec::new(), drifted: String::new(), _subscriptions: subscriptions }
    }

    /// The tour: what the bars and the keys are for, each callout pointing at what it's about, with your keys.
    fn start_tour(&mut self, cx: &mut Context<Self>) {
        let r = self.review.read(cx);
        let k = |id: &str| keys::cap(&r.settings, id);
        let steps = vec![
            Step { spot: None, title: "Welcome".into(), body: "I'll take you through this PR one page at a time, in dependency order: the code a change relies on, then the change, then what it affects. Four quick tips, or esc to skip.".into(), next: None, act: None },
            Step { spot: Some(0), title: "Where you are".into(), body: format!("The PR, the core change you're in, and the page you're on. {} zooms in and {} zooms out: overview, core, page.", k("zoomIn"), k("zoomOut")), next: None, act: None },
            Step { spot: Some(1), title: "The walk".into(), body: format!("{} {} step through it. ◆ is a core change, ● changed code, ○ untouched code around it. {} marks a page reviewed and moves on, {} flags it for later, {} comments on a line.", k("next"), k("prev"), k("reviewed"), k("flag"), k("comment")), next: None, act: None },
            Step { spot: Some(2), title: "Ways to see it".into(), body: format!("Lens, Outline, Flow and Diff show the same walk; Conversation is the PR's thread and Map how its behaviour changes. {} switches, {} goes back, and you keep your place.", k("nextView"), k("prevView")), next: None, act: None },
            Step { spot: Some(3), title: "Keys when you need them".into(), body: format!("These hints fade once you've used them. {} lists every key, ⌘K searches every command, and {} submits your review.", k("help"), k("submit")), next: Some("Start reviewing"), act: None },
        ];
        // A part of the page that isn't drawn has nothing to point at: its step is left out. (Before the first
        // frame nothing is drawn yet, and every step stays.)
        let drawn = |ix: usize| SPOTS.with(|spots| spots.borrow()[ix].size.width > px(0.));
        let steps: Vec<Step> = if drawn(1) { steps.into_iter().filter(|s| s.spot.is_none_or(drawn)).collect() } else { steps };
        self.toast = None; // it sits where callouts at the foot go
        self.callout = Some((steps, 0));
        cx.notify();
    }

    /// What's new: the chip's piece of news as a callout over it, with what it offers to do. It's seen once the
    /// callout closes, and the chip goes with it.
    fn show_news(&mut self, cx: &mut Context<Self>) {
        let Some(news) = self.news.filter(|news| dialogs::unseen_news(self.review.read(cx)).is_some_and(|unseen| unseen.0 == news.0)) else { return };
        let act = {
            let r = self.review.read(cx);
            match news.0 {
                "tour" => Some(("Take the tour", StepAct::Tour)),
                "keys" => Some(("Customize keys", StepAct::Keys)),
                "commits" if !r.graph.pr.local() => Some(("Choose commits", StepAct::Commits)),
                "motion" if r.setting("motion", "system") != "off" => Some(("Turn motion off", StepAct::MotionOff)),
                _ => None,
            }
        };
        let body = news.2.replace("{help}", &keys::cap(&self.review.read(cx).settings, "help"));
        self.toast = None;
        self.callout = Some((vec![Step { spot: Some(4), title: news.1.into(), body, next: None, act }], 0));
        self.news_open = Some(news.0);
        cx.notify();
    }

    /// Moves through the callouts: on (past the last ends them), back, or out.
    fn callout_go(&mut self, by: i32, cx: &mut Context<Self>) {
        if let Some((steps, at)) = &mut self.callout {
            let to = *at as i32 + by;
            if by == 0 || to >= steps.len() as i32 {
                self.callout = None;
                self.news_seen(cx);
            } else {
                *at = to.max(0) as usize;
            }
            cx.notify();
        }
    }

    /// The piece of news whose callout just closed is seen: it's never offered again.
    fn news_seen(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.news_open.take() else { return };
        self.review.update(cx, |r, cx| {
            let mut seen: Vec<serde_json::Value> = r.settings.get("news").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
            seen.push(json!(id));
            r.save_settings(json!({ "news": seen }), cx);
        });
    }

    /// Does what a callout offers: the button beside "Not now".
    fn callout_act(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = self.callout.take().and_then(|(steps, at)| steps.get(at).and_then(|s| s.act)).map(|a| a.1) else { return };
        self.news_seen(cx);
        cx.notify();
        let (review, bobby) = (self.review.clone(), self.bobby.clone());
        match act {
            StepAct::Tour => self.start_tour(cx),
            StepAct::Keys => keys::KeysEditor::open(review, window, cx),
            StepAct::Commits => dialogs::Commits::open(review, bobby, window, cx),
            StepAct::MotionOff => review.update(cx, |r, cx| r.save_settings(json!({ "motion": "off" }), cx)),
        }
    }

    /// A callout's own keys, before anything else has them: enter (or →) goes on, ← back, esc ends. Every other key
    /// still works under it. Whether the key was its.
    fn callout_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((steps, at)) = &self.callout else { return false };
        let (many, acts) = (steps.len() > 1, steps[*at].act.is_some());
        match key {
            "enter" if acts => self.callout_act(window, cx),
            "enter" => self.callout_go(1, cx),
            "escape" => self.callout_go(0, cx),
            "right" if many => self.callout_go(1, cx),
            "left" if many => self.callout_go(-1, cx),
            _ => return false,
        }
        true
    }

    /// The callout showing: a ring round what it points at, and its card beside that (or mid-window, with nothing
    /// to point at).
    fn render_callout(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (steps, at) = self.callout.as_ref()?;
        let (step, n) = (steps.get(*at)?, steps.len());
        let l = look(cx);
        let last = *at + 1 == n;
        let (view, width, room) = (window.viewport_size(), px(340.), px(230.));
        let (m, gap, pad) = (px(12.), px(12.), px(4.));
        let at_spot = step.spot.map(|ix| SPOTS.with(|spots| spots.borrow()[ix])).filter(|b| b.size.width > px(0.) && b.size.height > px(0.));
        let mut card = v_flex().id("callout").absolute().w(width).gap(px(8.)).px(px(18.)).py(px(14.)).rounded(px(4.)).border_1().border_color(l.line).bg(l.raised).shadow_lg().occlude().text_size(px(14.));
        card = match at_spot {
            None => card.left((view.width - width) / 2.).top(view.height * 0.3),
            Some(b) => {
                let left = if b.size.width > view.width / 2. { (view.width - width) / 2. } else { b.left() + (b.size.width - width) / 2. };
                let card = card.left(left.max(m).min(view.width - width - m));
                if b.size.height > view.height / 2. {
                    // A big area: inside its foot, clear of the focus in its middle.
                    card.bottom(view.height - b.bottom() + gap * 2.)
                } else if b.bottom() + gap + room <= view.height - m {
                    card.top(b.bottom() + gap)
                } else {
                    card.bottom(view.height - b.top() + gap)
                }
            }
        };
        let ring = at_spot.map(|b| div().absolute().left(b.left() - pad).top(b.top() - pad).w(b.size.width + pad * 2.).h(b.size.height + pad * 2.).rounded(px(4.)).border_2().border_color(l.signal));
        // Everything but what it points at is dimmed, as four panes round the ring (all of it, with nothing to point
        // at). They take no clicks: the page under them still works.
        let dim = l.bg.opacity(0.45);
        let shade = |left: Pixels, top: Pixels, w: Pixels, h: Pixels| div().absolute().left(left).top(top).w(w.max(px(0.))).h(h.max(px(0.))).bg(dim);
        let shades: Vec<Div> = match at_spot {
            None => vec![shade(px(0.), px(0.), view.width, view.height)],
            Some(b) => {
                let (x0, y0, x1, y1) = (b.left() - pad, b.top() - pad, b.right() + pad, b.bottom() + pad);
                vec![shade(px(0.), px(0.), view.width, y0), shade(px(0.), y1, view.width, view.height - y1), shade(px(0.), y0, x0, y1 - y0), shade(x1, y0, view.width - x1, y1 - y0)]
            }
        };
        let primary = match step.act {
            Some((label, _)) => h_flex()
                .gap_2()
                .child(Button::new("callout-end").small().label("Not now").on_click(cx.listener(|this, _, _, cx| this.callout_go(0, cx))))
                .child(Button::new("callout-act").small().primary().label(label).on_click(cx.listener(|this, _, window, cx| this.callout_act(window, cx)))),
            None => h_flex().child(Button::new("callout-next").small().primary().label(step.next.unwrap_or(if n > 1 && !last { "Next" } else { "Got it" })).on_click(cx.listener(|this, _, _, cx| this.callout_go(1, cx)))),
        };
        let card = card
            .when(n > 1, |card| card.child(h_flex().justify_between().text_size(px(12.)).text_color(l.muted).child(format!("{} of {n}", at + 1)).child(h_flex().gap(px(4.)).child(kbd("enter", &l)).child(if last { "done" } else { "next" }))))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(16.)).child(step.title.clone()))
            .child(div().text_color(l.muted).font_family(l.prose.clone()).child(step.body.clone()))
            .child(
                h_flex()
                    .gap_2()
                    .when(n > 1 && !last, |row| row.child(div().id("callout-skip").text_size(px(12.)).text_color(l.muted).cursor_pointer().child("Skip tour").on_click(cx.listener(|this, _, _, cx| this.callout_go(0, cx)))))
                    .child(div().flex_1())
                    .when(*at > 0, |row| row.child(Button::new("callout-back").small().label("Back").on_click(cx.listener(|this, _, _, cx| this.callout_go(-1, cx)))))
                    .child(primary),
            );
        Some(div().absolute().top_0().left_0().size_full().children(shades).children(ring).child(card).into_any_element())
    }

    /// A key, a click or a scroll: you're here. After more than eight minutes without one, by the clock: welcome back.
    fn touched(&mut self, cx: &mut Context<Self>) {
        self.idle = 0;
        if std::mem::replace(&mut self.last_input, std::time::Instant::now()).elapsed() > away() {
            self.welcome_back(cx);
        }
    }

    /// Where you were, the pages before it, your parked thought, and what to look for in this core.
    fn welcome_back(&mut self, cx: &mut Context<Self>) {
        let r = self.review.read(cx);
        let Some(placed) = r.get(&r.focus) else { return };
        let core = &r.graph.cores[placed.ci];
        let mut lines = vec![Line::plain(format!("You were on {} · core {}, {}", placed.pl.title, placed.ci + 1, core.title))];
        // Pages of a tree you've since switched from are gone.
        let before: Vec<String> = self.trail.iter().filter(|pid| **pid != r.focus).filter_map(|pid| r.get(pid)).map(|p| p.pl.title.clone()).collect();
        if !before.is_empty() {
            lines.push(Line::muted(format!("Before that: {}", before[before.len().saturating_sub(2)..].join(" → "))));
        }
        lines.extend(r.state.note.clone().filter(|n| !n.trim().is_empty()).map(|n| Line::plain(format!("📌 {n}"))));
        lines.extend(core.hook.clone().filter(|h| !h.trim().is_empty()).map(Line::muted));
        self.say_lines("Welcome back".into(), lines, 15, cx);
    }

    /// A minute with the window in front has passed: the break reminder and the rabbit-hole nudge, by their settings.
    /// Only minutes with input in the last two count towards either.
    fn minute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.idle < 2;
        if active {
            self.minutes += 1;
        }
        let r = self.review.read(cx);
        let number = |key: &str, default: u32| r.settings.get(key).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).map_or(default, |n| n as u32);
        let (timebox, rabbit) = (number("timebox", 0), number("rabbit", 12));
        let (focus, level, done) = (r.focus.clone(), r.level, r.progress().done);
        let title = r.get(&focus).map(|p| p.pl.title.clone());
        if self.on_page.0 != focus {
            self.on_page = (focus.clone(), 0);
        }
        if active {
            self.on_page.1 += 1;
        }
        self.idle += 1;
        // Quiet for a while but not away, once a page, and not over a dialog: you're busy in that.
        let drift = r.setting("drift", "on") != "off" && (2..8).contains(&self.idle) && level >= 1 && self.drifted != focus && !gpui_kit::component::WindowExt::has_active_dialog(window, cx);
        if active && timebox > 0 && self.minutes - self.break_at >= timebox {
            self.break_at = self.minutes;
            return self.say(String::new(), format!("{timebox} min in, {done} pages reviewed. A good moment for a break; your place is saved."), 0, cx);
        }
        // Once a page, on the minute it reaches: first, as the drift prompt can wait a minute and it can't.
        if let (true, true, Some(title)) = (active && rabbit > 0 && self.on_page.1 == rabbit, level >= 1, title) {
            self.say(format!("{rabbit} minutes on {title}"), format!("Still the right place to be? You can flag it ({}) and come back.", keys::cap(&self.review.read(cx).settings, "flag")), 0, cx);
            if let Some(toast) = self.toast.as_mut() {
                toast.act = Some(("Flag & move on".into(), ToastAct::FlagOn));
            }
            return;
        }
        // Gone quiet on a page: a thought worth keeping before it goes?
        if drift {
            self.drifted = focus;
            // The thought goes in the note itself, which it starts with: ↵ parks it, Esc lets it go.
            let note = self.review.read(cx).state.note.clone().unwrap_or_default();
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. checking whether retries stop at the limit").default_value(note));
            cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.park_drift(&input, cx);
                }
            })
            .detach();
            self.say("Spotted a ball?".into(), "Jot where your head is; it'll be waiting when you're back.".into(), 0, cx);
            if let Some(toast) = self.toast.as_mut() {
                toast.act = Some(("Park it".into(), ToastAct::Park(input)));
            }
            return;
        }
    }

    /// The cores every page of which is reviewed.
    fn cores_done(r: &Review) -> std::collections::HashSet<usize> {
        (0..r.graph.cores.len()).filter(|ci| matches!(r.core_progress(*ci), (done, total) if total > 0 && done == total)).collect()
    }

    /// A finished core's recap: its pages, flags and notes, how many cores are done, and the next one with its hook.
    fn recap(r: &Review, ci: usize, done: &std::collections::HashSet<usize>) -> (String, Vec<Line>) {
        let n = r.graph.cores.len();
        let s = |k: usize| if k == 1 { "" } else { "s" };
        let pages: Vec<&String> = r.ix.walk.iter().filter(|p| r.get(p).is_some_and(|x| x.ci == ci)).collect();
        let flagged = pages.iter().filter(|p| r.is_flagged(p)).count();
        let files: std::collections::HashSet<&str> = pages.iter().filter_map(|p| r.node_of(p)).map(|node| node.path()).collect();
        let notes: Vec<&crate::api::PrivateNote> = r.state.notes.iter().filter(|note| note.path.as_deref().is_some_and(|p| files.contains(p))).collect();
        let mut stats = format!("{} page{}", pages.len(), s(pages.len()));
        if flagged > 0 {
            stats.push_str(&format!(" · {flagged} flagged"));
        }
        if !notes.is_empty() {
            stats.push_str(&format!(" · {} note{}", notes.len(), s(notes.len())));
        }
        stats.push_str(&format!(" · {} of {n} cores done", done.len()));
        let mut lines = vec![Line::muted(stats)];
        lines.extend(notes.iter().take(3).map(|note| Line::plain(format!("✎ {}", note.body.chars().take(80).collect::<String>()))));
        // Next: the core a and n take you to, the first unfinished one after this, wrapping around.
        match (1..=n).map(|i| (ci + i) % n).find(|c| !done.contains(c) && r.core_progress(*c).1 > 0) {
            Some(next) => {
                let core = &r.graph.cores[next];
                lines.push(Line::muted(format!("Next: core {} · {}", next + 1, core.title)));
                lines.extend(core.hook.clone().filter(|h| !h.is_empty()).map(Line::plain));
            }
            None => {
                let submit = keys::ACTIONS.iter().find(|a| a.id == "submit").and_then(|a| keys::keys_of(&r.settings, a).into_iter().next()).map(|k| keys::key_name(&k)).unwrap_or_else(|| "s".into());
                lines.push(Line::plain(format!("That was the last core. {submit} to submit.")));
            }
        }
        (format!("✓ Core {} of {n} done · {}", ci + 1, r.graph.cores[ci].title), lines)
    }

    /// The top bar's way to Claude's review: at rest a ✦; while Claude works, or when it has something to say, a pill.
    fn agent_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let r = self.review.read(cx);
        let a = &r.agent;
        let failed = !a.running && a.error.as_deref().is_some_and(|e| e != "Stopped") && r.agent_error_seen != a.error;
        let click = cx.listener(|this, _, window, cx| agent::open(this.review.clone(), window, cx));
        if !a.running && !failed && a.open == 0 {
            let nothing = r.agent_review.as_ref().is_some_and(|rv| rv.findings.is_empty());
            let tip = if nothing { "Review with Claude: its last review found nothing to raise. Click to ask again, about something in particular (Q)" } else { "Review with Claude: ask it to review the PR, about what you choose; it suggests comments for you to add or dismiss (Q)" };
            return Button::new("agent").ghost().small().label("✦").tooltip(tip).on_click(click).into_any_element();
        }
        let (text, tip, signal) = if a.running {
            ("✦ Reviewing…".to_string(), format!("Claude is reviewing: {}. Click to see what it's doing, or stop it", a.step.clone().unwrap_or_default()), false)
        } else if failed {
            ("✦ Claude's review failed".to_string(), a.error.clone().unwrap_or_default(), false)
        } else {
            (format!("✦ {} finding{}", a.open, if a.open == 1 { "" } else { "s" }), "Claude's findings: go through them, one at a time".to_string(), true)
        };
        div().id("agent").cursor_pointer().child(pill(text, signal, &l)).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)).on_click(click).into_any_element()
    }

    /// An answer from Claude came in: a notice in the corner, unless you can see it. It goes after 30 s of Bobby in
    /// front, or when you look or dismiss it; three at most.
    fn tell_answer(&mut self, ask: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            // Decided once the answer has been drawn in its place, as the web looks after redrawing the thread: a
            // viewer measures its rows as it lays them out.
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            if !this.update_in(cx, |this, window, cx| this.notice(&ask, window, cx)).unwrap_or(false) {
                return;
            }
            // It stays for thirty seconds of Bobby being in front: time away doesn't count.
            let mut shown = 0;
            while shown < 30 {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                match this.update_in(cx, |this, window, _| (this.notices.contains(&ask), in_front(window))) {
                    Ok((true, front)) => shown += front as u32,
                    _ => return,
                }
            }
            this.update(cx, |this, cx| {
                this.notices.retain(|n| *n != ask);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Puts up the notice of an answer, unless you can see the answer now: Bobby in front, and its thread open in the
    /// code you're reading, at least partly in sight. Says whether it did.
    fn notice(&mut self, ask: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let r = self.review.read(cx);
        let Some(a) = r.asks.iter().find(|a| a.id == ask) else { return false };
        // Where the viewer can't place its row: in sight if it's open on the page you're reading, at level 2.
        let on_page = r.level == 2 && r.pid_at(&a.path, Some(a.line)).is_some_and(|pid| pid == r.focus);
        let pane = if r.view == "diff" { self.diff.read(cx).shown_pane(cx) } else { self.pane(cx) };
        let in_sight = pane.is_some_and(|pane| pane.read(cx).answer_in_sight(a, cx).unwrap_or_else(|| on_page && pane.read(cx).answer_open(a, cx)));
        if in_front(window) && in_sight {
            return false;
        }
        self.notices.retain(|n| n != ask);
        self.notices.push(ask.to_string());
        if self.notices.len() > 3 {
            self.notices.remove(0);
        }
        cx.notify();
        true
    }

    /// Goes to a question's lines: its page, on its own.
    fn show_ask(&mut self, ask: &str, cx: &mut Context<Self>) {
        self.notices.retain(|n| n != ask);
        cx.notify();
        let found = self.review.update(cx, |r, cx| {
            let Some(a) = r.asks.iter().find(|a| a.id == ask) else { return true };
            match r.pid_at(&a.path, Some(a.line)) {
                // Its page at level 2, the thread opened, centred and flashed; from a view that shows no code, in Diff.
                Some(_) => {
                    let (path, line, key) = (a.path.clone(), a.line, format!("q:{}", a.id));
                    if matches!(r.view.as_str(), "conversation" | "map") {
                        r.set_view("diff", cx);
                    }
                    r.reveal_thread = Some((key, std::time::Instant::now()));
                    r.go_to_line(&path, Some(line), 2, cx);
                    true
                }
                None => false,
            }
        });
        if !found {
            self.say(String::new(), "Those lines are hidden by a filter (Tests, Generated or Unchanged).".into(), 5, cx);
        }
    }

    /// The notices of answers, in the corner over the toast.
    fn render_notices(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.notices.is_empty() {
            return None;
        }
        let l = look(cx);
        let r = self.review.read(cx);
        let cards = self.notices.iter().filter_map(|id| r.asks.iter().find(|a| a.id == *id)).map(|a| {
            let turn = a.turns.last();
            let failed = turn.and_then(|t| t.error.as_deref()).is_some();
            let file = a.path.rsplit('/').next().unwrap_or(&a.path);
            let at = match a.start_line {
                Some(start) => format!("{file}:{start}–{}", a.line),
                None => format!("{file}:{}", a.line),
            };
            let (show, dismiss) = (a.id.clone(), a.id.clone());
            v_flex()
                .w(px(320.))
                .gap(px(4.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(4.))
                .border_1()
                .border_color(if failed { l.risk } else { l.line })
                .bg(l.bg)
                .shadow_lg()
                .text_size(px(13.))
                .child(
                    h_flex()
                        .gap_2()
                        .child(div().text_color(l.signal).child("✦"))
                        .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(if failed { "Claude couldn't answer" } else { "Claude answered" }))
                        .child(div().id(SharedString::from(format!("notice-x:{}", a.id))).cursor_pointer().text_color(l.muted).child("✕").on_click(cx.listener(move |this, _, _, cx| {
                            this.notices.retain(|n| *n != dismiss);
                            cx.notify();
                        }))),
                )
                .child(div().truncate().child(turn.map(|t| t.q.clone()).unwrap_or_default()))
                .child(div().text_xs().text_color(l.muted).font_family(l.mono.clone()).child(at))
                .child(h_flex().child(Button::new(SharedString::from(format!("notice-show:{}", a.id))).small().primary().label("Show answer").on_click(cx.listener(move |this, _, _, cx| this.show_ask(&show, cx)))))
        });
        Some(v_flex().gap_2().children(cards).into_any_element())
    }

    /// New work on the PR, once per new head: what came, and a button to move the review to it.
    fn tell_update(&mut self, cx: &mut Context<Self>) {
        let r = self.review.read(cx);
        let Some(update) = r.update.clone().filter(|u| u.refresh && u.head_sha != self.announced) else { return };
        let local = r.graph.pr.provider == "local";
        self.announced = update.head_sha;
        let what = if local { "Your branch has changed" } else { "This PR has new commits" };
        self.say_lines(String::new(), vec![Line::plain(format!("{what}. Refresh to review them; what you've reviewed that they didn't change stays reviewed."))], 0, cx);
        if let Some(toast) = &mut self.toast {
            toast.act = Some(("Refresh".into(), ToastAct::Refresh));
        }
    }

    /// Moves the review to the new work: the server rebuilds it, and it opens again, saying where it's up to.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refreshing || !self.review.read(cx).update.as_ref().is_some_and(|u| u.refresh) {
            return;
        }
        self.refreshing = true;
        self.toast = None;
        cx.notify();
        let (client, id) = (self.review.read(cx).client.clone(), self.review.read(cx).id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_spawn(async move { client.send::<serde_json::Value>(&id, "refresh", json!({})) }).await;
            match done {
                // The graph is new: it's swapped in under you, and you stay where you were.
                Ok(answer) => {
                    let sha: String = answer["headSha"].as_str().unwrap_or("").chars().take(7).collect();
                    this.update(cx, |this, cx| {
                        this.refreshing = false;
                        this.review.update(cx, |r, cx| r.swap_refreshed(sha, cx));
                        cx.notify();
                    })
                    .ok();
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.refreshing = false;
                        this.say(String::new(), format!("Couldn't refresh: {error}"), 8, cx)
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    /// Says something for some seconds, from outside: what a refresh came to.
    pub fn tell(&mut self, text: String, secs: u64, cx: &mut Context<Self>) {
        self.say(String::new(), text, secs, cx)
    }

    /// A new release, once per version: how to update, and what's new.
    fn tell_release(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.review.read(cx).release.clone() else { return };
        // Told once per version, kept beside the trails; a screenshot run keeps nothing, so it always tells.
        let told = (!crate::ui::shot()).then(|| std::env::var_os("HOME")).flatten().map(|home| std::path::Path::new(&home).join(".bobby-desktop").join("release-told"));
        if told.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|v| v.trim() == release.version) {
            return;
        }
        if let Some(file) = &told {
            file.parent().map(std::fs::create_dir_all);
            std::fs::write(file, &release.version).ok();
        }
        let how = release.how.clone().unwrap_or_default();
        self.say_lines(format!("Bobby {} is out", release.version), vec![Line::muted(format!("Update with {how}, then start Bobby again."))], 15, cx);
        if let Some(toast) = self.toast.as_mut().filter(|_| !release.url.is_empty()) {
            toast.act = Some(("What's new".into(), ToastAct::Open(release.url.clone())));
        }
    }

    /// Shows a note in the corner for some seconds: a bold line, and more under it.
    /// The drift prompt's thought, parked: it replaces the note. Empty parks nothing.
    fn park_drift(&mut self, input: &Entity<InputState>, cx: &mut Context<Self>) {
        let note = input.read(cx).value().trim().to_string();
        self.toast = None;
        if !note.is_empty() {
            self.review.update(cx, |r, cx| {
                r.state.note = Some(note.clone());
                r.post("note", json!({ "note": note }), cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    fn say(&mut self, title: String, text: String, secs: u64, cx: &mut Context<Self>) {
        let lines = if text.is_empty() { Vec::new() } else { vec![Line::muted(text)] };
        self.say_lines(title, lines, secs, cx)
    }

    fn say_lines(&mut self, title: String, lines: Vec<Line>, secs: u64, cx: &mut Context<Self>) {
        self.toasts += 1;
        let id = self.toasts;
        self.toast = Some(Toast { id, title, lines, undo: false, act: None });
        cx.notify();
        // None stays till it's dismissed or replaced.
        if secs == 0 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(secs)).await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn flip(&mut self, key: &'static str, on: &'static str, off: &'static str, default: &'static str, cx: &mut Context<Self>) {
        self.review.update(cx, |r, cx| {
            let next = if r.setting(key, default) == on { off } else { on };
            r.save_settings(json!({ key: next }), cx);
        });
    }

    fn switch_view(&mut self, by: i32, cx: &mut Context<Self>) {
        self.review.update(cx, |r, cx| {
            let views: Vec<&str> = VIEWS.iter().map(|v| v.0).filter(|id| *id != "conversation" || !r.graph.pr.local()).collect();
            let at = views.iter().position(|id| *id == r.view).unwrap_or(0) as i32;
            let next = views[(at + by).rem_euclid(views.len() as i32) as usize];
            r.set_view(next, cx);
        });
    }

    fn set_view(&mut self, view: &'static str, cx: &mut Context<Self>) {
        self.review.update(cx, |r, cx| {
            if view != "conversation" || !r.graph.pr.local() {
                r.set_view(view, cx)
            }
        });
    }

    /// The code you're reading in the view you're in, if it shows any now.
    fn pane(&self, cx: &App) -> Option<Entity<code::CodePane>> {
        let review = self.review.read(cx);
        match review.view.as_str() {
            "diff" => self.diff.read(cx).pane(cx),
            "outline" if review.level > 0 => Some(self.outline.read(cx).pane()),
            "lens" if review.level > 0 => Some(self.lens.read(cx).pane()),
            "flow" if review.level > 0 => Some(self.flow.read(cx).pane()),
            _ => None,
        }
    }

    /// Runs `act` on the code you're reading; a view that isn't showing the page's code zooms in to it first.
    fn on_code(&mut self, window: &mut Window, cx: &mut Context<Self>, act: impl FnOnce(&mut code::CodePane, &str, &mut Window, &mut Context<code::CodePane>) + 'static) {
        let focus = self.review.read(cx).focus.clone();
        match self.pane(cx) {
            Some(pane) => pane.update(cx, |pane, cx| act(pane, &focus, window, cx)),
            None => {
                self.review.update(cx, |r, cx| {
                    if r.view == "conversation" {
                        r.set_view("diff", cx);
                    }
                    r.set_level(2, cx)
                });
                cx.defer_in(window, move |this, window, cx| {
                    if let Some(pane) = this.pane(cx) {
                        pane.update(cx, |pane, cx| act(pane, &focus, window, cx));
                    }
                });
            }
        }
    }

    /// j and k: along the walk; in Conversation, along the PR's thread.
    fn walk(&mut self, by: i32, cx: &mut Context<Self>) {
        if self.review.read(cx).view == "conversation" {
            return self.conversation.update(cx, |conversation, cx| conversation.step(by, cx));
        }
        self.review.update(cx, |r, cx| r.step(by, cx))
    }

    /// Where this review's trail is kept between sittings; nowhere for a screenshot run.
    fn trail_file(id: &str) -> Option<std::path::PathBuf> {
        // A screenshot run keeps no trail, unless told where (a test of the trail itself).
        let dir = match std::env::var_os("BOBBY_TRAILS") {
            Some(dir) => std::path::PathBuf::from(dir),
            None if crate::ui::shot() => return None,
            None => std::path::Path::new(&std::env::var_os("HOME")?).join(".bobby-desktop").join("trails"),
        };
        Some(dir.join(format!("{}.json", id.replace('/', "_"))))
    }

    fn save_trail(&self, cx: &App) {
        let Some(file) = Self::trail_file(&self.review.read(cx).id) else { return };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        std::fs::write(file, json!({ "back": self.back, "at": self.seen }).to_string()).ok();
    }

    /// The arrows, as the view you're in reads them.
    fn arrow(&mut self, dx: i32, dy: i32, cx: &mut Context<Self>) {
        let (view, level) = {
            let r = self.review.read(cx);
            (r.view.clone(), r.level)
        };
        let by = if dx != 0 { dx } else { dy };
        match view.as_str() {
            "diff" if level < 2 => {
                // With no file that way, an arrow does nothing.
                self.diff.update(cx, |diff, cx| diff.move_file(dx, dy, cx));
            }
            // Lens: ← → a dependency level over (along an edge, else the first page there); ↑ ↓ among the pages at
            // the same level; past the core change's own level, the next core. At the overview, core to core.
            "lens" => {
                let target = {
                    let r = self.review.read(cx);
                    match r.get(&r.focus) {
                        None => r.core_over(by),
                        Some(_) if level == 0 => r.core_over(by),
                        Some(placed) => {
                            let (levels, order) = (r.core_levels(placed.ci), r.core_placements(&r.graph.cores[placed.ci]).map(|pl| pl.id.clone()).filter(|id| r.walk_pos(id).is_some()).collect::<Vec<_>>());
                            let here = levels.get(&r.focus).copied().unwrap_or(0);
                            if dx != 0 {
                                let (up, down) = r.neighbours(&r.focus);
                                let along = if dx > 0 { down.first().map(|e| r.canonical(&e.to)) } else { up.first().map(|e| r.canonical(&e.from)) };
                                along.or_else(|| order.iter().find(|id| levels.get(*id) == Some(&(here + dx))).cloned())
                            } else {
                                let same: Vec<&String> = order.iter().filter(|id| levels.get(*id) == Some(&here)).collect();
                                let at = same.iter().position(|id| **id == r.focus).map(|at| at as i32 + dy);
                                at.filter(|at| *at >= 0).and_then(|at| same.get(at as usize)).map(|id| (*id).clone()).or_else(|| (here == 0).then(|| r.core_over(dy)).flatten())
                            }
                        }
                    }
                };
                if let Some(pid) = target {
                    self.review.update(cx, |r, cx| r.set_focus(&pid, None, cx));
                }
            }
            "flow" => self.flow.update(cx, |flow, cx| flow.move_by(dx, dy, cx)),
            // Outline: rows of the open core's tree. ← its parent, → its first child, ↑ ↓ the rows around it.
            "outline" => {
                let target = {
                    let r = self.review.read(cx);
                    let Some(placed) = r.get(&r.focus) else { return };
                    let tree = outline::tree_of(r, placed.ci);
                    let at = tree.iter().position(|row| r.canonical(&row.0) == r.focus);
                    at.and_then(|at| match (dx, dy) {
                        (-1, _) => tree[..at].iter().rev().find(|row| row.1 + 1 == tree[at].1),
                        (1, _) => tree.get(at + 1).filter(|row| row.1 == tree[at].1 + 1),
                        (_, -1) => at.checked_sub(1).and_then(|i| tree.get(i)),
                        _ => tree.get(at + 1),
                    })
                    .map(|row| r.canonical(&row.0))
                };
                // With nowhere to go that way, an arrow does nothing.
                if let Some(pid) = target {
                    self.review.update(cx, |r, cx| {
                        let level = r.level.max(1);
                        r.set_focus(&pid, Some(level), cx)
                    });
                }
            }
            // Conversation: ↑ ↓ step through it, as j and k do; ← → have nowhere to go.
            "conversation" => {
                if dy != 0 {
                    self.conversation.update(cx, |conversation, cx| conversation.step(dy, cx));
                }
            }
            _ => self.review.update(cx, |r, cx| r.step(by, cx)),
        }
    }

    /// Whether shift-← → go through where you've been: on Diff's canvas.
    fn trailed(&self, cx: &App) -> bool {
        let review = self.review.read(cx);
        review.view == "diff" && review.level < 2
    }

    /// Shift-← and shift-→: back to where you were, and forth again.
    fn trace(&mut self, back: bool, cx: &mut Context<Self>) {
        let (from, to) = if back { (&mut self.back, &mut self.forth) } else { (&mut self.forth, &mut self.back) };
        let known = |pid: &String, r: &Review| r.walk_pos(pid).is_some();
        let review = self.review.read(cx);
        let mut target = None;
        while let Some(pid) = from.pop() {
            if known(&pid, review) && pid != review.focus {
                target = Some(pid);
                break;
            }
        }
        match target {
            Some(pid) => {
                to.push(review.focus.clone());
                self.tracing = true;
                self.review.update(cx, |r, cx| r.set_focus(&pid, None, cx));
            }
            // Nowhere you've been that way: nothing.
            None => {}
        }
    }

    /// `N`: the next unresolved thread after the last one it went to (else the first at or after where you are), opened
    /// and flashed; an outdated one opens in Conversation. Wraps around.
    fn next_unresolved(&mut self, cx: &mut Context<Self>) {
        let target = {
            let r = self.review.read(cx);
            let shown = |path: &str| !r.file_pages(path).is_empty() || r.hunks_of(LOW).iter().any(|h| h.file == path);
            // (where in the walk, line, path, first comment's id, outdated)
            let mut open: Vec<(usize, u32, String, String, bool)> = r
                .threads()
                .iter()
                .map(|t| t[0])
                .filter(|c| !c.resolved && !c.pending && !c.file && shown(&c.path))
                .filter_map(|c| r.pid_at(&c.path, Some(c.line)).and_then(|pid| r.walk_pos(&pid).map(|at| (at, c.line, c.path.clone(), c.id.clone(), false))))
                .collect();
            open.sort();
            open.extend(r.graph.outdated.iter().filter(|o| !o.resolved && shown(&o.path)).map(|o| (usize::MAX, 0, o.path.clone(), o.id.clone(), true)));
            // Each in turn: the one after the last this went to; else the first from where you are.
            let last = self.last_thread.as_ref().and_then(|id| open.iter().position(|t| t.3 == *id));
            let here = r.walk_pos(&r.focus).unwrap_or(0);
            let next = match last {
                Some(at) => open.get((at + 1) % open.len()),
                None => open.iter().find(|t| !t.4 && t.0 >= here).or(open.first()),
            };
            next.cloned()
        };
        match target {
            Some((_, line, path, id, outdated)) => self.review.update(cx, |r, cx| {
                self.last_thread = Some(id.clone());
                if outdated {
                    r.conv_thread = Some(id);
                    return r.set_view("conversation", cx);
                }
                if r.view == "conversation" {
                    r.set_view("diff", cx);
                }
                r.reveal_thread = Some((id, std::time::Instant::now()));
                r.go_to_line(&path, Some(line), 2, cx)
            }),
            None => self.say(String::new(), "No unresolved threads: every GitHub thread here is resolved.".into(), 4, cx),
        }
    }

    // ── Top bar ─────────────────────────────────────────────────────────────────────────────────────────────────────

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let review = self.review.read(cx);
        let pr = &review.graph.pr;
        let title = if pr.local() {
            format!("⎇ {} → {} · {}", pr.branch.clone().unwrap_or_default(), pr.base_ref.clone().unwrap_or_default(), pr.title)
        } else if let Some(commit) = pr.commit.as_ref().filter(|c| c.from.is_none()) {
            format!("#{} · {} {}", pr.number, &commit.sha[..commit.sha.len().min(7)], commit.subject)
        } else if pr.commit.is_some() {
            format!("#{} · {}", pr.number, pr.title)
        } else {
            format!("#{} {}", pr.number, pr.title)
        };
        // A commit or range shows the commit, or "#N · title": the PR's own name, on hover.
        let whole = (!pr.local() && pr.commit.is_some()).then(|| SharedString::from(format!("#{} {}", pr.number, pr.title)));
        // On GitHub: the PR, or the commit or range of it you're reading.
        let link = (!pr.local() && !pr.url.is_empty()).then(|| match &pr.commit {
            Some(commit) => format!("{}/changes/{}{}", pr.url, commit.from.as_ref().map(|from| format!("{from}..")).unwrap_or_default(), commit.sha),
            None => pr.url.clone(),
        });
        // Everything said on the PR's files: GitHub's comments, your drafts, your notes.
        let said = {
            let on = |path: &str| path.is_empty() || !review.file_pages(path).is_empty();
            review.graph.discussion.iter().filter(|c| on(&c.path)).count() + review.state.comments.iter().filter(|c| on(&c.path)).count() + review.state.notes.iter().filter(|n| n.path.as_deref().is_none_or(on)).count()
        };
        let comments_open = review.setting("comments", "open") == "open";
        let progress = review.progress();
        let core = review.get(&review.focus).map(|p| (p.ci, review.core_progress(p.ci)));
        let raised = l.raised;
        // The bars give way first when the bar is crowded: a narrow window, a PR with many pills.
        let bar = move |w: f32, done: usize, total: usize, fill: Hsla| div().flex_shrink(1.).min_w(px(w / 4.)).w(px(w)).h(px(4.)).rounded(px(2.)).bg(raised).child(div().h_full().rounded(px(2.)).bg(fill).w(relative(if total == 0 { 1. } else { done as f32 / total as f32 })));
        let update = review.update.clone();
        let drafts = review.ready_drafts().len();
        let unresolved = review.unresolved();
        let current = review.view.clone();
        let local = pr.local();
        let on = |key: &str, default: &str, value: &str| review.setting(key, default) == value;
        let toggles = [
            ("tests", gpui_kit::assets::IconName::FlaskConical, on("tests", "hide", "show"), "Test files, in every view"),
            ("generated", gpui_kit::assets::IconName::WandSparkles, on("generated", "hide", "show"), "Generated files (openapi specs, __generated__/, @generated, DO NOT EDIT…)"),
            ("untouched", gpui_kit::assets::IconName::CircleDashed, !on("untouched", "hide", "hide"), "Unchanged code the changes rely on or affect"),
        ];
        let tree_shown = !on("fileTree", "show", "hide");
        let notes = review.state.notes.len();
        let views: Vec<(&'static str, SharedString, bool, SharedString)> = VIEWS.iter().filter(|v| v.0 != "conversation" || !local).map(|(id, name, hint)| (*id, SharedString::from(*name), current == *id, SharedString::from(*hint))).collect();
        let model = self.review.clone();
        let icon = |id: &'static str, icon: gpui_kit::assets::IconName, lit: bool, tip: String| Button::new(id).ghost().small().icon(Icon::new(icon)).tooltip(tip).when(!lit, |b| b.opacity(0.45));
        h_flex()
            .h(px(51.))
            .flex_none()
            .pl(px(84.)) // clear of the window's buttons
            .pr(px(20.))
            .gap(px(10.))
            .border_b_1()
            .border_color(l.line_soft)
            .bg(l.bg)
            .child(
                div()
                    .id("home")
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.bobby.update(cx, |bobby, cx| bobby.go_home(window, cx)).ok();
                    }))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(img(format!("{}/bobby.svg", review.client.base())).size(px(22.)).flex_none())
                    .child("bobby"),
            )
            .child(div().id("pr-title").flex_1().min_w_0().truncate().text_color(l.muted).child(title).when_some(link, |title, link| title.cursor_pointer().hover(|t| t.text_color(l.text)).on_click(move |_, _, cx| cx.open_url(&link))).when_some(whole, |title, whole| title.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(whole.clone()).build(window, cx))))
            .when(review.llm == "pending", |bar| bar.child(div().id("llm").child(pill("Claude is organising…", false, &l)).tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("The static tree is usable now").build(window, cx))))
            .when(review.llm != "pending" && review.tree_offered(), |bar| {
                let key = keys::ACTIONS.iter().find(|a| a.id == "switchTree").and_then(|a| keys::keys_of(&review.settings, a).into_iter().next()).map(|k| keys::key_name(&k)).unwrap_or_default();
                bar.child(div().id("tree").cursor_pointer().child(pill(format!("Smarter tree ready · {key}"), true, &l)).on_click(cx.listener(|this, _, _, cx| this.review.update(cx, |r, cx| r.switch_tree(cx)))))
            })
            .children(review.release.clone().map(|release| {
                let tip = format!("Bobby {} is out. Update with: {}", release.version, release.how.clone().unwrap_or_default());
                div().id("release").cursor_pointer().child(pill(format!("Update · {}", release.version), false, &l)).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)).on_click(move |_, _, cx| cx.open_url(&release.url))
            }))
            .children(update.map(|update| {
                let what = match update.detail.as_str() {
                    "new commits" => "New commits",
                    "changed files" => "Files changed",
                    "stack changed" => "Stack changed",
                    _ => "Base changed",
                };
                let (text, tip, signal) = if !update.refresh {
                    ("Branch switched".to_string(), update.detail.clone(), false)
                } else if self.refreshing {
                    ("Refreshing…".to_string(), String::new(), !update.same)
                } else if update.same {
                    ("Restacked · same changes".to_string(), "The PR was rebased or restacked, but its own changes are the same: nothing new to review. Refresh to move to it; your marks all stay.".to_string(), false)
                } else {
                    (format!("{what} · Refresh"), format!("{}: refresh to review them", update.detail), true)
                };
                let live = update.refresh && !self.refreshing;
                div()
                    .id("refresh")
                    .child(pill(text, signal, &l))
                    .when(!tip.is_empty(), |pill| pill.tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)))
                    .when(live, |pill| pill.cursor_pointer().on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx))))
            }))
            .children(review.servers.iter().filter_map(|server| {
                let (title, id) = (server["title"].as_str().unwrap_or("").to_string(), server["id"].as_str().unwrap_or("").to_string());
                let (text, act, signal) = match server["state"].as_str().unwrap_or("") {
                    "consent" => (format!("{title} types · set up?"), Some("install"), true),
                    "missing" => (format!("{title} types · needs setup"), Some("install"), false),
                    "installing" => (format!("Installing {title} types…"), None, false),
                    "pending" => (format!("{title} types loading…"), None, false),
                    "failed" => (format!("{title} types off"), Some("check"), false),
                    _ => return None,
                };
                let model = self.review.clone();
                Some(div().id(SharedString::from(format!("server:{id}"))).when(act.is_some(), |chip| chip.cursor_pointer()).child(pill(text, signal, &l)).on_click(move |_, window, cx| {
                    if act.is_some() {
                        dialogs::server_card(model.clone(), id.clone(), window, cx);
                    }
                }))
            }))
            .children(review.since.clone().map(|since| {
                div().id("since").cursor_pointer().flex_shrink(1.).min_w(px(80.)).child(pill(format!("Since your review · {} commit{}", since.commits, if since.commits == 1 { "" } else { "s" }), false, &l).flex_shrink(1.).min_w_0().truncate()).on_click(cx.listener(|this, _, window, cx| dialogs::open_since(&this.review, &this.bobby, window, cx)))
            }))
            .children(core.map(|(ci, (done, total))| h_flex().flex_none().gap(px(8.)).text_size(px(13.)).text_color(l.muted).child(format!("core {}", ci + 1)).child(bar(56., done, total, l.muted)).child(format!("{done}/{total}"))))
            .child(bar(140., progress.done, progress.total, l.signal))
            .child(div().flex_none().text_size(px(13.)).text_color(l.muted).child(if progress.mins > 0 && progress.done < progress.total { format!("{}/{} · ~{}m", progress.done, progress.total, progress.mins) } else { format!("{}/{}", progress.done, progress.total) }))
            .child(div().relative().flex_none().child(seg("views", views, &l, move |id, _, cx| model.update(cx, |r, cx| r.set_view(id, cx)))).child(spot(2)))
            .when(drafts > 0, |bar| bar.child(div().id("drafts").cursor_pointer().child(pill(format!("{drafts} draft{} · {}", if drafts == 1 { "" } else { "s" }, keys::cap(&review.settings, "submit")), true, &l)).on_click(cx.listener(|this, _, window, cx| dialogs::Submit::open(this.review.clone(), window, cx)))))
            .when(said > 0, |bar| {
                let tip = format!("{said} comment{}. {} every comment in the PR", if said == 1 { "" } else { "s" }, if comments_open { "Collapse" } else { "Show" });
                bar.child(div().id("comments").cursor_pointer().child(pill(format!("◂ {said}"), comments_open, &l)).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)).on_click(cx.listener(|this, _, _, cx| this.flip("comments", "collapsed", "open", "open", cx))))
            })
            .when(unresolved > 0, |bar| bar.child(div().id("unresolved").cursor_pointer().child(pill(format!("{unresolved} unresolved"), false, &l)).on_click(cx.listener(|this, _, _, cx| this.next_unresolved(cx)))))
            .child(h_flex().flex_none().gap(px(2.)).children(toggles.into_iter().map(|(key, glyph, shown, what)| {
                icon(key, glyph, shown, format!("{what}: {}. Click to {}", if shown { "shown" } else { "hidden" }, if shown { "hide" } else { "show" })).on_click(cx.listener(move |this, _, _, cx| match key {
                    "tests" => this.flip("tests", "show", "hide", "hide", cx),
                    "generated" => this.flip("generated", "show", "hide", "hide", cx),
                    _ => this.flip("untouched", "hide", "show", "hide", cx),
                }))
            })))
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(2.))
                    .child(icon("notes", gpui_kit::assets::IconName::Pencil, true, if notes > 0 { format!("Your {notes} private note{}. Never posted to GitHub.", if notes == 1 { "" } else { "s" }) } else { "Your private notes. Never posted to GitHub.".to_string() }).on_click(cx.listener(|this, _, window, cx| dialogs::Notes::open(this.review.clone(), window, cx))))
                    .child(self.agent_pill(cx))
                    .child(icon("tree", gpui_kit::assets::IconName::PanelRight, tree_shown, if tree_shown { "File tree shown. Click to hide".into() } else { "File tree hidden. Click to show".into() }).on_click(cx.listener(|this, _, _, cx| this.flip("fileTree", "hide", "show", "show", cx))))
                    .child(icon("settings", gpui_kit::assets::IconName::Settings, true, "Settings".into()).on_click(cx.listener(|this, _, window, cx| dialogs::Settings::open(this.review.clone(), window, cx)))),
            )
    }

    // ── Where you are ───────────────────────────────────────────────────────────────────────────────────────────────

    /// Map's crumb bar: the PR, then the layers down to the one shown; the slider from before to after (inline), a way
    /// to draw it again, the layout switch, and the layers as a meter.
    fn map_crumb_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let review = self.review.read(cx);
        let pr = &review.graph.pr;
        let split = review.setting("diffLayout", "split") == "split";
        let m = self.map.read(cx);
        let (layer, t, slider, data) = (m.layer, m.t, m.slider.clone(), m.data.clone().unwrap_or_default());
        use gpui_kit::component::{Disableable as _, Selectable as _};
        let model = self.review.clone();
        let mut bar = h_flex().min_h(px(42.)).flex_none().px(px(20.)).gap(px(10.)).border_b_1().border_color(l.line_soft).text_size(px(13.));
        bar = bar.child(div().text_color(l.muted).child(if pr.local() { format!("{} ⎇ {}", pr.repo, pr.branch.clone().unwrap_or_default()) } else { format!("{} #{}", pr.repo, pr.number) }));
        let Some(map) = data.map.clone().filter(|m| !m.layers.is_empty()) else {
            return bar.child(div().text_color(l.faint).child("›")).child(div().font_weight(FontWeight::SEMIBOLD).child("Map")).into_any_element();
        };
        let n = map.layers.len();
        for (i, x) in map.layers.iter().enumerate().take(layer + 1) {
            let about = x.about.clone();
            bar = bar.child(div().flex_none().text_color(l.faint).child("›")).child(
                div()
                    .id(("mlayer", i))
                    .max_w(px(260.))
                    .truncate()
                    .cursor_pointer()
                    .text_color(if i == layer { l.text } else { l.muted })
                    .when(i == layer, |c| c.font_weight(FontWeight::SEMIBOLD))
                    .hover(|c| c.text_color(l.text))
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(about.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.map.update(cx, |m, cx| m.to_layer(i, cx))))
                    .child(x.name.clone()),
            );
        }
        let when = format!("Drawn by Claude {}{}. Click to draw it again", crate::api::local_time(&map.at), map.cost.map(|c| format!(", ${c:.2}")).unwrap_or_default());
        bar.child(div().flex_1())
            .when(!split, |bar| {
                bar.child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("mbefore").xsmall().ghost().label("Before").selected(t < 0.5).on_click(cx.listener(|this, _, window, cx| this.map.update(cx, |m, cx| m.slide(0., window, cx)))))
                        .child(div().w(px(120.)).child(gpui_kit::component::slider::Slider::new(&slider)))
                        .child(Button::new("mafter").xsmall().ghost().label("After").selected(t >= 0.5).on_click(cx.listener(|this, _, window, cx| this.map.update(cx, |m, cx| m.slide(1., window, cx))))),
                )
            })
            .child(Button::new("mredraw").xsmall().ghost().label("Redraw").disabled(data.running).tooltip(when).on_click(cx.listener(|this, _, _, cx| this.map.update(cx, |m, cx| m.draw(cx)))))
            .when(n > 1, |bar| {
                bar.child(
                    h_flex()
                        .flex_none()
                        .gap(px(10.))
                        .child(div().text_color(l.muted).child(format!("Layer {} of {n}", layer + 1)))
                        .child(h_flex().gap(px(3.)).children(map.layers.iter().enumerate().map(|(i, x)| {
                            let (name, about) = (x.name.clone(), x.about.clone());
                            div()
                                .id(("mlevel", i))
                                .w(px(16.))
                                .h(px(4.))
                                .rounded(px(1.))
                                .cursor_pointer()
                                .bg(if i <= layer { l.signal } else { l.raised })
                                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(format!("{name}: {about}")).build(window, cx))
                                .on_click(cx.listener(move |this, _, _, cx| this.map.update(cx, |m, cx| m.to_layer(i, cx))))
                        }))),
                )
            })
            .child(seg("layout", vec![("inline", "Inline".into(), !split, "Before and after: inline on a slider, or side by side (l)".into()), ("split", "Split".into(), split, "Before and after: inline on a slider, or side by side (l)".into())], &l, move |value, _, cx| model.update(cx, |r, cx| r.save_settings(json!({ "diffLayout": *value }), cx))))
            .into_any_element()
    }

    fn crumb_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.review.read(cx).view == "map" {
            return self.map_crumb_bar(cx);
        }
        let l = look(cx);
        let review = self.review.read(cx);
        let pr = &review.graph.pr;
        // Each crumb: the level it goes to, a mark before it, and what it says.
        let mut crumbs: Vec<(u8, Option<AnyElement>, String, bool)> = vec![(0, None, if pr.local() { format!("{} ⎇ {}", pr.repo, pr.branch.clone().unwrap_or_default()) } else { format!("{} #{}", pr.repo, pr.number) }, false)];
        // The commits under review: click to choose others.
        let range = match (review.span(), &pr.commit) {
            (Some((lo, hi)), _) => Some(dialogs::range_text(&review.commits[lo].sha, &review.commits[hi].sha)),
            (None, Some(commit)) => Some(dialogs::range_text(commit.from.as_deref().unwrap_or(&commit.sha), &commit.sha)),
            _ => None,
        };
        if let (false, Some(range)) = (pr.local(), range) {
            crumbs.push((9, None, range, true));
        }
        match review.get(&review.focus) {
            Some(placed) => {
                crumbs.push((1, None, format!("{} · {}", placed.ci + 1, review.graph.cores[placed.ci].title), false));
                let change = review.node_of(&review.focus).is_some_and(GNode::is_change);
                crumbs.push((2, Some(glyph(placed.pl.band, change, &l)), placed.pl.title.clone(), false));
            }
            None => crumbs.push((1, None, if review.focus == LOW { "Low-signal changes".into() } else { "End".into() }, false)),
        }
        let level = review.level;
        let split = review.setting("diffLayout", "split") == "split";
        let model = self.review.clone();
        let mut bar = h_flex().min_h(px(42.)).flex_none().px(px(20.)).gap(px(10.)).border_b_1().border_color(l.line_soft).text_size(px(13.));
        // In a stack: where this PR is in it, and the PRs to either side.
        if let Some(stack) = review.stack.clone() {
            let layers = stack["layers"].as_array().cloned().unwrap_or_default();
            let at = stack["at"].as_u64().unwrap_or(0) as usize;
            let arrow = |glyph: &'static str, to: Option<serde_json::Value>, what: &'static str, cx: &Context<Self>| {
                let tip = to.as_ref().map(|layer| format!("The PR {what}: #{} {}", layer["number"], layer["title"].as_str().unwrap_or(""))).unwrap_or_default();
                div().id(what).flex_none().px(px(2.)).when(to.is_none(), |a| a.opacity(0.)).when(to.is_some(), |a| a.cursor_pointer().hover(|a| a.text_color(l.text)).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))).text_color(l.muted).child(glyph).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(layer) = &to {
                        dialogs::open_layer(layer, &this.bobby, window, cx);
                    }
                }))
            };
            bar = bar
                .child(arrow("‹", at.checked_sub(1).and_then(|i| layers.get(i)).cloned(), "below", cx))
                .child(div().id("stack").flex_none().cursor_pointer().text_color(l.muted).hover(|b| b.text_color(l.text)).child(format!("Stack {}/{}", at + 1, layers.len())).on_click(cx.listener(|this, _, window, cx| dialogs::open_stack(this.review.clone(), this.bobby.clone(), window, cx))))
                .child(arrow("›", layers.get(at + 1).cloned(), "above", cx))
                .child(div().flex_none().text_color(l.faint).child("·"));
        }
        for (i, (to, mark, text, mono)) in crumbs.into_iter().enumerate() {
            if i > 0 {
                bar = bar.child(div().flex_none().text_color(l.faint).child("›"));
            }
            let here = to == level && !mono;
            bar = bar.child(
                h_flex()
                    .id(("crumb", i))
                    .gap(px(6.))
                    .max_w(px(360.))
                    .cursor_pointer()
                    .text_color(if here { l.text } else { l.muted })
                    .when(here, |c| c.font_weight(FontWeight::SEMIBOLD))
                    .when(mono, |c| c.font_family(l.mono.clone()).text_size(px(12.)))
                    .hover(|c| c.text_color(l.text))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if to == 9 {
                            return dialogs::Commits::open(this.review.clone(), this.bobby.clone(), window, cx);
                        }
                        this.review.update(cx, |r, cx| r.set_level(to, cx))
                    }))
                    .children(mark)
                    .child(div().truncate().child(text)),
            );
        }
        bar.child(div().flex_1())
            .children(review.state.note.clone().filter(|note| !note.trim().is_empty()).map(|note| {
                let short: String = note.chars().take(48).collect();
                div().id("parked").flex_none().max_w(px(320.)).truncate().cursor_pointer().text_color(l.muted).child(format!("📌 {short}{}", if note.chars().count() > 48 { "…" } else { "" })).on_click(cx.listener(|this, _, window, cx| dialogs::Park::open(this.review.clone(), window, cx)))
            }))
            .child(
                h_flex()
                    .id("level")
                    .flex_none()
                    .gap(px(10.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.review.update(cx, |r, cx| r.set_level((level + 1) % 3, cx))))
                    .child(div().w(px(64.)).text_right().text_color(l.muted).child(LEVELS[level as usize]))
                    .child(h_flex().gap(px(3.)).children((0..3u8).map(|i| div().w(px(16.)).h(px(4.)).rounded(px(1.)).bg(if i <= level { l.signal } else { l.raised })))),
            )
            .child(seg("layout", vec![("inline", "Inline".into(), !split, "Diff layout for every file (l)".into()), ("split", "Split".into(), split, "Diff layout for every file (l)".into())], &l, move |value, _, cx| model.update(cx, |r, cx| r.save_settings(json!({ "diffLayout": *value }), cx))))
            .into_any_element()
    }

    // ── File tree ───────────────────────────────────────────────────────────────────────────────────────────────────

    fn file_tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let review = self.review.read(cx);
        let filter = self.filter.read(cx).value().to_lowercase();
        let all = review.walk_files();
        let total = all.len();
        let files: Vec<String> = all.into_iter().filter(|p| filter.is_empty() || p.to_lowercase().contains(&filter)).collect();
        let right = review.setting("fileTreeSide", "right") == "right";
        let mut root = Folder::default();
        for path in &files {
            let mut folder = &mut root;
            let mut parts: Vec<&str> = path.split('/').collect();
            let name = parts.pop().unwrap_or(path);
            for part in parts {
                folder = folder.folders.entry(part.to_string()).or_default();
            }
            folder.files.push((name.to_string(), path.clone()));
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        self.tree_rows.borrow_mut().clear();
        *self.tree_levels.borrow_mut() = {
            let review = self.review.read(cx);
            review.get(&review.focus).map(|p| review.core_levels(p.ci)).unwrap_or_default()
        };
        self.folder_rows(&root, 0, "", &mut rows, &l, cx);
        // The file you're on, in sight: when you move to another.
        let current = {
            let review = self.review.read(cx);
            review.node_of(&review.focus).map(|n| n.path().to_string()).unwrap_or_default()
        };
        if *self.tree_at.borrow() != current {
            let row = SharedString::from(format!("file:{current}"));
            if let Some(at) = self.tree_rows.borrow().iter().position(|id| *id == row) {
                self.tree_scroll.scroll_to_item(at);
            }
            *self.tree_at.borrow_mut() = current;
        }
        v_flex()
            .w(px(290.))
            .flex_none()
            .h_full()
            .when(right, |tree| tree.border_l_1())
            .when(!right, |tree| tree.border_r_1())
            .border_color(l.line_soft)
            .bg(l.bg)
            .child(
                h_flex()
                    .h(px(42.))
                    .flex_none()
                    .gap(px(8.))
                    .px(px(10.))
                    .border_b_1()
                    .border_color(l.line_soft)
                    .child(div().flex_1().child(Input::new(&self.filter).small()))
                    .child(div().flex_none().text_size(px(12.)).text_color(l.muted).child(format!("{total} file{}", if total == 1 { "" } else { "s" })))
                    .child(div().id("side").flex_none().cursor_pointer().text_color(l.faint).hover(|b| b.text_color(l.text)).child("⇄").on_click(cx.listener(|this, _, _, cx| this.flip("fileTreeSide", "left", "right", "right", cx)))),
            )
            .child(v_flex().id("files").flex_1().min_h_0().py(px(6.)).overflow_y_scroll().track_scroll(&self.tree_scroll).font_family(l.mono.clone()).text_size(px(12.5)).children(rows).when(files.is_empty(), |list| list.child(div().p_3().text_color(l.muted).child("No files match"))))
    }

    fn folder_rows(&self, folder: &Folder, depth: usize, under: &str, rows: &mut Vec<AnyElement>, l: &Look, cx: &mut Context<Self>) {
        let here = {
            let review = self.review.read(cx);
            review.node_of(&review.focus).map(|n| n.path().to_string())
        };
        let indent = px(10. + 14. * depth as f32);
        for (name, sub) in &folder.folders {
            // A chain of folders with nothing else in them reads as one row: a/b/c.
            let (mut label, mut at) = (name.clone(), sub);
            while at.files.is_empty() && at.folders.len() == 1 {
                let (next, inner) = at.folders.iter().next().unwrap();
                label = format!("{label}/{next}");
                at = inner;
            }
            // A folder is known by its whole path; the one you're in is always open.
            let key = if under.is_empty() { label.clone() } else { format!("{under}/{label}") };
            let shut = self.closed.contains(&key) && !here.as_ref().is_some_and(|path| path.starts_with(&format!("{key}/")));
            fn count(f: &Folder) -> usize {
                f.files.len() + f.folders.values().map(count).sum::<usize>()
            }
            let toggle = key.clone();
            self.tree_rows.borrow_mut().push(SharedString::from(format!("dir:{key}")));
            rows.push(
                h_flex()
                    .id(SharedString::from(format!("dir:{key}")))
                    .h(px(24.))
                    .pl(indent)
                    .pr(px(10.))
                    .gap(px(8.))
                    .text_color(l.muted)
                    .cursor_pointer()
                    .hover(|row| row.text_color(l.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.closed.remove(&toggle) {
                            this.closed.insert(toggle.clone());
                        }
                        cx.notify();
                    }))
                    .child(div().text_size(px(9.)).child(if shut { "▸" } else { "▾" }))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .when(shut, |row| row.child(div().flex_none().text_size(px(11.)).text_color(l.faint).child(count(at).to_string())))
                    .into_any_element(),
            );
            if !shut {
                self.folder_rows(at, depth + 1, &key, rows, l, cx);
            }
        }
        let review = self.review.read(cx);
        let current = review.node_of(&review.focus).map(|n| n.path().to_string());
        let here_core = review.get(&review.focus).map(|p| p.ci);
        let mut files: Vec<&(String, String)> = folder.files.iter().collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in files {
            let pages = review.file_pages(path);
            let core = pages.iter().any(|p| review.get(p).is_some_and(|x| x.pl.band == Band::Core));
            let change = pages.iter().any(|p| review.node_of(p).is_some_and(GNode::is_change));
            // How far the file is from the core changes: the band of its most central page, as a level.
            // Within the core you're in when the file is in it (its repeats there count); else by its own core, faint.
            let levels = self.tree_levels.borrow();
            let path_of = |pid: &str| review.node_of(pid).map(|n| n.path().to_string());
            let in_core = here_core.map(|ci| review.core_placements(&review.graph.cores[ci]).filter(|pl| path_of(&pl.id).as_deref() == Some(path.as_str())).filter_map(|pl| levels.get(&pl.id).copied()).min_by_key(|l| (l.abs(), -*l))).unwrap_or(None);
            let other = in_core.is_none();
            let level = in_core.unwrap_or_else(|| pages.iter().filter_map(|p| review.get(p)).map(|p| p.pl.band.index() as i32 - 2).min_by_key(|l| l.abs()).unwrap_or(0));
            let (mut added, mut removed) = (0, 0);
            for pid in &pages {
                let (a, d) = review.stat(pid);
                added += a;
                removed += d;
            }
            let read = review.is_file_read(path);
            // What's been said on it: GitHub's comments, your drafts, your notes.
            let talk = review.graph.discussion.iter().filter(|c| &c.path == path).count() + review.state.comments.iter().filter(|c| &c.path == path).count() + review.state.notes.iter().filter(|n| n.path.as_ref() == Some(path)).count();
            let here = current.as_deref() == Some(path.as_str());
            let (open_path, mark_path) = (path.clone(), path.clone());
            let group = SharedString::from(format!("file:{path}"));
            self.tree_rows.borrow_mut().push(group.clone());
            rows.push(
                h_flex()
                    .id(group.clone())
                    .group(group.clone())
                    .h(px(26.))
                    .pl(indent)
                    .pr(px(10.))
                    .gap(px(8.))
                    .cursor_pointer()
                    .when(here, |row| row.bg(l.signal_soft).border_l_2().border_color(l.signal))
                    .hover(|row| row.bg(l.raised))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        // A double click fits the file to the stage, in Diff; elsewhere it opens its page.
                        if event.click_count() >= 2 {
                            let diff = this.review.read(cx).view == "diff" && this.review.read(cx).level < 2;
                            return if diff { this.diff.update(cx, |diff, cx| diff.fit_now(cx)) } else { this.review.update(cx, |r, cx| r.set_level(2, cx)) };
                        }
                        this.review.update(cx, |r, cx| {
                            let pages = r.file_pages(&open_path);
                            let page = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first()).cloned();
                            if let Some(page) = page {
                                let level = r.level.max(1);
                                r.set_focus(&page, Some(level), cx);
                            }
                        })
                    }))
                    .child(glyph(if core { Band::Core } else { Band::UpChanged }, change, l))
                    .child(div().flex_1().min_w_0().truncate().when(read, |n| n.text_color(l.faint)).child(name.clone()))
                    .child(div().id(SharedString::from(format!("level:{path}"))).flex_none().px(px(3.)).rounded(px(2.)).border_1().border_color(l.line).text_size(px(10.)).text_color(if other { l.faint } else { l.muted }).when(other, |tag| tag.opacity(0.6)).child(format!("L{level}")).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(if other { "Its level in another core: it isn't part of the one you're in" } else { "How far it is from this core's change: 0 the change, + what it affects, − what it relies on" }).build(window, cx)))
                    .when(talk > 0, |row| row.child(div().flex_none().text_size(px(11.)).text_color(l.muted).child(format!("◂ {talk}"))))
                    .when(change, |row| row.child(h_flex().flex_none().gap(px(5.)).child(div().text_color(l.ok).child(format!("+{added}"))).child(div().text_color(l.risk).child(format!("−{removed}")))))
                    .child(
                        div()
                            .id(SharedString::from(format!("viewed:{path}")))
                            .flex_none()
                            .size(px(14.))
                            .rounded(px(2.))
                            .border_1()
                            .border_color(if read { l.ok } else { l.muted })
                            .when(read, |b| b.bg(l.ok))
                            .when(!read, |b| b.opacity(0.).group_hover(group, |b| b.opacity(1.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.))
                            .text_color(l.bg)
                            .when(read, |b| b.child("✓"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.review.update(cx, |r, cx| r.mark_file(&mark_path, cx))
                            })),
                    )
                    .into_any_element(),
            );
        }
    }

    /// The keys worth knowing where you are, as the web app's footer lists them.
    fn key_hints(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let review = self.review.read(cx);
        let diff = review.view == "diff";
        // Each hint: the actions it's for, and what they do. Shown in your keys; gone when one of them has none.
        let mut hints: Vec<(&[&str], &str)> = match review.level {
            0 => vec![(&["next", "prev"], "step"), (&["zoomIn"], "open core"), (&["nextView"], "switch view")],
            1 => vec![
                (&["next", "prev"], "step"),
                (&["focus"], "focus"),
                (&["fit"], "fit"),
                (&["fullScreen"], "details"),
                (&["flag"], "flag for later"),
                (&["reviewed"], "looks good →"),
                (&["comment"], "comment"),
                (&["expand"], "open / more"),
                (&["zoomOut"], "overview"),
            ],
            _ => vec![
                (&["next", "prev"], "next / back"),
                (&["fullScreen"], "back"),
                (&["reviewed"], "looks good →"),
                (&["flag"], "flag"),
                (&["comment"], "comment"),
                (&["expand"], "open / more"),
                (&["park"], "park a thought"),
                (&["zoomOut"], "zoom out"),
            ],
        };
        if diff && review.level < 2 {
            hints.insert(1, (&["back", "forth"], "back / forth"));
        }
        let cap = |id: &str| keys::cap(&review.settings, id);
        // Fading: a hint goes once each of its keys has been used five times. Counts from before keys could be
        // changed were kept by the key's name.
        let legacy = |id: &str| match id {
            "next" => "j",
            "prev" => "k",
            "zoomIn" => "enter",
            "zoomOut" => "esc",
            "nextView" => "v",
            "focus" => "f",
            "fullScreen" => "g",
            "flag" => "x",
            "reviewed" => "a",
            "comment" => "c",
            "expand" => "e",
            "park" => "p",
            _ => "",
        };
        let uses = |id: &str| review.settings.get("hintUses").and_then(|u| u.get(id)).and_then(|n| n.as_u64()).unwrap_or(0);
        let used = |id: &str| uses(id).max(uses(legacy(id)));
        let mode = review.setting("hints", "fade");
        hints.retain(|h| h.0.iter().all(|id| !cap(id).is_empty()) && (mode == "always" || (mode == "fade" && h.0.iter().any(|id| used(id) < 5))));
        let mut shown: Vec<(Vec<String>, &str)> = if mode == "never" { Vec::new() } else { hints.into_iter().map(|h| (h.0.iter().map(|id| cap(id)).collect(), h.1)).collect() };
        shown.push((vec![cap("help")], if mode == "never" { "keys" } else { "all keys" }));
        if mode != "never" {
            shown.push((vec!["⌘K".into()], "commands"));
        }
        let hints = shown;
        h_flex().min_h(px(36.)).flex_none().px(px(20.)).gap(px(18.)).border_t_1().border_color(l.line_soft).text_size(px(12.)).text_color(l.faint).overflow_hidden().children(hints.into_iter().map(|(keys, what)| {
            h_flex().flex_none().gap(px(4.)).children(keys.into_iter().map(|key| kbd(key, &l))).child(div().pl(px(2.)).child(what))
        }))
        .children(self.news.filter(|news| dialogs::unseen_news(review).is_some_and(|unseen| unseen.0 == news.0)).map(|news| {
            // At the far right, as the web's .newchip: a dot, then what's new.
            let chip = h_flex().gap(px(6.)).px(px(9.)).py(px(2.)).rounded_full().border_1().border_color(l.signal).text_color(l.signal).text_size(px(12.)).hover(|chip| chip.bg(l.signal_soft)).child(div().size(px(6.)).rounded_full().bg(l.signal)).child(format!("New · {}", news.1));
            div().id("news").relative().ml_auto().flex_none().cursor_pointer().child(chip).child(spot(4)).tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("What's new").build(window, cx)).on_click(cx.listener(move |this, _, _, cx| this.review.update(cx, |_, cx| cx.emit(Changed::News))))
        }))
    }
}

impl Render for ReviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // When what held the keyboard goes away (a composer saved, a reply sent), the review takes it back: its
        // keys must never go dead.
        if window.focused(cx).is_none() {
            self.focus_handle.focus(window, cx);
        }
        // Nor when what holds it is no longer drawn: the code of a page's details you'd clicked into keeps the focus
        // after f, d or g take you back to the canvas, and the keys went to nothing until you clicked the code again.
        // A dialog or sheet holds it outside the review by right; anything else outside it, two draws running, is gone.
        let held_apart = gpui_kit::component::WindowExt::has_active_dialog(window, cx) || gpui_kit::component::WindowExt::has_active_sheet(window, cx);
        let outside = window.focused(cx).filter(|_| !held_apart && !self.focus_handle.contains_focused(window, cx));
        match (outside, self.stray.take()) {
            (Some(now), Some(before)) if now == before => self.focus_handle.focus(window, cx),
            (Some(now), _) => {
                self.stray = Some(now);
                window.request_animation_frame();
            }
            (None, _) => {}
        }
        let l = look(cx);
        let review = self.review.read(cx);
        crate::frames::scene(|| if review.view == "map" { "map".to_string() } else { format!("{} L{}", review.view, review.level) });
        // Conversation is a view apart: the PR's thread, not the walk, so no tree of the walk's files beside it.
        let tree = review.setting("fileTree", "show") != "hide" && review.view != "conversation";
        let right = review.setting("fileTreeSide", "right") == "right";
        let view = match review.view.as_str() {
            "diff" => self.diff.clone().into_any_element(),
            "outline" => self.outline.clone().into_any_element(),
            "lens" => self.lens.clone().into_any_element(),
            "conversation" => self.conversation.clone().into_any_element(),
            "map" => self.map.clone().into_any_element(),
            "flow" => self.flow.clone().into_any_element(),
            other => code::empty(format!("The {other} view isn't built yet."), cx).into_any_element(),
        };
        v_flex()
            .size_full()
            .key_context("Review")
            .track_focus(&self.focus_handle)
            // Any click or scroll in the window says you're here, whatever it lands on.
            .child({
                let me = cx.weak_entity();
                canvas(|_, _, _| {}, move |_, _, window, _| {
                    let (down, wheel) = (me.clone(), me.clone());
                    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            down.update(cx, |this, cx| this.touched(cx)).ok();
                        }
                    });
                    window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            wheel.update(cx, |this, cx| this.touched(cx)).ok();
                        }
                    });
                })
                .absolute()
                .size_full()
            })
            .on_action(cx.listener(|this, _: &Next, _, cx| this.walk(1, cx)))
            .on_action(cx.listener(|this, _: &Prev, _, cx| this.walk(-1, cx)))
            .on_action(cx.listener(|this, _: &Left, window, cx| if this.review.read(cx).view == "map" { this.map.update(cx, |m, cx| m.slide(0., window, cx)) } else { this.arrow(-1, 0, cx) }))
            .on_action(cx.listener(|this, _: &Right, window, cx| if this.review.read(cx).view == "map" { this.map.update(cx, |m, cx| m.slide(1., window, cx)) } else { this.arrow(1, 0, cx) }))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.arrow(0, -1, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.arrow(0, 1, cx)))
            // Back and forth through where you've been is Diff's own; elsewhere they're the plain arrows.
            .on_action(cx.listener(|this, _: &Back, window, cx| if this.trailed(cx) { this.trace(true, cx) } else { window.dispatch_action(Box::new(Left), cx) }))
            .on_action(cx.listener(|this, _: &Forth, window, cx| if this.trailed(cx) { this.trace(false, cx) } else { window.dispatch_action(Box::new(Right), cx) }))
            .on_action(cx.listener(|this, _: &TreeUp, _, cx| this.arrow(0, -1, cx)))
            .on_action(cx.listener(|this, _: &TreeDown, _, cx| this.arrow(0, 1, cx)))
            .on_action(cx.listener(|this, _: &NextCore, _, cx| this.review.update(cx, |r, cx| r.step_core(1, cx))))
            .on_action(cx.listener(|this, _: &PrevCore, _, cx| this.review.update(cx, |r, cx| r.step_core(-1, cx))))
            .on_action(cx.listener(|this, _: &Entry, _, cx| {
                this.review.update(cx, |r, cx| {
                    if let Some(pid) = r.entry_point() {
                        r.set_focus(&pid, Some(1), cx);
                    }
                })
            }))
            .on_action(cx.listener(|this, _: &NextUnreviewed, _, cx| {
                this.review.update(cx, |r, cx| {
                    let pid = r.next_unreviewed();
                    r.set_focus(&pid, None, cx);
                })
            }))
            .on_action(cx.listener(|this, _: &NextFlagged, _, cx| {
                let found = this.review.update(cx, |r, cx| {
                    let n = r.ix.walk.len();
                    let at = r.walk_pos(&r.focus).unwrap_or(0);
                    let next = (1..=n).map(|i| r.ix.walk[(at + i) % n].clone()).find(|pid| r.is_flagged(pid));
                    if let Some(pid) = &next {
                        r.set_focus(pid, None, cx);
                    }
                    next.is_some()
                });
                if !found {
                    this.say(String::new(), format!("Nothing flagged yet. Skim at the core level and press {} on anything worth a closer look.", keys::cap(&this.review.read(cx).settings, "flag")), 5, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextUnresolved, _, cx| this.next_unresolved(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                // In Map, a layer down; elsewhere a level in.
                if this.review.read(cx).view == "map" {
                    return this.map.update(cx, |m, cx| m.to_layer(m.layer + 1, cx));
                }
                this.review.update(cx, |r, cx| r.set_level(r.level + 1, cx))
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                // Esc first takes the keyboard back from the code it was clicked into, to move between pages again.
                if !this.focus_handle.is_focused(window) && this.focus_handle.contains_focused(window, cx) {
                    this.focus_handle.focus(window, cx);
                    // And lets go of the lines you'd selected there, in the same press.
                    if let Some(pane) = this.pane(cx) {
                        pane.update(cx, |pane, cx| pane.diff.update(cx, |diff, cx| diff.set_selected_lines(None, cx)));
                    }
                    return cx.notify();
                }
                if this.review.read(cx).view == "map" {
                    return this.map.update(cx, |m, cx| m.to_layer(m.layer.saturating_sub(1), cx));
                }
                // Then it lets go of the lines you'd selected.
                if let Some(pane) = this.pane(cx) {
                    if pane.read(cx).diff.read(cx).selected_lines().is_some() {
                        return pane.update(cx, |pane, cx| pane.diff.update(cx, |diff, cx| diff.set_selected_lines(None, cx)));
                    }
                }
                // Esc leaves a fill first: back to what you had before it.
                let left = match this.review.read(cx).view.as_str() {
                    "diff" => this.diff.update(cx, |diff, cx| diff.leave_fill(cx)),
                    "lens" => this.lens.update(cx, |lens, cx| lens.leave_fill(cx)),
                    "flow" => this.flow.update(cx, |flow, cx| flow.leave_fill(cx)),
                    "outline" => this.outline.update(cx, |outline, cx| {
                        cx.notify();
                        std::mem::take(&mut outline.filled)
                    }),
                    _ => false,
                };
                if left {
                    return;
                }
                this.review.update(cx, |r, cx| r.set_level(r.level.saturating_sub(1), cx))
            }))
            .on_action(cx.listener(|this, _: &Fill, _, cx| match this.review.read(cx).view.as_str() {
                "diff" => this.diff.update(cx, |diff, cx| diff.fill(cx)),
                "outline" => this.outline.update(cx, |outline, cx| {
                    outline.filled = !outline.filled;
                    cx.notify();
                }),
                "lens" => this.lens.update(cx, |lens, cx| lens.fill(cx)),
                "flow" => this.flow.update(cx, |flow, cx| flow.fill(cx)),
                _ => {}
            }))
            .on_action(cx.listener(|this, _: &Fit, _, cx| {
                if this.review.read(cx).view == "diff" {
                    this.diff.update(cx, |diff, cx| diff.fit(cx))
                }
            }))
            .on_action(cx.listener(|this, _: &FullScreen, _, cx| this.review.update(cx, |r, cx| r.set_level(if r.level == 2 { 1 } else { 2 }, cx))))
            .on_action(cx.listener(|this, _: &Expand, window, cx| this.on_code(window, cx, |pane, pid, _, cx| pane.expand(pid, cx))))
            .on_action(cx.listener(|this, _: &NextView, _, cx| this.switch_view(1, cx)))
            .on_action(cx.listener(|this, _: &SwitchTree, _, cx| this.review.update(cx, |r, cx| r.switch_tree(cx))))
            .on_action(cx.listener(|this, _: &PrevView, _, cx| this.switch_view(-1, cx)))
            .on_action(cx.listener(|this, _: &ViewConversation, _, cx| this.set_view("conversation", cx)))
            .on_action(cx.listener(|this, _: &ViewLens, _, cx| this.set_view("lens", cx)))
            .on_action(cx.listener(|this, _: &ViewOutline, _, cx| this.set_view("outline", cx)))
            .on_action(cx.listener(|this, _: &ViewFlow, _, cx| this.set_view("flow", cx)))
            .on_action(cx.listener(|this, _: &ViewMap, _, cx| this.set_view("map", cx)))
            .on_action(cx.listener(|this, _: &ViewDiff, _, cx| this.set_view("diff", cx)))
            .on_action(cx.listener(|this, _: &Layout, _, cx| this.flip("diffLayout", "split", "inline", "split", cx)))
            .on_action(cx.listener(|this, _: &Files, _, cx| this.flip("fileTree", "hide", "show", "show", cx)))
            .on_action(cx.listener(|this, _: &Tests, _, cx| this.flip("tests", "show", "hide", "hide", cx)))
            .on_action(cx.listener(|this, _: &Generated, _, cx| this.flip("generated", "show", "hide", "hide", cx)))
            .on_action(cx.listener(|this, _: &Untouched, _, cx| this.flip("untouched", "hide", "show", "hide", cx)))
            .on_action(cx.listener(|this, _: &Comments, _, cx| this.flip("comments", "collapsed", "open", "open", cx)))
            .on_action(cx.listener(|this, _: &Reviewed, _, cx| {
                this.review.update(cx, |r, cx| {
                    let focus = r.focus.clone();
                    if focus != DONE {
                        r.mark(&focus, Some("reviewed"), cx);
                    }
                    let next = r.next_unreviewed();
                    r.set_focus(&next, None, cx);
                })
            }))
            .on_action(cx.listener(|this, _: &Unmark, _, cx| {
                this.review.update(cx, |r, cx| {
                    let focus = r.focus.clone();
                    r.mark(&focus, None, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &Flag, _, cx| {
                this.review.update(cx, |r, cx| {
                    let focus = r.focus.clone();
                    let mark = (!r.is_flagged(&focus)).then_some("flagged");
                    r.mark(&focus, mark, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &LineDown, window, cx| this.on_code(window, cx, |pane, pid, _, cx| pane.move_line(pid, 1, false, cx))))
            .on_action(cx.listener(|this, _: &LineUp, window, cx| this.on_code(window, cx, |pane, pid, _, cx| pane.move_line(pid, -1, false, cx))))
            .on_action(cx.listener(|this, _: &LineDownMore, window, cx| this.on_code(window, cx, |pane, pid, _, cx| pane.move_line(pid, 1, true, cx))))
            .on_action(cx.listener(|this, _: &LineUpMore, window, cx| this.on_code(window, cx, |pane, pid, _, cx| pane.move_line(pid, -1, true, cx))))
            .on_action(cx.listener(|this, _: &Comment, window, cx| this.on_code(window, cx, |pane, pid, window, cx| pane.compose_on(pid, code::Kind::Comment, window, cx))))
            .on_action(cx.listener(|this, _: &ClaudeReview, window, cx| agent::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &AskClaude, window, cx| this.on_code(window, cx, |pane, pid, window, cx| pane.compose_on(pid, code::Kind::Ask, window, cx))))
            .on_action(cx.listener(|this, _: &Note, window, cx| this.on_code(window, cx, |pane, pid, window, cx| pane.compose_on(pid, code::Kind::Note, window, cx))))
            .on_action(cx.listener(|this, _: &Submit, window, cx| dialogs::Submit::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &NotesDialog, window, cx| dialogs::Notes::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &ParkThought, window, cx| dialogs::Park::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| dialogs::Settings::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &Help, window, cx| dialogs::open_help(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &Palette, window, cx| dialogs::open_palette(this.review.clone(), this.bobby.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &CanvasIn, _, cx| this.diff.update(cx, |diff, cx| diff.zoom(Some(1.25), cx))))
            .on_action(cx.listener(|this, _: &CanvasOut, _, cx| this.diff.update(cx, |diff, cx| diff.zoom(Some(0.8), cx))))
            .on_action(cx.listener(|this, _: &CanvasFrame, _, cx| this.diff.update(cx, |diff, cx| diff.zoom(None, cx))))
            .on_action(cx.listener(|this, _: &GoHome, window, cx| {
                this.bobby.update(cx, |bobby, cx| bobby.go_home(window, cx)).ok();
            }))
            .child(AnyView::from(self.bar.clone()).cached(StyleRefinement::default().w_full().h(px(51.)).flex_none()))
            .child(div().relative().flex_none().child(self.crumb_bar(cx)).child(spot(0)))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .when(tree && !right, |row| row.child(AnyView::from(self.tree.clone()).cached(StyleRefinement::default().w(px(290.)).flex_none().h_full())))
                    .child(div().relative().flex_1().min_w_0().h_full().child(view).child(spot(1)))
                    .when(tree && right, |row| row.child(AnyView::from(self.tree.clone()).cached(StyleRefinement::default().w(px(290.)).flex_none().h_full()))),
            )
            .child(div().relative().w_full().h(px(36.)).flex_none().child(AnyView::from(self.hints.clone()).cached(StyleRefinement::default().size_full())).child(spot(3)))
            .children(self.render_callout(window, cx))
            .child(v_flex().absolute().bottom(px(52.)).right(px(20.)).items_end().gap_2().children(self.render_notices(cx)).children(self.toast.clone().map(|Toast { title, lines, undo, act, .. }| {
                v_flex()
                    // Clicks on it are its own, not the view's under it.
                    .occlude()
                    .max_w(px(360.))
                    .gap(px(4.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(l.line)
                    .bg(l.bg)
                    .shadow_lg()
                    .text_size(px(14.))
                    .relative()
                    .pr(px(30.))
                    .child(div().id("toast-close").absolute().top(px(6.)).right(px(8.)).cursor_pointer().text_size(px(12.)).text_color(l.faint).hover(|x| x.text_color(l.text)).child("✕").on_click(cx.listener(|this, _, _, cx| {
                        this.toast = None;
                        cx.notify();
                    })))
                    .when(!title.is_empty(), |toast| toast.child(div().font_weight(FontWeight::SEMIBOLD).child(title)))
                    .children(lines.into_iter().map(|line| {
                        let text = div().text_color(if line.muted { l.muted } else { l.text }).font_family(l.prose.clone());
                        match line.key {
                            // Word by word, so it wraps as text does, with the key among the words.
                            Some(key) => text.flex().flex_wrap().items_center().gap_x(px(4.)).children(line.text.split(' ').map(|word| if word == "{key}" { kbd(key.clone(), &l).into_any_element() } else { div().child(word.to_string()).into_any_element() })),
                            None => text.child(line.text),
                        }
                    }))
                    .children(act.map(|(label, act)| match act {
                        ToastAct::Open(url) => div().id("toast-link").text_color(l.signal).cursor_pointer().child(label).on_click(move |_, _, cx| cx.open_url(&url)).into_any_element(),
                        ToastAct::FlagOn => h_flex()
                            .gap_2()
                            .child(Button::new("toast-flag").small().outline().label(label).on_click(cx.listener(|this, _, _, cx| {
                                this.toast = None;
                                this.review.update(cx, |r, cx| {
                                    let focus = r.focus.clone();
                                    r.mark(&focus, Some("flagged"), cx);
                                    let next = r.next_unreviewed();
                                    r.set_focus(&next, None, cx);
                                });
                                cx.notify();
                            })))
                            .child(Button::new("toast-keep").small().ghost().label("Keep going").on_click(cx.listener(|this, _, _, cx| {
                                this.toast = None;
                                cx.notify();
                            })))
                            .into_any_element(),
                        ToastAct::Park(input) => v_flex()
                            .id("toast-drift")
                            .gap_2()
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "escape" {
                                    this.toast = None;
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }))
                            .child(Input::new(&input).small())
                            .child(h_flex().child(Button::new("toast-park").small().outline().label(label).on_click(cx.listener(move |this, _, _, cx| this.park_drift(&input, cx)))))
                            .into_any_element(),
                        ToastAct::Refresh => h_flex().child(Button::new("toast-refresh").small().outline().label(label).on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx)))).into_any_element(),
                    }))
                    .when(undo, |toast| {
                        toast.child(Button::new("undo").small().outline().label("Undo").on_click(cx.listener(|this, _, _, cx| {
                            this.toast = None;
                            this.review.update(cx, |r, cx| r.undo_delete(cx));
                            cx.notify();
                        })))
                    })
            })))
    }
}

/// Whether Bobby is the app in front. A screenshot run's window is off-screen, never in front: it stands for one
/// that is, so a shot shows what you'd see looking at it.
fn in_front(window: &Window) -> bool {
    window.is_window_active() || crate::ui::shot()
}

/// A line of a toast: muted, or in the text's own colour.
#[derive(Clone)]
struct Line {
    text: String,
    muted: bool,
    /// A key named in the text, where it says `{key}`: drawn as a key, as the web's `<kbd>`.
    key: Option<String>,
}

/// One callout: the part of the page it points at (a place among `SPOTS`), what it says, what its button says if
/// not Next, and what it offers to do.
struct Step {
    spot: Option<usize>,
    title: String,
    body: String,
    next: Option<&'static str>,
    act: Option<(&'static str, StepAct)>,
}

#[derive(Clone, Copy)]
enum StepAct {
    Tour,
    Keys,
    Commits,
    MotionOff,
}

thread_local! {
    /// Where the parts of the page a callout can point at were last drawn: the bar under the top, the view, the
    /// views' switcher, the key hints, the chip of news.
    static SPOTS: std::cell::RefCell<[Bounds<Pixels>; 5]> = Default::default();
}

/// How long without input counts as away: eight minutes, of `$BOBBY_MINUTE_MS` when that shortens them for a check.
fn away() -> std::time::Duration {
    let minute = std::env::var("BOBBY_MINUTE_MS").ok().and_then(|ms| ms.parse::<u64>().ok()).unwrap_or(60_000);
    std::time::Duration::from_millis(8 * minute)
}

/// Notes where its parent is drawn, as one of `SPOTS`. The parent is `relative`.
fn spot(ix: usize) -> impl IntoElement {
    canvas(move |bounds, _, _| SPOTS.with(|spots| spots.borrow_mut()[ix] = bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

impl Line {
    fn muted(text: String) -> Self {
        Self { text, muted: true, key: None }
    }
    fn plain(text: String) -> Self {
        Self { text, muted: false, key: None }
    }
    /// Plain text with a key in it where it says `{key}`.
    fn keyed(text: &str, key: String) -> Self {
        Self { text: text.into(), muted: false, key: Some(key) }
    }
}

/// The note in the corner.
#[derive(Clone)]
struct Toast {
    id: usize,
    /// A bold line, and lines under it.
    title: String,
    lines: Vec<Line>,
    /// Whether it offers to undo a delete.
    undo: bool,
    /// What it offers under it: a label, and what that does.
    act: Option<(String, ToastAct)>,
}

#[derive(Clone)]
enum ToastAct {
    /// Opens a page in the browser.
    Open(String),
    /// Moves the review to the PR's new work.
    Refresh,
    /// Flags the page you're on and goes to the next unreviewed one.
    FlagOn,
    /// Parks the thought typed in it.
    Park(Entity<InputState>),
}
