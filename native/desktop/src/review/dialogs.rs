//! The review's dialogs: submitting, your notes, parking a thought, settings and the keys (native/WEBAPP.md §3.7).
use crate::api::{ago, Comment, Discussion, PendingReview};
use crate::model::{Changed, Review};
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashSet;

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Opens `view` as a dialog, with the keyboard in `focus`.
fn open<V: Render>(title: &'static str, width: f32, view: Entity<V>, focus: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if let (true, Some(focus)) = (first.replace(false), &focus) {
            focus.focus(window, cx);
        }
        dialog.title(title).w(px(width)).child(view.clone())
    });
}

// ── Submit ──────────────────────────────────────────────────────────────────────────────────────────────────────────

pub struct Submit {
    review: Entity<Review>,
    summary: Entity<TextareaState>,
    posting: bool,
    error: Option<String>,
    /// The posted review's address, once it's posted.
    posted: Option<String>,
    _subscription: Subscription,
}

impl Submit {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let pending = review.read(cx).graph.pending.as_ref().map(|p| p.body.clone()).unwrap_or_default();
        let summary = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 10).placeholder("Summary (optional for Approve)").default_value(pending));
        let focus = summary.read(cx).focus_handle(cx);
        let view = cx.new(|cx| Self { _subscription: cx.observe(&review, |_, _, cx| cx.notify()), review, summary, posting: false, error: None, posted: None });
        open("Submit review", 640., view, Some(focus), window, cx);
    }

    fn post(&mut self, event: &'static str, cx: &mut Context<Self>) {
        if self.posting {
            return;
        }
        self.posting = true;
        self.error = None;
        cx.notify();
        let body = self.summary.read(cx).value().to_string();
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        let review = self.review.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.send_raw(&id, "submit", json!({ "event": event, "body": body })) }).await;
            this.update(cx, |this, cx| {
                this.posting = false;
                let answer = match answer {
                    Ok(answer) => answer,
                    Err(error) => {
                        this.error = Some(error);
                        return cx.notify();
                    }
                };
                let ok = answer.get("ok").and_then(Value::as_bool).unwrap_or(false);
                review.update(cx, |r, cx| {
                    // Drafts that landed are gone from the server's state, even when the review as a whole failed.
                    match serde_json::from_value::<Vec<Comment>>(answer.get("comments").cloned().unwrap_or_default()) {
                        Ok(left) if !ok && answer.get("comments").is_some() => r.state.comments = left,
                        _ if ok => r.state.comments.retain(|c| !c.ready()),
                        _ => {}
                    }
                    if answer.get("pending").is_some() {
                        std::sync::Arc::make_mut(&mut r.graph).pending = serde_json::from_value::<Option<PendingReview>>(answer["pending"].clone()).ok().flatten();
                    }
                    if answer.get("discussion").is_some() {
                        if let Ok(d) = serde_json::from_value::<Discussion>(json!({ "comments": answer["discussion"], "outdated": answer.get("outdated").cloned().unwrap_or(json!([])) })) {
                            r.set_discussion(d.comments, d.outdated, cx);
                        }
                    }
                    cx.emit(Changed::Comments);
                    cx.notify();
                });
                if ok {
                    this.posted = Some(answer.get("url").and_then(Value::as_str).unwrap_or("").to_string());
                } else {
                    this.error = Some(answer.get("error").and_then(Value::as_str).unwrap_or("GitHub didn't take the review.").to_string());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Submit {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, danger) = (theme.muted_foreground, theme.border, theme.red);
        let close = || Button::new("close").label("Close").on_click(|_, window, cx| window.close_dialog(cx));
        if let Some(url) = &self.posted {
            return v_flex().gap_3().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Review posted ✓")).child(div().text_sm().text_color(muted).child(url.clone())).child(h_flex().justify_end().child(close())).into_any_element();
        }
        let drafts: Vec<Comment> = review.ready_drafts().into_iter().cloned().collect();
        let unfinished = review.state.comments.len() - drafts.len();
        let notes = review.state.notes.len();
        let pr = &review.graph.pr;
        if pr.local() {
            return v_flex()
                .gap_3()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Nothing to post to"))
                .child(div().text_sm().child(format!(
                    "This is a local review of ⎇ {}, with no PR behind it, so your {} and notes stay here. Open a PR and review it with bobby <number> to post a review on GitHub.",
                    pr.branch.clone().unwrap_or_default(),
                    plural(drafts.len(), "draft")
                )))
                .child(h_flex().justify_end().child(close()))
                .into_any_element();
        }
        // The lines GitHub takes a comment on, as the server works them out: a commit's review, only what it added.
        let commit = pr.commit.is_some();
        let mut lines: HashSet<String> = HashSet::new();
        for hunk in &review.graph.hunks {
            for line in &hunk.lines {
                if let (Some(n), true) = (line.n, if commit { line.t == "+" } else { line.t != "-" }) {
                    lines.insert(format!("{}:RIGHT:{n}", hunk.file));
                }
                if let (Some(o), true, false) = (line.o, line.t != "+", commit) {
                    lines.insert(format!("{}:LEFT:{o}", hunk.file));
                }
            }
        }
        let files: HashSet<&str> = review.graph.files.iter().map(|f| f.path.as_str()).collect();
        let goes = |c: &Comment| {
            let inline = c.in_diff && lines.contains(&format!("{}:{}:{}", c.path, c.side, c.line)) && c.start_line.is_none_or(|s| lines.contains(&format!("{}:{}:{s}", c.path, c.start_side.as_deref().unwrap_or(&c.side))));
            if inline { None } else if files.contains(c.path.as_str()) { Some("goes on its file") } else { Some("goes in summary") }
        };
        let mut what = if drafts.is_empty() { "No draft comments.".to_string() } else { format!("{} will be posted together.", plural(drafts.len(), "draft comment")) };
        if let Some(pending) = &review.graph.pending {
            what = format!("You started this review on GitHub{}: it's submitted with this. {what}", if pending.comments > 0 { format!(", with {}", plural(pending.comments as usize, "comment")) } else { String::new() });
        }
        if notes > 0 {
            what.push_str(&format!(" Your {} {} here and {} posted.", plural(notes, "private note"), if notes == 1 { "stays" } else { "stay" }, if notes == 1 { "isn't" } else { "aren't" }));
        }
        if unfinished > 0 {
            what.push_str(&format!(" {} {} behind until you finish {}.", plural(unfinished, "unfinished draft"), if unfinished == 1 { "stays" } else { "stay" }, if unfinished == 1 { "it" } else { "them" }));
        }
        let posting = self.posting;
        v_flex()
            .gap_3()
            .child(div().text_sm().child(what))
            .child(Textarea::new(&self.summary))
            .child(v_flex().id("drafts").max_h(px(260.)).overflow_y_scrollbar().children(drafts.into_iter().map(|c| {
                let (model, id) = (self.review.clone(), c.id.clone());
                let tag = goes(&c);
                h_flex()
                    .gap_2()
                    .py_1p5()
                    .border_t_1()
                    .border_color(border)
                    .text_sm()
                    .child(div().flex_none().max_w(px(220.)).truncate().font_family(theme.mono_font_family.clone()).text_xs().text_color(muted).child(format!("{}:{}", c.path.rsplit('/').next().unwrap_or(&c.path), c.line)))
                    .child(div().flex_1().min_w_0().truncate().child(c.body.lines().next().unwrap_or("").to_string()))
                    .children(tag.map(|t| div().flex_none().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).child(t)))
                    .child(Button::new(SharedString::from(format!("del:{}", c.id))).xsmall().ghost().icon(IconName::Delete).tooltip("Delete this draft").on_click(move |_, _, cx| model.update(cx, |r, cx| r.delete_draft(&id, cx))))
            })))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(Button::new("cancel").ghost().label("Cancel").on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("changes").label("Request changes").disabled(posting).on_click(cx.listener(|this, _, _, cx| this.post("REQUEST_CHANGES", cx))))
                    .child(Button::new("approve").label("Approve").disabled(posting).on_click(cx.listener(|this, _, _, cx| this.post("APPROVE", cx))))
                    .child(Button::new("comment").primary().label(if posting { "Posting…" } else { "Comment" }).disabled(posting).on_click(cx.listener(|this, _, _, cx| this.post("COMMENT", cx)))),
            )
            .into_any_element()
    }
}

