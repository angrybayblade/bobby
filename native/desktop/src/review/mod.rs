//! A review: the bar on top, where you are, the file tree, and the view you've chosen (native/WEBAPP.md §3).
mod canvas;
pub mod code;
mod conversation;
mod dialogs;
mod diff_view;
mod flow;
mod layered;
mod lens;
mod outline;

use crate::api::{Band, GNode};
use crate::app::Bobby;
use crate::model::{Changed, Review, DONE, LEVELS, LOW};
use code::glyph;
use conversation::ConversationView;
use diff_view::DiffView;
use flow::FlowView;
use lens::LensView;
use outline::OutlineView;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, IconName, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use std::collections::BTreeMap;

actions!(
    review,
    [Next, Prev, NextCore, PrevCore, Entry, NextUnreviewed, ZoomIn, ZoomOut, NextView, PrevView, Layout, Files, Tests, Generated, Untouched, Reviewed, Unmark, Flag, GoHome, NextFlagged, Submit, NotesDialog, ParkThought, OpenSettings, Help, Palette, Fit, CanvasIn, CanvasOut, CanvasFrame]
);

/// The views, in the switcher's order: id, name, and what it is.
pub const VIEWS: [(&str, &str, &str); 5] = [
    ("conversation", "Conversation", "The PR's description, comments, reviews and checks, as on GitHub"),
    ("lens", "Lens", "Focus-centred: neighbours only"),
    ("outline", "Outline", "Document outline + reading pane"),
    ("flow", "Flow", "Node-link canvas: relies on ← core → affects"),
    ("diff", "Diff", "The walk as one scroll of code; zoom in for a page's file and its neighbours"),
];

pub fn bind_keys(cx: &mut App) {
    let on = Some("Review && !Input");
    cx.bind_keys([
        KeyBinding::new("j", Next, on),
        KeyBinding::new("space", Next, on),
        KeyBinding::new("k", Prev, on),
        KeyBinding::new("shift-j", NextCore, on),
        KeyBinding::new("shift-k", PrevCore, on),
        KeyBinding::new("!", Entry, on),
        KeyBinding::new("n", NextUnreviewed, on),
        KeyBinding::new("enter", ZoomIn, on),
        KeyBinding::new("=", ZoomIn, on),
        KeyBinding::new("escape", ZoomOut, on),
        KeyBinding::new("-", ZoomOut, on),
        KeyBinding::new("v", NextView, on),
        KeyBinding::new("ctrl-.", NextView, on),
        KeyBinding::new("ctrl-,", PrevView, on),
        KeyBinding::new("l", Layout, on),
        KeyBinding::new("t", Files, on),
        KeyBinding::new("shift-t", Tests, on),
        KeyBinding::new("shift-g", Generated, on),
        KeyBinding::new("shift-u", Untouched, on),
        KeyBinding::new("a", Reviewed, on),
        KeyBinding::new("u", Unmark, on),
        KeyBinding::new("x", Flag, on),
        KeyBinding::new("shift-f", NextFlagged, on),
        KeyBinding::new("d", Fit, on),
        KeyBinding::new("s", Submit, on),
        KeyBinding::new("shift-m", NotesDialog, on),
        KeyBinding::new("p", ParkThought, on),
        KeyBinding::new(",", OpenSettings, on),
        KeyBinding::new("?", Help, on),
        KeyBinding::new("cmd-[", GoHome, Some("Review")),
        KeyBinding::new("cmd-k", Palette, Some("Review")),
        KeyBinding::new("cmd-=", CanvasIn, Some("Review")),
        KeyBinding::new("cmd--", CanvasOut, Some("Review")),
        KeyBinding::new("cmd-0", CanvasFrame, Some("Review")),
    ]);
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
    filter: Entity<InputState>,
    focus_handle: FocusHandle,
    toast: Option<(usize, String)>,
    toasts: usize,
    _subscriptions: Vec<Subscription>,
}