// ── Notes ───────────────────────────────────────────────────────────────────────────────────────────────────────────

pub struct Notes {
    review: Entity<Review>,
    input: Entity<TextareaState>,
    _subscriptions: Vec<Subscription>,
}

impl Notes {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).placeholder("A note about the whole PR.  ⌘+Enter to add"));
        let focus = input.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            let subscriptions = vec![
                cx.observe(&review, |_, _, cx| cx.notify()),
                cx.subscribe_in(&input, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                        this.add(window, cx);
                    }
                }),
            ];
            Self { review, input, _subscriptions: subscriptions }
        });
        open("Your notes", 600., view, Some(focus), window, cx);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if !text.is_empty() {
            self.review.update(cx, |r, cx| r.add_note(json!({ "body": text }), cx));
            self.input.update(cx, |state, cx| state.set_value("", window, cx));
        }
    }
}

impl Render for Notes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, hover) = (theme.muted_foreground, theme.border, theme.list_hover);
        let heading = |text: &'static str| div().pt_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(text.to_uppercase());
        let mut on_code: Vec<_> = review.state.notes.iter().filter(|n| n.path.is_some()).cloned().collect();
        on_code.sort_by(|a, b| (a.path.clone(), a.line).cmp(&(b.path.clone(), b.line)));
        v_flex()
            .gap_2()
            .child(div().text_sm().text_color(muted).child("Private: only you see these. They're never posted to GitHub."))
            .child(heading("On this PR"))
            .children(review.state.notes.iter().filter(|n| n.path.is_none()).map(|n| {
                let (model, id) = (self.review.clone(), n.id.clone());
                h_flex()
                    .gap_2()
                    .items_start()
                    .text_sm()
                    .child(div().flex_1().child(n.body.clone()))
                    .child(div().flex_none().text_xs().text_color(muted).child(ago(&n.created_at)))
                    .child(Button::new(SharedString::from(format!("del:{}", n.id))).xsmall().ghost().icon(IconName::Close).on_click(move |_, _, cx| model.update(cx, |r, cx| r.delete_note(&id, cx))))
            }))
            .child(Textarea::new(&self.input))
            .when(!on_code.is_empty(), |list| list.child(heading("On code")))
            .child(v_flex().id("code-notes").max_h(px(240.)).overflow_y_scrollbar().children(on_code.into_iter().map(|n| {
                let path = n.path.clone().unwrap_or_default();
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                let (model, line) = (self.review.clone(), n.line);
                h_flex()
                    .id(SharedString::from(format!("note:{}", n.id)))
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .hover(|row| row.bg(hover))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        model.update(cx, |r, cx| {
                            if let Some(pid) = r.pid_at(&path, line) {
                                r.set_focus(&pid, Some(2), cx);
                            }
                        })
                    })
                    .child(div().flex_none().font_family(theme.mono_font_family.clone()).text_xs().text_color(muted).child(match n.line {
                        Some(line) => format!("{name}:{line}"),
                        None => format!("{name} · whole file"),
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(n.body.clone()))
            })))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .pt_2()
                    .border_t_1()
                    .border_color(border)
                    .child(Button::new("add").label("Add note").on_click(cx.listener(|this, _, window, cx| this.add(window, cx))))
                    .child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))),
            )
    }
}

// ── Park a thought ──────────────────────────────────────────────────────────────────────────────────────────────────

pub struct Park {
    review: Entity<Review>,
    input: Entity<TextareaState>,
}

impl Park {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let note = review.read(cx).state.note.clone().unwrap_or_default();
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8).placeholder("e.g. check whether normalizeRetryOptions copies the array before mutating").default_value(note));
        let focus = input.read(cx).focus_handle(cx);
        let view = cx.new(|_| Self { review, input });
        open("Park a thought", 520., view, Some(focus), window, cx);
    }

    fn park(&mut self, note: String, window: &mut Window, cx: &mut Context<Self>) {
        self.review.update(cx, |r, cx| {
            r.state.note = (!note.is_empty()).then(|| note.clone());
            r.post("note", json!({ "note": note }), cx);
            cx.notify();
        });
        window.close_dialog(cx);
    }
}

impl Render for Park {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has = self.review.read(cx).state.note.is_some();
        v_flex()
            .gap_3()
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child("What's in your head right now? It'll be waiting for you when you come back."))
            .child(Textarea::new(&self.input))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(Button::new("cancel").ghost().label("Cancel").on_click(|_, window, cx| window.close_dialog(cx)))
                    .when(has, |row| row.child(Button::new("clear").label("Clear").on_click(cx.listener(|this, _, window, cx| this.park(String::new(), window, cx)))))
                    .child(Button::new("park").primary().label("Park it").on_click(cx.listener(|this, _, window, cx| {
                        let note = this.input.read(cx).value().trim().to_string();
                        this.park(note, window, cx)
                    }))),
            )
    }
}