impl ReviewView {
    pub fn new(review: Entity<Review>, bobby: WeakEntity<Bobby>, act: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let diff = cx.new(|cx| DiffView::new(review.clone(), cx));
        let outline = cx.new(|cx| OutlineView::new(review.clone(), cx));
        let lens = cx.new(|cx| LensView::new(review.clone(), cx));
        let conversation = cx.new(|cx| ConversationView::new(review.clone(), window, cx));
        let flow = cx.new(|cx| FlowView::new(review.clone(), cx));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files…"));
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let subscriptions = vec![
            cx.subscribe(&review, |this: &mut Self, _, change: &Changed, cx| {
                if let Changed::Toast(text) = change {
                    this.say(text.clone(), cx);
                }
                cx.notify();
            }),
            cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        if let Some(act) = act {
            let (review, bobby) = (review.clone(), bobby.clone());
            window.defer(cx, move |window, cx| match act.as_str() {
                "submit" => dialogs::Submit::open(review, window, cx),
                "notes" => dialogs::Notes::open(review, window, cx),
                "park" => dialogs::Park::open(review, window, cx),
                "settings" => dialogs::Settings::open(review, window, cx),
                "palette" => dialogs::open_palette(review, bobby, window, cx),
                _ => dialogs::open_help(window, cx),
            });
        }
        Self { review, bobby, diff, outline, lens, conversation, flow, filter, focus_handle, toast: None, toasts: 0, _subscriptions: subscriptions }
    }

    /// Shows a line of text in the corner for a few seconds.
    fn say(&mut self, text: String, cx: &mut Context<Self>) {
        self.toasts += 1;
        let id = self.toasts;
        self.toast = Some((id, text));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(6)).await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.0 == id) {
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

    // ── Top bar ─────────────────────────────────────────────────────────────────────────────────────────────────────

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, ok, track) = (theme.muted_foreground, theme.border, theme.green, theme.secondary_active);
        let pr = &review.graph.pr;
        let title = if pr.local() {
            format!("⎇ {} → {} · {}", pr.branch.clone().unwrap_or_default(), pr.base_ref.clone().unwrap_or_default(), pr.title)
        } else if let Some(commit) = pr.commit.as_ref().filter(|c| c.from.is_none()) {
            format!("#{} · {} {}", pr.number, &commit.sha[..commit.sha.len().min(7)], commit.subject)
        } else {
            format!("#{} {}", pr.number, pr.title)
        };
        let progress = review.progress();
        let core = review.get(&review.focus).map(|p| (p.ci, review.core_progress(p.ci)));
        let meter = |done: usize, total: usize| {
            let share = if total == 0 { 1. } else { done as f32 / total as f32 };
            div().w(px(72.)).h(px(4.)).rounded_full().bg(track).child(div().h_full().w(relative(share)).rounded_full().bg(ok))
        };
        let update = review.update.clone();
        let review_id = review.id.clone();
        let drafts = review.ready_drafts().len();
        let unresolved = review.unresolved();
        let current = review.view.clone();
        let local = pr.local();
        let on = |key: &str, default: &str, value: &str| review.setting(key, default) == value;
        let toggles = [
            ("tests", "Tests", on("tests", "hide", "show"), "Test files, in every view"),
            ("generated", "Generated", on("generated", "hide", "show"), "Generated files (openapi specs, __generated__/, @generated, DO NOT EDIT…)"),
            ("untouched", "Unchanged", !on("untouched", "hide", "hide"), "Unchanged code the changes rely on or affect"),
        ];
        let tree_shown = !on("fileTree", "show", "hide");
        h_flex()
            .h(px(48.))
            .flex_none()
            .pl(px(84.)) // clear of the window's buttons
            .pr_3()
            .gap_3()
            .border_b_1()
            .border_color(border)
            .bg(theme.title_bar)
            .child(Button::new("home").ghost().small().label("bobby").tooltip("Home: your PRs and recent reviews").on_click(cx.listener(|this, _, window, cx| {
                this.bobby.update(cx, |bobby, cx| bobby.go_home(window, cx)).ok();
            })))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title))
            .children(update.map(|update| {
                let what = match update.detail.as_str() {
                    "new commits" => "New commits",
                    "changed files" => "Files changed",
                    "stack changed" => "Stack changed",
                    _ => "Base changed",
                };
                let id = review_id.clone();
                Button::new("refresh").small().warning().label(if !update.refresh { "Branch switched".to_string() } else if update.same { "Restacked · same changes".to_string() } else { format!("{what} · Refresh") }).tooltip("Rebuild the review at the new head. What you've reviewed that the new work didn't change stays reviewed.").on_click(cx.listener(move |this, _, window, cx| {
                    let (client, id, bobby) = (this.review.read(cx).client.clone(), id.clone(), this.bobby.clone());
                    this.say("Refreshing…".into(), cx);
                    cx.spawn_in(window, async move |this, cx| {
                        let asked = id.clone();
                        let done = cx.background_spawn(async move { client.send::<serde_json::Value>(&asked, "refresh", json!({})) }).await;
                        match done {
                            // The graph is new: open the review afresh, at where the walk now starts.
                            Ok(_) => {
                                bobby.update_in(cx, |bobby, window, cx| bobby.open_id(id.clone(), id, window, cx)).ok();
                            }
                            Err(error) => {
                                this.update(cx, |this, cx| this.say(format!("Couldn't refresh: {error}"), cx)).ok();
                            }
                        }
                    })
                    .detach();
                }))
            }))
            .children(core.map(|(ci, (done, total))| h_flex().flex_none().gap_1p5().text_xs().text_color(muted).child(format!("core {}", ci + 1)).child(meter(done, total)).child(format!("{done}/{total}"))))
            .child(h_flex().flex_none().gap_1p5().text_xs().text_color(muted).child(meter(progress.done, progress.total)).child(if progress.mins > 0 && progress.done < progress.total {
                format!("{}/{} · ~{}m", progress.done, progress.total, progress.mins)
            } else {
                format!("{}/{}", progress.done, progress.total)
            }))
            .child(ButtonGroup::new("views").small().children(VIEWS.iter().filter(|v| v.0 != "conversation" || !local).map(|(id, name, hint)| {
                Button::new(*id).label(*name).selected(current == *id).tooltip(*hint).on_click(cx.listener(move |this, _, _, cx| this.review.update(cx, |r, cx| r.set_view(id, cx))))
            })))
            .child(Button::new("drafts").small().when(drafts > 0, |b| b.primary()).label(if drafts > 0 { format!("{drafts} draft{} · submit", if drafts == 1 { "" } else { "s" }) } else { "Submit".to_string() }).tooltip("Submit review (s)").on_click(cx.listener(|this, _, window, cx| dialogs::Submit::open(this.review.clone(), window, cx))))
            .when(unresolved > 0, |bar| bar.child(div().flex_none().text_xs().text_color(muted).child(format!("{unresolved} unresolved"))))
            .child(ButtonGroup::new("toggles").small().children(toggles.into_iter().map(|(key, label, shown, what)| {
                Button::new(key).label(label).selected(shown).tooltip(format!("{what}: {}. Click to {}", if shown { "shown" } else { "hidden" }, if shown { "hide" } else { "show" })).on_click(cx.listener(move |this, _, _, cx| match key {
                    "tests" => this.flip("tests", "show", "hide", "hide", cx),
                    "generated" => this.flip("generated", "show", "hide", "hide", cx),
                    _ => this.flip("untouched", "hide", "show", "hide", cx),
                }))
            })))
            .child(Button::new("notes").ghost().small().icon(IconName::BookOpen).tooltip("Your private notes. Never posted to GitHub. (M)").on_click(cx.listener(|this, _, window, cx| dialogs::Notes::open(this.review.clone(), window, cx))))
            .child(Button::new("settings").ghost().small().icon(IconName::Settings).tooltip("Settings (,)").on_click(cx.listener(|this, _, window, cx| dialogs::Settings::open(this.review.clone(), window, cx))))
            .child(Button::new("tree").ghost().small().icon(IconName::PanelLeft).selected(tree_shown).tooltip(if tree_shown { "File tree shown. Click to hide" } else { "File tree hidden. Click to show" }).on_click(cx.listener(|this, _, _, cx| this.flip("fileTree", "hide", "show", "show", cx))))
    }

    // ── Where you are ───────────────────────────────────────────────────────────────────────────────────────────────

    fn crumb_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, fg, accent) = (theme.muted_foreground, theme.border, theme.foreground, theme.blue);
        let pr = &review.graph.pr;
        let mut crumbs: Vec<(u8, String)> = vec![(0, if pr.local() { format!("{} ⎇ {}", pr.repo, pr.branch.clone().unwrap_or_default()) } else { format!("{} #{}", pr.repo, pr.number) })];
        match review.get(&review.focus) {
            Some(placed) if review.level >= 1 => {
                crumbs.push((1, format!("{} · {}", placed.ci + 1, review.graph.cores[placed.ci].title)));
                if review.level >= 2 {
                    let change = review.node_of(&review.focus).is_some_and(GNode::is_change);
                    crumbs.push((2, format!("{} {}", glyph(placed.pl.band, change), placed.pl.title)));
                }
            }
            None if review.level >= 1 => crumbs.push((review.level, if review.focus == LOW { "Low-signal changes".into() } else { "End".into() })),
            _ => {}
        }
        let level = review.level;
        let split = review.setting("diffLayout", "split") == "split";
        let mut bar = h_flex().h(px(34.)).flex_none().px_3().gap_1p5().border_b_1().border_color(border).text_sm();
        for (i, (to, text)) in crumbs.into_iter().enumerate() {
            if i > 0 {
                bar = bar.child(div().text_color(muted).child("›"));
            }
            bar = bar.child(
                div()
                    .id(("crumb", i))
                    .max_w(px(420.))
                    .truncate()
                    .cursor_pointer()
                    .text_color(if to == level { fg } else { muted })
                    .when(to == level, |c| c.font_weight(FontWeight::SEMIBOLD))
                    .on_click(cx.listener(move |this, _, _, cx| this.review.update(cx, |r, cx| r.set_level(to, cx))))
                    .child(text),
            );
        }
        bar.child(div().flex_1())
            .child(
                ButtonGroup::new("layout")
                    .xsmall()
                    .child(Button::new("inline").label("Inline").selected(!split).on_click(cx.listener(|this, _, _, cx| this.review.update(cx, |r, cx| r.save_settings(json!({ "diffLayout": "inline" }), cx)))))
                    .child(Button::new("split").label("Split").selected(split).on_click(cx.listener(|this, _, _, cx| this.review.update(cx, |r, cx| r.save_settings(json!({ "diffLayout": "split" }), cx))))),
            )
            .child(
                h_flex()
                    .id("level")
                    .gap_1p5()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.review.update(cx, |r, cx| r.set_level((level + 1) % 3, cx))))
                    .child(h_flex().gap_0p5().children((0..3u8).map(|i| div().w(px(4.)).h(px(6. + 3. * i as f32)).rounded_sm().bg(if i <= level { accent } else { border }))))
                    .child(div().text_xs().text_color(muted).child(LEVELS[level as usize])),
            )
    }

    // ── File tree ───────────────────────────────────────────────────────────────────────────────────────────────────

    fn file_tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, sidebar) = (theme.muted_foreground, theme.border, theme.sidebar);
        let filter = self.filter.read(cx).value().to_lowercase();
        let files: Vec<String> = review.walk_files().into_iter().filter(|p| filter.is_empty() || p.to_lowercase().contains(&filter)).collect();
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
        self.folder_rows(&root, 0, &mut rows, cx);
        v_flex()
            .w(px(288.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(border)
            .bg(sidebar)
            .child(h_flex().flex_none().gap_2().p_2().child(div().flex_1().child(Input::new(&self.filter).small())).child(div().flex_none().text_xs().text_color(muted).child(format!("{} file{}", files.len(), if files.len() == 1 { "" } else { "s" }))))
            .child(v_flex().id("files").flex_1().min_h_0().pb_4().overflow_y_scrollbar().children(rows).when(files.is_empty(), |list| list.child(div().p_3().text_sm().text_color(muted).child("No files match"))))
    }

    fn folder_rows(&self, folder: &Folder, depth: usize, rows: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let (muted, hover, active, ok, danger, background) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.list_hover, theme.list_active, theme.green, theme.red, theme.background)
        };
        let indent = px(8. + 12. * depth as f32);
        for (name, sub) in &folder.folders {
            // A chain of folders with nothing else in them reads as one row: a/b/c.
            let (mut label, mut at) = (name.clone(), sub);
            while at.files.is_empty() && at.folders.len() == 1 {
                let (next, inner) = at.folders.iter().next().unwrap();
                label = format!("{label}/{next}");
                at = inner;
            }
            rows.push(h_flex().h(px(24.)).pl(indent).pr_2().gap_1().text_sm().text_color(muted).child("▾").child(div().truncate().child(label)).into_any_element());
            self.folder_rows(at, depth + 1, rows, cx);
        }
        let review = self.review.read(cx);
        let current = review.node_of(&review.focus).map(|n| n.path().to_string());
        for (name, path) in &folder.files {
            let pages = review.file_pages(path);
            let core = pages.iter().any(|p| review.get(p).is_some_and(|x| x.pl.band == Band::Core));
            let change = pages.iter().any(|p| review.node_of(p).is_some_and(GNode::is_change));
            let (mut added, mut removed) = (0, 0);
            for pid in &pages {
                let (a, d) = review.stat(pid);
                added += a;
                removed += d;
            }
            let read = review.is_file_read(path);
            let here = current.as_deref() == Some(path.as_str());
            let (open_path, mark_path) = (path.clone(), path.clone());
            rows.push(
                h_flex()
                    .id(SharedString::from(format!("file:{path}")))
                    .h(px(26.))
                    .pl(indent)
                    .pr_2()
                    .gap_1p5()
                    .text_sm()
                    .cursor_pointer()
                    .when(here, |row| row.bg(active))
                    .hover(|row| row.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.review.update(cx, |r, cx| {
                            let pages = r.file_pages(&open_path);
                            let page = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first()).cloned();
                            if let Some(page) = page {
                                let level = r.level.max(1);
                                r.set_focus(&page, Some(level), cx);
                            }
                        })
                    }))
                    .child(div().flex_none().text_xs().text_color(muted).child(glyph(if core { Band::Core } else { Band::UpChanged }, change)))
                    .child(div().flex_1().min_w_0().truncate().when(read, |n| n.text_color(muted)).child(name.clone()))
                    .when(change, |row| row.child(h_flex().flex_none().gap_1().text_xs().child(div().text_color(ok).child(format!("+{added}"))).child(div().text_color(danger).child(format!("−{removed}")))))
                    .child(
                        div()
                            .id(SharedString::from(format!("viewed:{path}")))
                            .flex_none()
                            .size(px(14.))
                            .rounded_sm()
                            .border_1()
                            .border_color(if read { ok } else { muted })
                            .when(read, |b| b.bg(ok))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(background)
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

    fn key_hints(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let level = self.review.read(cx).level;
        let hints: &[(&str, &str)] = match level {
            0 => &[("j k", "step"), ("enter", "open core"), ("v", "switch view")],
            1 => &[("j k", "step"), ("a", "looks good →"), ("x", "flag for later"), ("enter", "details"), ("esc", "overview"), ("l", "inline / split")],
            _ => &[("j k", "next / back"), ("a", "looks good →"), ("x", "flag"), ("n", "next unreviewed"), ("esc", "zoom out")],
        };
        let theme = cx.theme();
        h_flex().h(px(28.)).flex_none().px_3().gap_4().border_t_1().border_color(theme.border).text_xs().text_color(theme.muted_foreground).children(hints.iter().map(|(key, what)| {
            h_flex().gap_1p5().child(div().px_1().rounded_sm().border_1().border_color(theme.border).font_family(theme.mono_font_family.clone()).child(*key)).child(*what)
        }))
    }
}