// ── Settings ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The settings this app draws from: key, label, and each value with its name; the first is the default.
const SETTINGS: [(&str, &str, &[(&str, &str)]); 9] = [
    ("theme", "Theme", &[("system", "System"), ("dark", "Dark"), ("light", "Light")]),
    ("diffLayout", "Diff layout", &[("split", "Split"), ("inline", "Inline")]),
    ("comments", "Comments", &[("open", "Open"), ("collapsed", "Collapsed")]),
    ("resolved", "Resolved threads", &[("collapsed", "Collapsed"), ("hidden", "Hidden")]),
    ("untouched", "Unchanged code", &[("hide", "Hidden"), ("show", "Shown")]),
    ("tests", "Test files", &[("hide", "Hidden"), ("show", "Shown")]),
    ("generated", "Generated files", &[("hide", "Hidden"), ("show", "Shown")]),
    ("fileTree", "File tree", &[("show", "Shown"), ("hide", "Hidden")]),
    ("fileTreeSide", "File tree side", &[("right", "Right"), ("left", "Left")]),
];

pub struct Settings {
    review: Entity<Review>,
    _subscription: Subscription,
}

impl Settings {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self { _subscription: cx.observe(&review, |_, _, cx| cx.notify()), review });
        open("Settings", 520., view, None, window, cx);
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_2()
            .child(div().text_sm().text_color(muted).child("Changes apply immediately and are remembered."))
            .children(SETTINGS.iter().map(|(key, label, values)| {
                let current = review.setting(key, values[0].0).to_string();
                h_flex().gap_3().child(div().flex_1().text_sm().child(*label)).child(ButtonGroup::new(*key).small().children(values.iter().map(|(value, name)| {
                    let model = self.review.clone();
                    Button::new(SharedString::from(format!("{key}:{value}"))).label(*name).selected(current == *value).on_click(move |_, window, cx| {
                        model.update(cx, |r, cx| r.save_settings(json!({ *key: *value }), cx));
                        if *key == "theme" {
                            crate::theme::apply(value, Some(window), cx);
                        }
                    })
                })))
            }))
            .child(h_flex().justify_end().pt_2().child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))))
    }
}

// ── Keys ────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Every key, by group, as the help sheet lists them.
pub const KEYS: [(&str, &[(&str, &str)]); 4] = [
    ("Moving", &[("j, space", "Next page"), ("k", "Previous page"), ("J", "Next core"), ("K", "Previous core"), ("!", "Back to the entry point, where a load starts"), ("n", "Next unreviewed page"), ("F", "Next flagged page"), ("enter, =", "Zoom in: overview → core → page"), ("esc, -", "Zoom out")]),
    ("Reading", &[("v, ctrl .", "Next view: Conversation, Lens, Outline, Flow, Diff"), ("ctrl ,", "Previous view"), ("l", "Diff layout: inline or split"), ("t", "Show or hide the file tree"), ("T", "Show or hide test files, in every view"), ("G", "Show or hide generated files, in every view"), ("U", "Show or hide unchanged code the changes rely on or affect")]),
    ("Reviewing", &[("a", "Looks good: mark reviewed and move on"), ("u", "Un-mark this page"), ("x", "Flag or unflag, to come back to"), ("M", "Your notes"), ("p", "Park a thought, shown when you return"), ("s", "Submit review")]),
    ("Bobby", &[("⌘K", "Command palette: search every command, core, file and page"), (",", "Settings"), ("?", "All keys"), ("⌘[", "Home")]),
];

pub fn open_help(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let theme = cx.theme();
        let (muted, border, mono) = (theme.muted_foreground, theme.border, theme.mono_font_family.clone());
        dialog.title("How the walk works").w(px(640.)).child(
            v_flex()
                .id("help")
                .max_h(px(560.))
                .overflow_y_scrollbar()
                .gap_1()
                .child(div().text_sm().pb_2().child("Each core change comes with its surroundings, in this order: untouched code it relies on → changed code it relies on → the core → changed code it affects → untouched code it affects. Solid dots ● are changed code, hollow ○ are untouched, and ◆ is the core."))
                .children(KEYS.iter().flat_map(|(group, keys)| {
                    let mono = mono.clone();
                    std::iter::once(div().pt_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(group.to_uppercase()).into_any_element()).chain(keys.iter().map(move |(key, what)| {
                        h_flex().gap_3().text_sm().child(div().w(px(96.)).flex_none().child(div().px_1().rounded_sm().border_1().border_color(border).font_family(mono.clone()).text_xs().child(*key))).child(*what).into_any_element()
                    }))
                })),
        )
    });
}