impl Render for ReviewView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        // Conversation is a view apart: the PR's thread, not the walk, so no tree of the walk's files beside it.
        let tree = review.setting("fileTree", "show") != "hide" && review.view != "conversation";
        let right = review.setting("fileTreeSide", "right") == "right";
        let view = match review.view.as_str() {
            "diff" => self.diff.clone().into_any_element(),
            "outline" => self.outline.clone().into_any_element(),
            "lens" => self.lens.clone().into_any_element(),
            "conversation" => self.conversation.clone().into_any_element(),
            "flow" => self.flow.clone().into_any_element(),
            other => code::empty(format!("The {other} view isn't built yet."), cx).into_any_element(),
        };
        let review = self.review.clone();
        v_flex()
            .size_full()
            .key_context("Review")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Next, _, cx| this.review.update(cx, |r, cx| r.step(1, cx))))
            .on_action(cx.listener(|this, _: &Prev, _, cx| this.review.update(cx, |r, cx| r.step(-1, cx))))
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
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.review.update(cx, |r, cx| r.set_level(r.level + 1, cx))))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.review.update(cx, |r, cx| r.set_level(r.level.saturating_sub(1), cx))))
            .on_action(cx.listener(|this, _: &NextView, _, cx| this.switch_view(1, cx)))
            .on_action(cx.listener(|this, _: &PrevView, _, cx| this.switch_view(-1, cx)))
            .on_action(cx.listener(|this, _: &Layout, _, cx| this.flip("diffLayout", "split", "inline", "split", cx)))
            .on_action(cx.listener(|this, _: &Files, _, cx| this.flip("fileTree", "hide", "show", "show", cx)))
            .on_action(cx.listener(|this, _: &Tests, _, cx| this.flip("tests", "show", "hide", "hide", cx)))
            .on_action(cx.listener(|this, _: &Generated, _, cx| this.flip("generated", "show", "hide", "hide", cx)))
            .on_action(cx.listener(|this, _: &Untouched, _, cx| this.flip("untouched", "hide", "show", "hide", cx)))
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
                    this.say("Nothing flagged yet. Skim at the core level and press x on anything worth a closer look.".into(), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Submit, window, cx| dialogs::Submit::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &NotesDialog, window, cx| dialogs::Notes::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &ParkThought, window, cx| dialogs::Park::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| dialogs::Settings::open(this.review.clone(), window, cx)))
            .on_action(cx.listener(|_, _: &Help, window, cx| dialogs::open_help(window, cx)))
            .on_action(cx.listener(|this, _: &Fit, _, cx| this.diff.update(cx, |diff, cx| diff.fit(cx))))
            .on_action(cx.listener(|this, _: &CanvasIn, _, cx| this.diff.update(cx, |diff, cx| diff.zoom(Some(1.25), cx))))
            .on_action(cx.listener(|this, _: &CanvasOut, _, cx| this.diff.update(cx, |diff, cx| diff.zoom(Some(0.8), cx))))
            .on_action(cx.listener(|this, _: &CanvasFrame, _, cx| this.diff.update(cx, |diff, cx| diff.zoom(None, cx))))
            .on_action(cx.listener(|this, _: &Palette, window, cx| dialogs::open_palette(this.review.clone(), this.bobby.clone(), window, cx)))
            .on_action(cx.listener(|this, _: &GoHome, window, cx| {
                this.bobby.update(cx, |bobby, cx| bobby.go_home(window, cx)).ok();
            }))
            .child(self.top_bar(cx))
            .child(self.crumb_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .when(tree && !right, |row| row.child(self.file_tree(cx)))
                    .child(div().flex_1().min_w_0().h_full().child(view))
                    .when(tree && right, |row| row.child(self.file_tree(cx))),
            )
            .child(self.key_hints(cx))
            .children(self.toast.clone().map(|(_, text)| {
                div().absolute().bottom(px(40.)).right(px(16.)).max_w(px(420.)).p_3().rounded_md().border_1().border_color(cx.theme().border).bg(cx.theme().popover).shadow_lg().text_sm().child(text)
            }))
            .map(|root| {
                let _ = &review;
                root
            })
    }
}
