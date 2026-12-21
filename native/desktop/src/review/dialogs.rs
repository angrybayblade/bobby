//! The review's dialogs: submitting, your notes, parking a thought, settings and the keys (native/WEBAPP.md §3.7).
use crate::api::{ago, Comment, Discussion, PendingReview, Recent};
use crate::model::{Changed, Review};
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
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
        // A local review has no PR to post to: the dialog is headed with that, as the web's.
        let title = if review.read(cx).graph.pr.local() { "Nothing to post to" } else { "Submit review" };
        let summary = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 10).placeholder("Summary (optional for Approve)").default_value(pending));
        let focus = summary.read(cx).focus_handle(cx);
        let view = cx.new(|cx| Self { _subscription: cx.observe(&review, |_, _, cx| cx.notify()), review, summary, posting: false, error: None, posted: None });
        open(title, 640., view, Some(focus), window, cx);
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
            return v_flex().gap_3().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Review posted ✓")).child({
                let link = url.clone();
                div().id("posted").text_sm().text_color(theme.blue).cursor_pointer().child(url.clone()).on_click(move |_, _, cx| crate::ui::open_url(&link, cx))
            }).child(h_flex().justify_end().child(close().primary())).into_any_element();
        }
        let drafts: Vec<Comment> = review.ready_drafts().into_iter().cloned().collect();
        let unfinished = review.state.comments.len() - drafts.len();
        let notes = review.state.notes.len();
        let pr = &review.graph.pr;
        if pr.local() {
            return v_flex()
                .gap_3()
                .child(div().text_sm().child(format!(
                    "This is a local review of ⎇ {}, with no PR behind it, so your {} and notes stay here. Open a PR and review it with bobby <number> to post a review on GitHub.",
                    pr.branch.clone().unwrap_or_default(),
                    if drafts.is_empty() { "drafts".to_string() } else { plural(drafts.len(), "draft") }
                )))
                // What stays: each draft where it is, and how it starts.
                .when(!drafts.is_empty(), |d| {
                    d.child(v_flex().text_sm().text_color(muted).children(drafts.iter().map(|c| {
                        h_flex().gap_1().child("·").child(div().font_family(theme.mono_font_family.clone()).text_xs().child(format!("{}:{}", c.path, c.line))).child(c.body.chars().take(70).collect::<String>())
                    })))
                })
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
        // Your review on GitHub that isn't submitted yet: its comments go with this one, its summary is the start.
        let pending = review.graph.pending.as_ref().map(|pending| {
            let theirs = match review.graph.discussion.iter().filter(|c| c.pending).count() {
                0 => pending.comments as usize,
                n => n,
            };
            format!(
                "You started this review on GitHub{}: {} submitted with it{}.",
                if theirs > 0 { format!(", with {}", plural(theirs, "comment")) } else { String::new() },
                if theirs > 0 { "they're" } else { "it's" },
                if pending.body.is_empty() { "" } else { ", and its summary is below" }
            )
        });
        if notes > 0 {
            what.push_str(&format!(" Your {} {} here and {} posted.", plural(notes, "private note"), if notes == 1 { "stays" } else { "stay" }, if notes == 1 { "isn't" } else { "aren't" }));
        }
        if unfinished > 0 {
            let them = if unfinished == 1 { "it" } else { "them" };
            what.push_str(&format!(" {} {} behind: finish {them} with Continue to include {them}.", plural(unfinished, "unfinished draft"), if unfinished == 1 { "stays" } else { "stay" }));
        }
        let posting = self.posting;
        v_flex()
            .gap_3()
            .children(pending.map(|p| div().text_sm().child(p)))
            .child(div().text_sm().child(what))
            .child(Textarea::new(&self.summary))
            .child(v_flex().id("drafts").max_h(px(260.)).overflow_y_scrollbar().children(drafts.into_iter().map(|c| {
                let (model, id) = (self.review.clone(), c.id.clone());
                let tag = goes(&c);
                // Each draft in full: where it is, all it says, and where it lands if not on its line.
                h_flex()
                    .gap_2()
                    .items_start()
                    .py_1p5()
                    .border_t_1()
                    .border_color(border)
                    .text_sm()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(div().font_family(theme.mono_font_family.clone()).text_xs().text_color(muted).child(format!("{}:{}", c.path, c.line)))
                            .child(div().whitespace_normal().child(c.body.clone())),
                    )
                    .children(tag.map(|t| {
                        let chip = div().id(SharedString::from(format!("goes:{}", c.id))).flex_none().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).italic().child(t);
                        if t == "goes on its file" { chip.tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Its lines aren't in the diff, so it's a comment on the whole file, saying which lines").build(window, cx)) } else { chip }
                    }))
                    .child(Button::new(SharedString::from(format!("del:{}", c.id))).xsmall().ghost().icon(IconName::Delete).tooltip("Delete this draft").on_click(move |_, _, cx| model.update(cx, |r, cx| r.delete_draft(&id, cx))))
            })))
            .child(
                // In the web's order: Comment first, Cancel apart at the end.
                h_flex()
                    .gap_2()
                    .child(Button::new("comment").primary().label(if posting { "Posting…" } else { "Comment" }).disabled(posting).on_click(cx.listener(|this, _, _, cx| this.post("COMMENT", cx))))
                    .child(Button::new("approve").label("Approve").disabled(posting).on_click(cx.listener(|this, _, _, cx| this.post("APPROVE", cx))))
                    .child(Button::new("changes").label("Request changes").disabled(posting).on_click(cx.listener(|this, _, _, cx| this.post("REQUEST_CHANGES", cx))))
                    .child(div().flex_1())
                    .child(Button::new("cancel").label("Cancel").on_click(|_, window, cx| window.close_dialog(cx))),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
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
        let (muted, hover, danger) = (theme.muted_foreground, theme.list_hover, theme.red);
        let heading = |text: &'static str| div().pt_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(text.to_uppercase());
        let mut on_code: Vec<_> = review.state.notes.iter().filter(|n| n.path.is_some()).cloned().collect();
        on_code.sort_by(|a, b| (a.path.clone(), a.line).cmp(&(b.path.clone(), b.line)));
        // Delete, from a note's head: it says Note deleted, with Undo.
        let del = |id: &str| {
            let (model, id) = (self.review.clone(), id.to_string());
            div().id(SharedString::from(format!("drop:{id}"))).flex_none().text_xs().text_color(muted).cursor_pointer().hover(|x| x.text_color(danger)).child("✕").tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Delete note").build(window, cx)).on_click(move |_, _, cx| {
                cx.stop_propagation();
                model.update(cx, |r, cx| r.delete_note(&id, cx))
            })
        };
        // As the web has it: the PR's notes and a box to add one, then each note on code, in full, that goes to it.
        v_flex()
            .gap_2()
            .child(div().text_sm().text_color(muted).child("Private: only you see these. They're never posted to GitHub."))
            .child(heading("On this PR"))
            .children(review.state.notes.iter().filter(|n| n.path.is_none()).map(|n| {
                v_flex()
                    .gap_0p5()
                    .text_sm()
                    .child(h_flex().gap_2().child(div().flex_1().text_xs().text_color(muted).child(ago(&n.created_at))).child(del(&n.id)))
                    .child(div().whitespace_normal().child(n.body.clone()))
            }))
            .child(Textarea::new(&self.input))
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("add").primary().label("Add note").on_click(cx.listener(|this, _, window, cx| this.add(window, cx))))
                    .child(div().flex_1())
                    .child(Button::new("done").label("Done").on_click(|_, window, cx| window.close_dialog(cx))),
            )
            .when(!on_code.is_empty(), |list| list.child(heading("On code")))
            .child(v_flex().id("code-notes").max_h(px(320.)).overflow_y_scrollbar().children(on_code.into_iter().map(|n| {
                let path = n.path.clone().unwrap_or_default();
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                let (model, line) = (self.review.clone(), n.line);
                v_flex()
                    .id(SharedString::from(format!("note:{}", n.id)))
                    .gap_0p5()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .hover(|row| row.bg(hover))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        model.update(cx, |r, cx| r.go_to_line(&path, line, 2, cx))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().font_family(theme.mono_font_family.clone()).text_xs().text_color(muted).child(match n.line {
                                Some(line) => format!("{name}:{line}"),
                                None => format!("{name} · whole file"),
                            }))
                            .child(del(&n.id)),
                    )
                    .child(div().whitespace_normal().child(n.body.clone()))
            })))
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
        let view = cx.new(|cx| {
            // ⌘↵ parks it, as it saves everywhere else you write.
            cx.subscribe_in(&input, window, |this: &mut Self, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                    let note = input.read(cx).value().trim().to_string();
                    this.park(note, window, cx);
                }
            })
            .detach();
            Self { review, input }
        });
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
/// What a setting is until you choose: the first of its options, but for the two listed in their own order.
fn default_of(key: &str, values: &[(&'static str, &'static str)]) -> &'static str {
    match key {
        "size" => "15",
        "rabbit" => "12",
        _ => values[0].0,
    }
}

const SETTINGS: [(&str, &str, &[(&str, &str)]); 20] = [
    ("palette", "Style", &[("github", "GitHub"), ("warm", "Warm"), ("silverpoint", "Silverpoint")]),
    ("theme", "Theme", &[("system", "System"), ("dark", "Dark"), ("light", "Light")]),
    ("font", "Reading font", &[("sans", "Sans"), ("hyper", "Hyperlegible"), ("serif", "Serif"), ("mono", "Mono")]),
    ("size", "Text size", &[("14", "14"), ("15", "15"), ("16", "16"), ("18", "18")]),
    ("spacing", "Word spacing", &[("normal", "Normal"), ("wide", "Wide"), ("wider", "Wider")]),
    ("motion", "Motion", &[("system", "System"), ("on", "On"), ("off", "Off")]),
    ("hints", "Key hints", &[("fade", "Fade when learned"), ("always", "Always"), ("never", "Hidden")]),
    ("diffLayout", "Diff layout", &[("split", "Split"), ("inline", "Inline")]),
    ("edges", "Diff edges", &[("all", "All, faint"), ("focus", "Focused only")]),
    ("timebox", "Break reminder", &[("0", "Off"), ("15", "15m"), ("25", "25m"), ("45", "45m")]),
    ("rabbit", "Rabbit-hole nudge", &[("0", "Off"), ("8", "8m"), ("12", "12m"), ("20", "20m")]),
    ("drift", "Drift prompt", &[("on", "On"), ("off", "Off")]),
    ("comments", "Comments", &[("open", "Open"), ("collapsed", "Collapsed")]),
    ("resolved", "Resolved threads", &[("collapsed", "Collapsed"), ("hidden", "Hidden")]),
    ("updates", "Tell me about new versions", &[("on", "On"), ("off", "Off")]),
    ("untouched", "Unchanged code", &[("hide", "Hidden"), ("show", "Shown")]),
    ("fileTree", "File tree", &[("show", "Shown"), ("hide", "Hidden")]),
    ("fileTreeSide", "File tree side", &[("right", "Right"), ("left", "Left")]),
    ("tests", "Test files", &[("hide", "Hidden"), ("show", "Shown")]),
    ("generated", "Generated files", &[("hide", "Hidden"), ("show", "Shown")]),
];

pub struct Settings {
    review: Entity<Review>,
    _subscription: Subscription,
}

impl Settings {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self { _subscription: cx.observe(&review, |_, _, cx| cx.notify()), review });
        open("Settings", 600., view, None, window, cx);
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let review = self.review.read(cx);
        let muted = cx.theme().muted_foreground;
        let rows = SETTINGS.iter().map(|(key, label, values)| {
                let current = review.settings.get(*key).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_else(|| default_of(key, values).to_string());
                h_flex().gap_3().child(div().flex_1().text_sm().child(*label)).child(ButtonGroup::new(*key).small().children(values.iter().map(|(value, name)| {
                    let model = self.review.clone();
                    Button::new(SharedString::from(format!("{key}:{value}"))).label(*name).selected(current == *value).on_click(move |_, window, cx| {
                        // All-digit values are numbers in the settings file, as the web app saves them.
                        let saved = value.parse::<u32>().map(|n| json!(n)).unwrap_or_else(|_| json!(*value));
                        model.update(cx, |r, cx| r.save_settings(json!({ *key: saved }), cx));
                        if ["theme", "size", "palette", "font", "spacing"].contains(key) {
                            crate::theme::look(&model.read(cx).settings.clone(), None, Some(window), cx);
                        }
                    })
                })))
            });
        v_flex()
            .gap_2()
            .child(v_flex().id("settings").max_h(px(540.)).overflow_y_scrollbar().gap_2().child(div().text_sm().text_color(muted).child("Changes apply immediately and are remembered.")).children(rows))
            .child({
                let (keys, gh, claude) = (self.review.clone(), self.review.read(cx).client.clone(), self.review.read(cx).client.clone());
                h_flex()
                    .gap_2()
                    .pt_2()
                    .child(Button::new("keys").label("Keyboard shortcuts…").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let review = keys.clone();
                        window.defer(cx, move |window, cx| super::keys::KeysEditor::open(review, window, cx));
                    }))
                    .child(Button::new("gh").label("GitHub CLI…").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        crate::gh::offer(gh.clone(), true, window, cx);
                    }))
                    .child(Button::new("claude").label("Claude Code…").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        crate::claude::offer(claude.clone(), true, window, cx);
                    }))
                    .child(div().flex_1())
                    .child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx)))
            })
    }
}

// ── Keys ────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The help sheet: how the walk goes, and every action with the keys you have for it.
pub fn open_help(review: Entity<Review>, window: &mut Window, cx: &mut App) {
    let settings = review.read(cx).settings.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = crate::ui::look(cx);
        let row = |keys: Vec<String>, what: &str| {
            let mut caps = h_flex().w(px(150.)).flex_none().flex_wrap().gap_1().items_center();
            if keys.is_empty() {
                caps = caps.child(div().text_xs().text_color(l.faint).child("unbound"));
            }
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    caps = caps.child(div().text_xs().text_color(l.faint).child("or"));
                }
                caps = caps.child(crate::ui::kbd(key, &l));
            }
            h_flex().gap_3().items_start().text_sm().child(caps).child(div().flex_1().text_color(l.muted).child(what.to_string())).into_any_element()
        };
        let mut list = v_flex().id("help").max_h(px(520.)).overflow_y_scrollbar().gap_1().child(div().text_sm().pb_2().child("Each core change comes with its surroundings, in this order: untouched code it relies on → changed code it relies on → the core → changed code it affects → untouched code it affects. Solid dots ● are changed code, hollow ○ are untouched, and ◆ is the core."));
        let mut group = "";
        for action in super::keys::ACTIONS {
            if action.group != group {
                group = action.group;
                list = list.child(div().pt_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(l.muted).child(group.to_uppercase()));
            }
            list = list.child(row(super::keys::caps(&settings, action.id), action.title));
        }
        list = list
            .child(div().pt_2())
            .child(row(vec!["⌘K".into()], "Command palette: search every command, core, file and page"))
            .child(row(vec!["⌘-click".into()], "Inspect a name: where it's declared, its type and its code"))
            .child(row(vec!["⌘⇧-click".into()], "Where a name is used: in the diff first, then the PR's files, then the rest of the codebase"))
            .child(row(vec!["⌘=".into(), "⌘-".into(), "⌘0".into()], "Zoom the Diff canvas in, out, and back to its usual frame"))
            .child(row(vec!["⌘[".into()], "Home"));
        let (keys, tour) = (review.clone(), review.clone());
        dialog.title("How the walk works").w(px(680.)).child(
            v_flex().gap_3().child(list).child(
                h_flex()
                    .gap_2()
                    .child(Button::new("got-it").primary().label("Got it").on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("keys").label("Customize keys").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let review = keys.clone();
                        window.defer(cx, move |window, cx| super::keys::KeysEditor::open(review, window, cx));
                    }))
                    .child(Button::new("tour").label("Take the tour").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        tour.update(cx, |_, cx| cx.emit(Changed::Tour));
                    })),
            ),
        )
    });
}

// ── Commits ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Which of the PR's commits to review: one, or everything between two.
pub struct Commits {
    review: Entity<Review>,
    bobby: WeakEntity<crate::app::Bobby>,
    lo: usize,
    hi: usize,
    /// The commit a first click chose: a second click makes a range with it.
    anchor: Option<usize>,
    /// The commit the keyboard is on: ↑ ↓ move it, enter chooses it as a click does.
    cursor: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

/// A range as the crumb says it: `abcd`, or `abcd...ef01`.
pub fn range_text(first: &str, last: &str) -> String {
    let short = |sha: &str| sha.chars().take(4).collect::<String>();
    if first == last { short(first) } else { format!("{}...{}", short(first), short(last)) }
}

impl Commits {
    pub fn open(review: Entity<Review>, bobby: WeakEntity<crate::app::Bobby>, window: &mut Window, cx: &mut App) {
        let (n, span) = {
            let r = review.read(cx);
            (r.commits.len(), r.span())
        };
        if n == 0 {
            return review.update(cx, |_, cx| cx.emit(Changed::Toast("Couldn't read this PR's commits.".into())));
        }
        let (lo, hi) = span.unwrap_or((0, n - 1));
        let (focus, scroll) = (cx.focus_handle(), ScrollHandle::new());
        scroll.scroll_to_item(lo);
        let view = cx.new(|_| Self { review, bobby, lo, hi, anchor: None, cursor: lo, focus: focus.clone(), scroll });
        // Enter is the dialog's own key (it confirms): here it chooses the commit the keyboard is on.
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                focus.focus(window, cx);
            }
            let chosen = view.clone();
            dialog.title("Commits").w(px(680.)).child(view.clone()).on_ok(move |_, _, cx| {
                chosen.update(cx, |this, cx| this.pick(this.cursor, false, cx));
                false
            })
        });
    }

    fn pick(&mut self, i: usize, shift: bool, cx: &mut Context<Self>) {
        match self.anchor.or(shift.then_some(self.lo)) {
            None => (self.lo, self.hi, self.anchor) = (i, i, Some(i)),
            Some(from) => (self.lo, self.hi, self.anchor) = (from.min(i), from.max(i), None),
        }
        cx.notify();
    }

    fn review_them(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let r = self.review.read(cx);
        let (commits, url) = (&r.commits, r.graph.pr.url.clone());
        let n = commits.len();
        let (arg, text) = if all || (self.lo == 0 && self.hi == n - 1) {
            (url, format!("all {n} commits"))
        } else if self.lo == self.hi {
            (format!("{url}/changes/{}", commits[self.lo].sha), range_text(&commits[self.lo].sha, &commits[self.lo].sha))
        } else {
            (format!("{url}/changes/{}..{}", commits[self.lo].parent, commits[self.hi].sha), range_text(&commits[self.lo].sha, &commits[self.hi].sha))
        };
        window.close_dialog(cx);
        self.bobby.update(cx, |bobby, cx| bobby.open(json!({ "arg": arg }), format!("Opening {text}…"), window, cx)).ok();
    }
}

impl Render for Commits {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        let r = self.review.read(cx);
        let same = r.span() == Some((self.lo, self.hi));
        let n = r.commits.len();
        let label = format!("Review {}", range_text(&r.commits[self.lo].sha, &r.commits[self.hi].sha));
        let cursor = self.cursor;
        v_flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    "down" => 1,
                    "up" => -1,
                    "space" => {
                        cx.stop_propagation();
                        return this.pick(this.cursor, event.keystroke.modifiers.shift, cx);
                    }
                    _ => return,
                };
                cx.stop_propagation();
                this.cursor = (this.cursor as i32 + by).clamp(0, n as i32 - 1) as usize;
                this.scroll.scroll_to_item(this.cursor);
                cx.notify();
            }))
            .gap_3()
            .child(div().text_sm().text_color(l.muted).child("Click a commit to review it alone. Click another to review everything between the two."))
            .child(v_flex().id("commits").max_h(px(420.)).overflow_y_scroll().track_scroll(&self.scroll).children(r.commits.iter().enumerate().map(|(i, c)| {
                let on = i >= self.lo && i <= self.hi;
                h_flex()
                    .id(("commit", i))
                    .gap_3()
                    .px_2()
                    .py_1p5()
                    .border_l_2()
                    .border_color(if on { l.signal } else { l.bg })
                    .when(on, |row| row.bg(l.signal_soft))
                    .when(i == cursor, |row| row.border_1().border_l_2().border_color(l.signal))
                    .hover(|row| row.bg(l.raised))
                    .cursor_pointer()
                    .text_sm()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.cursor = i;
                        this.pick(i, event.modifiers().shift, cx)
                    }))
                    .child(div().flex_none().font_family(l.mono.clone()).text_xs().text_color(l.muted).child(c.sha.chars().take(4).collect::<String>()))
                    .child(div().flex_1().min_w_0().truncate().child(c.subject.clone()))
                    .when(c.merge, |row| row.child(div().flex_none().px_1p5().rounded_full().border_1().border_color(l.line).text_xs().text_color(l.muted).child("merge")))
                    .child(div().flex_none().text_xs().text_color(l.muted).child(format!("{} · {}", c.author, ago(&c.at))))
            })))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(Button::new("cancel").ghost().label("Cancel").on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("all").label(format!("All {n}")).on_click(cx.listener(|this, _, window, cx| this.review_them(true, window, cx))))
                    .child(Button::new("review").primary().label(label).disabled(same).on_click(cx.listener(|this, _, window, cx| this.review_them(false, window, cx)))),
            )
    }
}

// ── Command palette ─────────────────────────────────────────────────────────────────────────────────────────────────

/// What choosing a row of the palette does.
#[derive(Clone)]
enum Run {
    Focus(String, Option<u8>),
    View(&'static str),
    Level(u8),
    Setting(&'static str, &'static str),
    /// One of the actions keys are bound to, by its id.
    Action(&'static str),
    Home,
    Commits,
    Since,
    Stack,
    Tour,
    Keys,
    Gh,
    Claude,
    SwitchTree,
    AgentTools,
    Findings,
    /// Another review: its id if the server holds it, else what to ask the server to open.
    Other(Option<String>, Value, String),
}

thread_local! {
    /// What the palette last ran, newest first: offered first the next time it opens.
    static RAN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The PR a typed query names: a link, `owner/repo#12`, or `#12` in this review's repository. A link to one of its
/// commits (`…/pull/12/commits/<sha>`, `/changes/<sha>`, `/files/<sha>`) or to a range (`/changes/<from>..<to>`)
/// names just those, as the review's id has them: `@4a16c2d`, or `@ba08e21..3e6d41b`.
fn typed_pr(query: &str, owner: &str, repo: &str) -> Option<(String, String, u64, String)> {
    let q = query.trim();
    let link = regex::Regex::new(r"(?i)github\.com/([\w.-]+)/([\w.-]+)/pull/(\d+)(?:/(?:changes|commits|files)/([0-9a-f]{7,40})(?:\.\.\.?([0-9a-f]{7,40}))?)?").ok()?;
    let short = regex::Regex::new(r"^([\w.-]+)/([\w.-]+)#(\d+)$").ok()?;
    if let Some(c) = link.captures(q) {
        let sha7 = |m: regex::Match| m.as_str().chars().take(7).collect::<String>().to_lowercase();
        let at = match (c.get(4), c.get(5)) {
            (Some(from), Some(to)) => format!("@{}..{}", sha7(from), sha7(to)),
            (Some(one), None) => format!("@{}", sha7(one)),
            _ => String::new(),
        };
        return Some((c[1].to_string(), c[2].to_string(), c[3].parse().ok()?, at));
    }
    if let Some(c) = short.captures(q) {
        return Some((c[1].to_string(), c[2].to_string(), c[3].parse().ok()?, String::new()));
    }
    let n = q.strip_prefix('#')?.parse().ok()?;
    (!owner.is_empty()).then(|| (owner.to_string(), repo.to_string(), n, String::new()))
}

/// ⌘K: every command, core, file and page, searched as you type.
pub fn open_palette(review: Entity<Review>, bobby: WeakEntity<crate::app::Bobby>, window: &mut Window, cx: &mut App) {
    use crate::api::GNode;
    use crate::model::{DONE, LOW};
    let mut groups: Vec<(&'static str, Vec<(String, String, Run)>)> = Vec::new();
    {
        let r = review.read(cx);
        let mut commands: Vec<(String, String, Run)> = Vec::new();
        // Every action, with the keys you have for it.
        commands.extend(super::keys::ACTIONS.iter().filter(|a| a.id != "switchTree" && !a.id.starts_with("view:")).map(|a| (a.title.to_string(), super::keys::caps(&r.settings, a.id).join("  "), Run::Action(a.id))));
        commands.extend([
            ("Home".into(), "your PRs and recent reviews".into(), Run::Home),
            ("Customize keyboard shortcuts".into(), "bind any action to the keys you like".into(), Run::Keys),
            ("Take the tour".into(), "how the walk, the views and the keys fit together".into(), Run::Tour),
            ("Set up GitHub CLI".into(), "install gh and sign in to GitHub, for PRs and posting reviews".into(), Run::Gh),
            ("Claude's tools for this PR…".into(), "which of your MCP servers and connectors (Linear, Notion, Slack…) Claude may use".into(), Run::AgentTools),
            ("Go through Claude's findings".into(), "one at a time, with the code each is about".into(), Run::Findings),
            ("Set up Claude Code".into(), "install it and sign in, for Claude's tree of the change".into(), Run::Claude),
            ("Zoom: Overview".into(), "level".into(), Run::Level(0)),
            ("Zoom: Core".into(), "level".into(), Run::Level(1)),
            ("Zoom: Page".into(), "level details".into(), Run::Level(2)),
        ]);
        if r.tree_offered() {
            commands.push(("Switch to Claude's tree, when it's ready".into(), "R the smarter tree".into(), Run::SwitchTree));
        }
        if !r.graph.pr.local() {
            commands.push(("Choose commits to review…".into(), "one of this PR's commits, or a range of them".into(), Run::Commits));
        }
        if !r.graph.pr.local() && r.stack.is_none() {
            commands.push(("Define this PR's stack…".into(), "the PRs it sits on and the ones built on it, kept in Bobby".into(), Run::Stack));
        }
        if let Some(stack) = &r.stack {
            let (layers, at) = (stack["layers"].as_array().cloned().unwrap_or_default(), stack["at"].as_u64().unwrap_or(0) as usize);
            for (label, n) in [("Open the PR below in the stack", at.checked_sub(1)), ("Open the PR above in the stack", Some(at + 1))] {
                if let Some(layer) = n.and_then(|n| layers.get(n)) {
                    commands.push((label.into(), format!("#{} {}", layer["number"], layer["title"].as_str().unwrap_or("")), Run::Other(None, json!({ "arg": layer["url"].as_str().unwrap_or("") }), format!("#{}", layer["number"]))));
                }
            }
            commands.push(("Stack…".into(), format!("{} PRs on {}: each one's state and your progress in it", stack["layers"].as_array().map_or(0, Vec::len), stack["trunk"].as_str().unwrap_or("")), Run::Stack));
        }
        if let Some(since) = &r.since {
            commands.push(("Review changes since your last review".into(), format!("{} commit{} since {}: just what they changed", since.commits, if since.commits == 1 { "" } else { "s" }, since.at.get(..10).unwrap_or("")), Run::Since));
        }
        for (id, name, hint) in super::VIEWS.iter().filter(|v| v.0 != r.view && (v.0 != "conversation" || !r.graph.pr.local())) {
            commands.push((format!("Switch to {name}"), hint.to_string(), Run::View(id)));
        }
        for (key, label, values) in SETTINGS {
            let current = r.setting(key, default_of(key, values));
            for (value, name) in values.iter().filter(|v| v.0 != current) {
                commands.push((format!("{label}: {name}"), String::new(), Run::Setting(key, value)));
            }
        }
        groups.push(("Commands", commands));
        groups.push((
            "Cores",
            (0..r.graph.cores.len())
                .filter_map(|ci| {
                    let pages: Vec<&String> = r.ix.walk.iter().filter(|p| r.get(p).is_some_and(|x| x.ci == ci)).collect();
                    let page = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first())?;
                    let (done, total) = r.core_progress(ci);
                    Some((format!("Core {} · {}", ci + 1, r.graph.cores[ci].title), format!("{done}/{total} reviewed"), Run::Focus((*page).clone(), Some(1))))
                })
                .collect(),
        ));
        let mut files = r.walk_files();
        files.sort();
        groups.push((
            "Files",
            files
                .into_iter()
                .filter_map(|path| {
                    let pages = r.file_pages(&path);
                    let page = pages.iter().find(|p| !r.is_reviewed(p)).or(pages.first())?.clone();
                    let (dir, name) = path.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), path.clone()));
                    Some((format!("{name}{}", if r.is_file_read(&path) { " ✓" } else { "" }), dir, Run::Focus(page, None)))
                })
                .collect(),
        ));
        groups.push((
            "Pages",
            r.ix.walk
                .iter()
                .filter(|p| p.as_str() != DONE)
                .enumerate()
                .map(|(i, pid)| match r.get(pid) {
                    Some(placed) => {
                        let path = r.node_of(pid).map(GNode::path).unwrap_or("");
                        (format!("{}{}{}", placed.pl.title, if r.is_flagged(pid) { " ⚑" } else { "" }, if r.is_reviewed(pid) { " ✓" } else { "" }), format!("{} · core {} · {} · {path}", i + 1, placed.ci + 1, placed.pl.band.text().to_lowercase()), Run::Focus(pid.clone(), None))
                    }
                    None => ("Low-signal changes".into(), format!("{} hunks", r.graph.low_signal.len()), Run::Focus(LOW.into(), None)),
                })
                .collect(),
        ));
    }
    // One list: commands, cores, files and pages, then the other reviews you've opened.
    let mut items: Vec<Item> = Vec::new();
    for (name, list) in groups {
        let group = match name {
            "Commands" => "command",
            "Cores" => "core",
            "Files" => "file",
            _ => "page",
        };
        for (title, sub, run) in list {
            let keyed = matches!(run, Run::Action(_));
            let (sub, keys) = if keyed { (String::new(), sub) } else { (sub, String::new()) };
            items.push(Item { id: format!("{group}:{title}"), group, title, sub, keys, tag: "", pin: false, run });
        }
    }
    let (here, here_id, client) = {
        let r = review.read(cx);
        items.extend(r.recents.iter().map(recent_item));
        let pr = &r.graph.pr;
        (if pr.local() { (String::new(), String::new(), 0) } else { (pr.owner.clone(), pr.repo.clone(), pr.number) }, r.id.clone(), r.client.clone())
    };
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search commands, cores, files, pages, PRs…"));
        let _subscription = cx.subscribe_in(&input, window, |this: &mut Palette, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.active = 0;
                this.refresh(cx);
                this.scroll.scroll_to_item(0);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.run(this.active, window, cx),
            _ => {}
        });
        // The reviews you've opened, as the server has them now (one opened since, or one closed, shows as it is);
        // then GitHub's lists when gh answers. Each is added in place, keeping the row you're on.
        cx.spawn(async move |this, cx| {
            let c = client.clone();
            if let Ok(home) = cx.background_spawn(async move { c.home() }).await {
                this.update(cx, |this: &mut Palette, cx| {
                    let on = this.rows.get(this.active).map(|row| row.item.id.clone());
                    let recents: Vec<Recent> = home.recents.into_iter().filter(|x| x.id != this.here_id).collect();
                    for x in &recents {
                        let item = recent_item(x);
                        match this.items.iter_mut().find(|it| it.id == item.id) {
                            Some(it) => *it = item,
                            None => this.items.push(item),
                        }
                    }
                    this.review.update(cx, |r, _| r.recents = recents);
                    this.refresh(cx);
                    if let Some(at) = on.and_then(|on| this.rows.iter().position(|row| row.item.id == on)) {
                        this.active = at;
                    }
                    cx.notify();
                })
                .ok();
            }
            let Ok(lists) = cx.background_spawn(async move { client.pr_lists("", "", "", "") }).await else { return };
            this.update(cx, |this: &mut Palette, cx| {
                let on = this.rows.get(this.active).map(|row| row.item.id.clone());
                for (list, why) in [(&lists.review, "review requested"), (&lists.mine, "yours"), (&lists.all, "involves you")] {
                    for x in list {
                        let id = format!("{}/{}/{}", x.owner, x.repo, x.number);
                        if id == this.here_id || this.items.iter().any(|item| item.id == format!("pr:{id}")) {
                            continue;
                        }
                        this.items.push(Item { id: format!("pr:{id}"), group: "pr", title: format!("#{} {}", x.number, x.title), sub: format!("{}/{} · {} · {why}", x.owner, x.repo, x.author), keys: String::new(), tag: if x.draft { "draft" } else { "" }, pin: false, run: Run::Other(None, json!({ "arg": x.url }), format!("#{}", x.number)) });
                    }
                }
                this.refresh(cx);
                if let Some(at) = on.and_then(|on| this.rows.iter().position(|row| row.item.id == on)) {
                    this.active = at;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        let mut palette = Palette { review, bobby, items, rows: Vec::new(), more: 0, active: 0, input, scroll: ScrollHandle::new(), here, here_id, _subscription };
        palette.refresh(cx);
        palette
    });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            view.read(cx).input.clone().update(cx, |input, cx| input.focus(window, cx));
        }
        dialog.close_button(false).w(px(680.)).p_0().child(view.clone())
    });
}

/// A review you've opened, as the palette lists it: `#12 @ 4a16c2d Title` (or `⎇ branch`), where it's from, who
/// opened it and how far you are; open in this Bobby, it's pinned and goes straight there.
fn recent_item(x: &Recent) -> Item {
    let local = x.kind == "local";
    let at = x.commit.as_ref().map(|c| format!(" @ {}", c.sha.chars().take(7).collect::<String>())).unwrap_or_default();
    let title = if local { format!("⎇ {}", x.branch.clone().unwrap_or_default()) } else { format!("#{}{at} {}", x.number, x.title) };
    let progress = x.progress.as_ref().filter(|p| p.total > 0).map(|p| format!(" · {}/{} reviewed", p.done, p.total)).unwrap_or_default();
    let sub = if local { format!("local · {}{}", x.repo, x.base_ref.as_ref().map(|b| format!(" vs {b}")).unwrap_or_default()) } else { format!("{}/{}{}{progress}", x.owner, x.repo, x.author.as_ref().map(|a| format!(" · {a}")).unwrap_or_default()) };
    let body = if local { json!({ "repo": x.repo_dir, "base": x.base_ref }) } else { json!({ "arg": x.arg, "repo": x.repo_dir }) };
    let what = if local { x.branch.clone().unwrap_or_default() } else { format!("#{}", x.number) };
    Item { id: format!("pr:{}", x.id), group: "pr", title, sub, keys: String::new(), tag: if x.open { "open" } else { "" }, pin: x.open, run: Run::Other(x.open.then(|| x.id.clone()), body, what) }
}

/// One thing the palette can run.
#[derive(Clone)]
struct Item {
    /// What it is, which the last-run list remembers it by.
    id: String,
    /// command, core, file, page or pr.
    group: &'static str,
    title: String,
    sub: String,
    /// The keys you have for it, if it's an action.
    keys: String,
    tag: &'static str,
    /// Listed before anything's typed: a review open in this Bobby.
    pin: bool,
    run: Run,
}

/// A row as listed: the item, and which letters of its title and subtitle matched.
struct Row {
    item: Item,
    title_hits: Vec<usize>,
    sub_hits: Vec<usize>,
}

/// How many rows are drawn at once; the rest is a few more letters away.
const PALETTE_MAX: usize = 80;

/// How well one query word matches text: a substring beats a scattered match, and starting at a word boundary or
/// right after the previous hit counts extra. The score and the letters hit, or None for no match.
fn word_match(word: &[char], text: &str) -> Option<(f32, Vec<usize>)> {
    let t: Vec<char> = text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
    let boundary = |c: char| c.is_whitespace() || "/._-:·()".contains(c);
    if t.len() >= word.len() {
        if let Some(at) = (0..=t.len() - word.len()).find(|&i| t[i..i + word.len()] == *word) {
            let score = 100. + word.len() as f32 * 4. - at.min(40) as f32 + if at == 0 || boundary(t[at - 1]) { 40. } else { 0. };
            return Some((score, (at..at + word.len()).collect()));
        }
    }
    let (mut hits, mut score): (Vec<usize>, f32) = (Vec::new(), 0.);
    for (k, c) in t.iter().enumerate() {
        if hits.len() == word.len() {
            break;
        }
        if *c != word[hits.len()] {
            continue;
        }
        score += 1. + if hits.last().is_some_and(|h| h + 1 == k) { 4. } else { 0. } + if k == 0 || boundary(t[k - 1]) { 6. } else { 0. };
        hits.push(k);
    }
    (hits.len() == word.len()).then_some((score, hits))
}

/// Every word must match the title or the subtitle; the title counts more.
fn palette_score(words: &[Vec<char>], item: &Item) -> Option<(f32, Vec<usize>, Vec<usize>)> {
    let (mut score, mut title_hits, mut sub_hits) = (0., Vec::new(), Vec::new());
    for word in words {
        let (a, b) = (word_match(word, &item.title), if item.sub.is_empty() { None } else { word_match(word, &item.sub) });
        match (a, b) {
            (None, None) => return None,
            (Some(a), b) if b.as_ref().is_none_or(|b| a.0 >= b.0 * 0.6) => {
                score += a.0;
                title_hits.extend(a.1);
            }
            (_, Some(b)) => {
                score += b.0 * 0.6;
                sub_hits.extend(b.1);
            }
            (Some(a), None) => {
                score += a.0;
                title_hits.extend(a.1);
            }
        }
    }
    let weight = match item.group {
        "command" => 12.,
        "core" => 8.,
        "pr" => 6.,
        "file" => 4.,
        _ => 0.,
    };
    Some((score + weight, title_hits, sub_hits))
}

/// Text with the letters a query hit marked.
fn marked(text: &str, hits: &[usize], color: Hsla) -> StyledText {
    let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    let mut hits: Vec<usize> = hits.iter().copied().filter(|h| h + 1 < starts.len()).collect();
    hits.sort_unstable();
    hits.dedup();
    StyledText::new(text.to_string()).with_highlights(hits.into_iter().map(|h| (starts[h]..starts[h + 1], HighlightStyle { color: Some(color), font_weight: Some(FontWeight::BOLD), ..Default::default() })))
}

/// ⌘K's list: what you typed, matched against everything it can run.
pub struct Palette {
    review: Entity<Review>,
    bobby: WeakEntity<crate::app::Bobby>,
    items: Vec<Item>,
    rows: Vec<Row>,
    /// How many matches aren't drawn.
    more: usize,
    active: usize,
    input: Entity<InputState>,
    scroll: ScrollHandle,
    /// This review's PR, and its id: neither is offered.
    here: (String, String, u64),
    here_id: String,
    _subscription: Subscription,
}

impl Palette {
    /// Lists what matches the query. Nothing typed: what you ran last, the other reviews open in this Bobby, then
    /// every command and core; files, pages and other PRs wait for a query.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let words: Vec<Vec<char>> = query.split_whitespace().map(|w| w.to_lowercase().chars().collect()).collect();
        let plain = |item: &Item| Row { item: item.clone(), title_hits: Vec::new(), sub_hits: Vec::new() };
        let mut rows: Vec<Row> = Vec::new();
        if words.is_empty() {
            let last: Vec<&Item> = RAN.with(|ran| ran.borrow().iter().filter_map(|id| self.items.iter().find(|item| &item.id == id)).collect());
            let rest: Vec<&Item> = self.items.iter().filter(|item| (item.pin || item.group == "command" || item.group == "core") && !last.iter().any(|l| l.id == item.id)).collect();
            rows.extend(last.iter().map(|item| plain(item)));
            rows.extend(rest.iter().filter(|item| item.pin).map(|item| plain(item)));
            rows.extend(rest.iter().filter(|item| !item.pin).map(|item| plain(item)));
        } else {
            // A PR's link or number, typed: opening it comes first.
            // One already listed (a review you've opened: the PR, or just that commit) shows as itself instead.
            if let Some((owner, repo, n, at)) = typed_pr(&query, &self.here.0, &self.here.1) {
                let id = format!("{owner}/{repo}/{n}{at}");
                if let Some(same) = self.items.iter().find(|item| item.id == format!("pr:{id}")) {
                    rows.push(Row { item: same.clone(), title_hits: Vec::new(), sub_hits: Vec::new() });
                } else if id != self.here_id {
                    // A link is opened as it was typed, less its query and anchor: one to a commit opens that commit.
                    let what = if at.is_empty() { format!("{owner}/{repo}#{n}") } else { format!("{owner}/{repo}#{n} {}", at.replacen('@', "@ ", 1)) };
                    let arg = Some(query.trim().split(['?', '#']).next().unwrap_or_default().to_string()).filter(|q| q.starts_with("http") && q.contains("/pull/")).unwrap_or_else(|| format!("https://github.com/{owner}/{repo}/pull/{n}"));
                    let sub = match (at.is_empty(), at.contains("..")) {
                        (true, _) => "review this PR in Bobby",
                        (false, false) => "review this commit in Bobby",
                        (false, true) => "review these commits in Bobby",
                    };
                    rows.push(Row { item: Item { id: format!("open:{id}"), group: "pr", title: format!("Open {what}"), sub: sub.into(), keys: String::new(), tag: "", pin: false, run: Run::Other(None, json!({ "arg": arg }), what) }, title_hits: Vec::new(), sub_hits: Vec::new() });
                }
            }
            let mut scored: Vec<(f32, Row)> = self.items.iter().filter(|item| !rows.iter().any(|row| row.item.id == item.id)).filter_map(|item| palette_score(&words, item).map(|(score, title_hits, sub_hits)| (score, Row { item: item.clone(), title_hits, sub_hits }))).collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            rows.extend(scored.into_iter().map(|x| x.1));
        }
        self.more = rows.len().saturating_sub(PALETTE_MAX);
        rows.truncate(PALETTE_MAX);
        self.active = self.active.min(rows.len().saturating_sub(1));
        self.rows = rows;
    }

    fn run(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.rows.get(at).map(|row| row.item.clone()) else { return };
        RAN.with(|ran| {
            let mut ran = ran.borrow_mut();
            ran.retain(|id| *id != item.id);
            ran.insert(0, item.id.clone());
            ran.truncate(8);
        });
        window.close_dialog(cx);
        run_it(item.run, &self.review, &self.bobby, window, cx);
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        let query = self.input.read(cx).value().trim().to_string();
        let active = self.active;
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let item = &row.item;
                h_flex()
                    .id(("palette-row", i))
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .text_sm()
                    .cursor_pointer()
                    .when(i == active, |row| row.bg(l.signal_soft))
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.active != i {
                            this.active = i;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.run(i, window, cx)))
                    .child(div().flex_none().max_w(relative(0.6)).truncate().child(marked(&item.title, &row.title_hits, l.signal)))
                    .child(div().flex_1().min_w_0().truncate().text_xs().text_color(l.muted).child(marked(&item.sub, &row.sub_hits, l.text)))
                    .when(!item.tag.is_empty(), |row| row.child(div().flex_none().px_1p5().rounded_full().border_1().border_color(l.line).text_xs().text_color(l.muted).child(item.tag)))
                    .child(if item.keys.is_empty() { div().flex_none().text_xs().text_color(l.faint).child(item.group) } else { div().flex_none().font_family(l.mono.clone()).text_xs().text_color(l.muted).child(item.keys.clone()) })
            })
            .collect();
        let none = rows.is_empty();
        let hint = |keys: &'static str, what: &'static str| h_flex().gap_1().child(div().font_family(l.mono.clone()).child(keys)).child(what);
        v_flex()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                let by: i32 = match key.key.as_str() {
                    "down" => 1,
                    "up" => -1,
                    "n" if key.modifiers.control => 1,
                    "p" if key.modifiers.control => -1,
                    _ => return,
                };
                cx.stop_propagation();
                let n = this.rows.len() as i32;
                if n > 0 {
                    this.active = (this.active as i32 + by).rem_euclid(n) as usize;
                    this.scroll.scroll_to_item(this.active);
                    cx.notify();
                }
            }))
            .child(div().px_2().py_1p5().border_b_1().border_color(l.line).child(Input::new(&self.input).appearance(false)))
            .child(
                v_flex()
                    .id("palette-rows")
                    .max_h(px(460.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .py_1()
                    .children(rows)
                    .when(self.more > 0, |list| list.child(div().px_3().py_2().text_xs().text_color(l.muted).child(format!("{} more. Keep typing to narrow it down", self.more))))
                    .when(none, |list| list.child(div().px_3().py_2().text_sm().text_color(l.muted).child(format!("Nothing matches “{query}”")))),
            )
            .child(h_flex().gap_4().px_3().py_1p5().border_t_1().border_color(l.line).text_xs().text_color(l.faint).child(hint("↑ ↓", "choose")).child(hint("enter", "run")).child(hint("esc", "close")))
    }
}

/// Does what a row of the palette stands for.
fn run_it(run: Run, review: &Entity<Review>, bobby: &WeakEntity<crate::app::Bobby>, window: &mut Window, cx: &mut App) {
    let (review, bobby) = (review.clone(), bobby.clone());
    match run {
        Run::Focus(pid, level) => review.update(cx, |r, cx| {
            let level = level.unwrap_or(r.level.max(1));
            r.set_focus(&pid, Some(level), cx)
        }),
        Run::View(id) => review.update(cx, |r, cx| r.set_view(id, cx)),
        Run::Level(level) => review.update(cx, |r, cx| r.set_level(level, cx)),
        Run::Setting(key, value) => {
            review.update(cx, |r, cx| r.save_settings(json!({ key: value }), cx));
            if ["theme", "size", "palette", "font", "spacing"].contains(&key) {
                crate::theme::look(&review.read(cx).settings.clone(), None, Some(window), cx);
            }
        }
        // As its key would: once the palette has closed and the review has the keyboard back.
        Run::Action(id) => window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| {
                if let Some(action) = super::keys::make(id) {
                    window.dispatch_action(action, cx);
                }
            })
        }),
        Run::Other(id, body, title) => {
            bobby
                .update(cx, |bobby, cx| match id {
                    Some(id) => bobby.open_id(id, title, window, cx),
                    None => bobby.open(body, format!("Opening {title}…"), window, cx),
                })
                .ok();
        }
        Run::Commits => {
            let (review, bobby) = (review.clone(), bobby.clone());
            window.defer(cx, move |window, cx| Commits::open(review, bobby, window, cx));
        }
        Run::Since => open_since(&review, &bobby, window, cx),
        Run::Keys => {
            let review = review.clone();
            window.defer(cx, move |window, cx| super::keys::KeysEditor::open(review, window, cx));
        }
        Run::Tour => review.update(cx, |_, cx| cx.emit(Changed::Tour)),
        Run::SwitchTree => review.update(cx, |r, cx| r.switch_tree(cx)),
        Run::AgentTools => {
            let review = review.clone();
            window.defer(cx, move |window, cx| super::agent::Ask::open(review, true, window, cx));
        }
        Run::Findings => {
            let review = review.clone();
            window.defer(cx, move |window, cx| super::agent::next_finding(review, window, cx));
        }
        Run::Gh => crate::gh::offer(review.read(cx).client.clone(), true, window, cx),
        Run::Claude => crate::claude::offer(review.read(cx).client.clone(), true, window, cx),
        Run::Stack => {
            let (review, bobby) = (review.clone(), bobby.clone());
            window.defer(cx, move |window, cx| open_stack(review, bobby, window, cx));
        }
        Run::Home => {
            bobby.update(cx, |bobby, cx| bobby.go_home(window, cx)).ok();
        }
    }
}

/// Opens a review of just the commits since your last review on GitHub.
pub fn open_since(review: &Entity<Review>, bobby: &WeakEntity<crate::app::Bobby>, window: &mut Window, cx: &mut App) {
    let Some(since) = review.read(cx).since.clone() else { return };
    bobby.update(cx, |bobby, cx| bobby.open(json!({ "arg": since.arg }), format!("Opening the {} commit{} since your review…", since.commits, if since.commits == 1 { "" } else { "s" }), window, cx)).ok();
}

/// On coming back to a review you'd started: how far you got, and where to go from here.
pub fn open_welcome_back(review: Entity<Review>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = crate::ui::look(cx);
        let r = review.read(cx);
        let p = r.progress();
        let flagged = r.ix.walk.iter().filter(|pid| r.is_flagged(pid)).count();
        let drafts = r.ready_drafts().len();
        let mut facts = format!("{} of {} reviewed · {flagged} flagged · {}", p.done, p.total, plural(drafts, "draft comment"));
        if let Some(at) = &r.state.last_seen_at {
            facts.push_str(&format!(" · last here {}", ago(at)));
        }
        let was = r.resume.as_ref().and_then(|pid| r.get(pid)).map(|placed| (format!("You were in core {}, {}, on {}:", placed.ci + 1, r.graph.cores[placed.ci].title, placed.pl.band.text().to_lowercase()), placed.pl.title.clone()));
        let (back, overview) = (review.clone(), review.clone());
        dialog.title("Welcome back").w(px(560.)).child(
            v_flex()
                .gap_3()
                .child(div().text_sm().text_color(l.muted).child(facts))
                .children(was.map(|(place, title)| v_flex().gap_1().child(div().text_sm().child(place)).child(div().font_weight(FontWeight::SEMIBOLD).child(title))))
                .children(r.state.note.clone().filter(|n| !n.trim().is_empty()).map(|note| div().text_sm().child(format!("📌 {note}"))))
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("entry").primary().label("Start at the entry point").on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("back").label("Back to where you were").on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            back.update(cx, |r, cx| {
                                if let Some(pid) = r.resume.clone() {
                                    let level = r.state.last_level.unwrap_or(2);
                                    r.set_focus(&pid, Some(level), cx);
                                }
                            })
                        }))
                        .child(Button::new("overview").ghost().label("See the overview first").on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            overview.update(cx, |r, cx| r.set_level(0, cx))
                        })),
                ),
        )
    });
}

// ── Inspector ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// ⌘-click on a name: where it's declared, its type, and its code. With `uses`, ⌘⇧-click: everywhere it's used.
pub fn inspect(review: Entity<Review>, path: String, line: u32, col: usize, word: String, uses: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let mut view = Inspector { review, trail: Vec::new(), only: 0, sel: None, focus: cx.focus_handle(), scroll: ScrollHandle::new(), reveal: Default::default(), rows: Default::default(), held: Default::default(), kind: None, open: None, files: Default::default(), spans: Default::default() };
        view.look(Looked { path, line, col, word, uses, answer: None, code: Vec::new(), from: 1, styles: None }, cx);
        view
    });
    // Enter is the dialog's own key (it confirms): here it opens the use the keyboard is on, if there is one.
    let (first, focus) = (Cell::new(true), view.read(cx).focus.clone());
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            focus.focus(window, cx);
        }
        let (chosen, stepped) = (view.clone(), view.clone());
        // Esc steps back along the trail; from its start it closes the window, as the ✕ and a click outside always do.
        let dialog = dialog.on_cancel(move |event, _, cx| {
            if !matches!(event, ClickEvent::Keyboard(_)) || stepped.read(cx).trail.len() < 2 {
                return true;
            }
            stepped.update(cx, |this, cx| {
                this.trail.pop();
                (this.only, this.sel) = (0, None);
                cx.notify();
            });
            false
        });
        dialog.w(px(900.)).child(view.clone()).on_ok(move |_, window, cx| {
            let inspector = chosen.read(cx);
            let (review, at) = (inspector.review.clone(), inspector.sel.and_then(|i| inspector.rows.borrow().get(i).cloned()));
            let _ = (review, &window);
            if let Some((path, line, _)) = at {
                chosen.update(cx, |this, cx| this.toggle(path, line, cx));
                return false;
            }
            true
        })
    });
}

/// One thing looked up in the inspector: a name where it was clicked, and what the server said of it.
struct Looked {
    path: String,
    line: u32,
    col: usize,
    word: String,
    uses: bool,
    /// None while it's being looked up.
    answer: Option<Result<Value, String>>,
    /// The declaration's lines, and the line the first is.
    code: Vec<String>,
    from: usize,
    /// The code's colours, line by line: worked out once, when it's first drawn.
    styles: Option<Vec<Vec<(std::ops::Range<usize>, HighlightStyle)>>>,
}

/// A piece of code's colours, split by line: each line's own byte ranges.
fn colours(code: &[String], lang: &str, cx: &App) -> Vec<Vec<(std::ops::Range<usize>, HighlightStyle)>> {
    let text = code.join("\n");
    let mut highlighter = gpui_kit::component::highlighter::SyntaxHighlighter::new(lang);
    highlighter.update(None, &gpui_kit::component::Rope::from_str(&text), None);
    let all = highlighter.styles(&(0..text.len()), &*cx.theme().highlight_theme);
    let mut start = 0;
    code.iter()
        .map(|line| {
            let (from, to) = (start, start + line.len());
            start = to + 1;
            all.iter().filter(|(r, _)| r.start < to && r.end > from).map(|(r, style)| (r.start.max(from) - from..r.end.min(to) - from, *style)).filter(|(r, _)| line.is_char_boundary(r.start) && line.is_char_boundary(r.end)).collect()
        })
        .collect()
}

/// The names in a line of code: where each starts and ends.
fn names(line: &str) -> Vec<std::ops::Range<usize>> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let (mut out, mut at) = (Vec::new(), None);
    for (i, c) in line.char_indices() {
        match (is_word(c), at) {
            (true, None) => at = Some(i),
            (false, Some(start)) => {
                out.push(start..i);
                at = None;
            }
            _ => {}
        }
    }
    out.extend(at.map(|start| start..line.len()));
    out.retain(|r| !line[r.clone()].starts_with(|c: char| c.is_ascii_digit()));
    out
}

/// The inspector: a trail of the names you've looked up, the last one shown.
pub struct Inspector {
    review: Entity<Review>,
    trail: Vec<Looked>,
    /// Which uses are listed: all, or one group (1 in the diff, 2 in the PR's files, 3 elsewhere).
    only: usize,
    /// The use the keyboard is on, among those listed: ↑ ↓ (or j k) move it, enter opens it, o shows it in the diff.
    sel: Option<usize>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// Set by a key that moved the selection: the next paint scrolls it into sight.
    reveal: std::rc::Rc<Cell<bool>>,
    /// The uses as listed: file, line, and whether the review shows that line.
    rows: std::rc::Rc<std::cell::RefCell<Vec<(String, u32, bool)>>>,
    /// What was held as the button last went down on the code: the click itself doesn't say.
    held: std::rc::Rc<Cell<Modifiers>>,
    /// Only the uses that call the name, or import it; none for every kind.
    kind: Option<&'static str>,
    /// The use whose code is open in place under it: its file and line.
    open: Option<(String, u32)>,
    /// Files read for uses opened in place: none while one is on its way.
    files: std::collections::HashMap<String, Option<Vec<String>>>,
    /// How far each opened use shows: its first and last line.
    spans: std::collections::HashMap<(String, u32), (u32, u32)>,
}

/// Whether a use imports the name or calls it (directly, or a method reached through it), from the code around it
/// (public/app/code.js useKind).
fn use_kind(text: &str, col: usize, name: &str, scope: &str) -> Option<&'static str> {
    use std::sync::LazyLock;
    static IMPORT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*(import\b|from\s+\S+\s+import\b|export\s*(\{|\*))").unwrap());
    static REQUIRE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"\brequire\(\s*['"]?$"#).unwrap());
    static CALL: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\s*(<[^>()]*>)?\s*\(|^\s*\??\.\w+\s*\(").unwrap());
    // The server counts columns in UTF-16 units.
    let units: Vec<u16> = text.encode_utf16().collect();
    let cut = |n: usize| String::from_utf16_lossy(&units[..n.min(units.len())]);
    let before = cut(col);
    let after = String::from_utf16_lossy(&units[(col + name.encode_utf16().count()).min(units.len())..]);
    if scope == "import" || scope.ends_with(" › import") || IMPORT.is_match(text) || REQUIRE.is_match(&before) {
        Some("import")
    } else if CALL.is_match(&after) {
        Some("call")
    } else {
        None
    }
}


impl Inspector {
    /// Looks a name up, and shows it at the end of the trail once the server answers.
    fn look(&mut self, entry: Looked, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        let route = format!("{}?path={}&line={}&col={}", if entry.uses { "references" } else { "inspect" }, crate::api::encode(&entry.path), entry.line, entry.col);
        // If the server can't answer, the graph's own definitions do, as the web's: the name on this line under the
        // click, where it's declared; else nothing found. (`col` counts as the server does.)
        let fallback = (!entry.uses).then(|| {
            let r = self.review.read(cx);
            match r.definitions(&entry.path).iter().find(|d| d.line == entry.line && entry.col >= d.col && entry.col < d.col + d.len) {
                Some(d) => json!({ "name": d.name, "to": d.to.as_ref().map(|to| json!({ "path": to.path, "line": to.line })), "ext": d.ext, "via": d.via.as_deref().unwrap_or("syntax"), "pending": false }),
                None => json!({ "via": "none", "pending": false }),
            }
        });
        let (uses, at) = (entry.uses, self.trail.len());
        self.trail.push(entry);
        self.only = 0;
        self.sel = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (c, i) = (client.clone(), id.clone());
            let answer = cx.background_spawn(async move { c.review::<Value>(&i, &route) }).await;
            let answer = match (answer, fallback) {
                (Err(_), Some(fallback)) => Ok(fallback),
                (answer, _) => answer,
            };
            // Its code: the lines it's declared on, from the file at the head commit; as many as 300.
            let to = answer.as_ref().ok().and_then(|a| a.get("to")).cloned().filter(Value::is_object);
            let (mut code, mut from) = (Vec::new(), 1);
            if let (Some(to), false) = (&to, uses) {
                let file = to["path"].as_str().unwrap_or("").to_string();
                let lines = cx.background_spawn(async move { client.file(&id, &file, false) }).await.unwrap_or_default();
                from = to["line"].as_u64().unwrap_or(1).max(1) as usize;
                let end = to["end"].as_u64().map(|e| e as usize).unwrap_or(from + 12).min(lines.len());
                code = lines.get(from - 1..end.max(from - 1)).map(<[String]>::to_vec).unwrap_or_default();
            }
            this.update(cx, |this, cx| {
                if let Some(entry) = this.trail.get_mut(at) {
                    (entry.answer, entry.code, entry.from) = (Some(answer), code, from);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens a use's code in place under it, or closes it again; the file is read the first time.
    fn toggle(&mut self, path: String, line: u32, cx: &mut Context<Self>) {
        if self.open.as_ref() == Some(&(path.clone(), line)) {
            self.open = None;
            return cx.notify();
        }
        self.open = Some((path.clone(), line));
        cx.notify();
        if self.files.contains_key(&path) {
            return;
        }
        self.files.insert(path.clone(), None);
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let lines = cx.background_spawn(async move { client.file(&id, &file, false) }).await;
            this.update(cx, |this, cx| {
                match lines {
                    Ok(lines) => this.files.insert(path, Some(lines)),
                    // Not read: asked for again the next time it's opened.
                    Err(_) => this.files.remove(&path).flatten().map(Some),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Lines of code, each its own text: coloured, numbered, and its names take a ⌘-click, which looks them up in turn.
    fn code_lines(&self, file: &str, from: usize, code: &[String], styles: &[Vec<(std::ops::Range<usize>, HighlightStyle)>], at: Option<usize>, cx: &Context<Self>) -> Vec<Div> {
        let l = crate::ui::look(cx);
        let me = cx.entity().downgrade();
        code.iter()
            .enumerate()
            .map(|(i, line)| {
                let styles = styles.get(i).cloned().unwrap_or_default();
                let (ranges, text, me, file) = (names(line), line.clone(), me.clone(), file.to_string());
                let spots = ranges.clone();
                let (held, down) = (self.held.clone(), self.held.clone());
                h_flex()
                    .items_start()
                    .gap_3()
                    .when(at == Some(from + i), |row| row.bg(l.signal_soft))
                    .child(div().w(px(36.)).flex_none().text_right().text_color(l.faint).child((from + i).to_string()))
                    .child(div().flex_none().whitespace_nowrap().on_mouse_down(MouseButton::Left, move |event, _, _| down.set(event.modifiers)).child(InteractiveText::new(("code", from + i), StyledText::new(line.clone()).with_highlights(styles)).on_click(ranges, move |at, _, cx| {
                        let held = held.get();
                        let Some(range) = spots.get(at).filter(|_| held.platform && !file.is_empty()) else { return };
                        let col = text[..range.start].encode_utf16().count();
                        let entry = Looked { path: file.clone(), line: (from + i) as u32, col, word: text[range.clone()].to_string(), uses: held.shift, answer: None, code: Vec::new(), from: 1, styles: None };
                        me.update(cx, |this, cx| this.look(entry, cx)).ok();
                    })))
            })
            .collect()
    }

    /// Which group a use is in: 1 in the diff, 2 in one of the PR's files, 3 elsewhere.
    fn group(review: &Review, path: &str, line: u32) -> usize {
        if review.graph.hunks.iter().any(|h| h.file == path && h.lines.iter().any(|l| l.t != "-" && l.n == Some(line))) {
            1
        } else if review.graph.files.iter().any(|f| f.path == path && f.status != "deleted") {
            2
        } else {
            3
        }
    }
}

impl Render for Inspector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        if let Some(entry) = self.trail.last_mut().filter(|e| e.styles.is_none() && !e.code.is_empty()) {
            let lang = entry.answer.as_ref().and_then(|a| a.as_ref().ok()).and_then(|a| a["to"]["path"].as_str()).and_then(|p| p.rsplit('.').next()).unwrap_or("").to_string();
            let shown = entry.code.len().min(300);
            entry.styles = Some(colours(&entry.code[..shown], &lang, cx));
        }
        let review = self.review.read(cx);
        let Some(entry) = self.trail.last() else { return div().into_any_element() };
        let muted = |t: String| div().text_sm().text_color(l.muted).child(t);
        // The trail: each name looked up on the way here; a click goes back to it.
        let crumbs = h_flex().flex_wrap().gap_1().font_family(l.mono.clone()).children(self.trail.iter().enumerate().map(|(i, e)| {
            let last = i + 1 == self.trail.len();
            let name = e.answer.as_ref().and_then(|a| a.as_ref().ok()).and_then(|a| a["name"].as_str()).unwrap_or(&e.word).to_string();
            h_flex()
                .gap_1()
                .when(i > 0, |c| c.child(div().text_color(l.faint).child("›")))
                .child(div().id(("crumb", i)).when(last, |c| c.font_weight(FontWeight::SEMIBOLD)).when(!last, |c| c.text_color(l.muted).cursor_pointer()).child(if e.uses { format!("uses of {name}") } else { name }).on_click(cx.listener(move |this, _, _, cx| {
                    this.trail.truncate(i + 1);
                    cx.notify();
                })))
        }));
        let rows = self.rows.clone();
        rows.borrow_mut().clear();
        let mut body = v_flex()
            .id("inspect")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let n = this.rows.borrow().len();
                if n == 0 {
                    return;
                }
                let by: i32 = match event.keystroke.key.as_str() {
                    "down" | "j" => 1,
                    "up" | "k" => -1,
                    // Enter opens or closes the selected use's code.
                    "enter" => {
                        if let Some((path, line, _)) = this.sel.and_then(|i| this.rows.borrow().get(i).cloned()) {
                            cx.stop_propagation();
                            this.reveal.set(true);
                            this.toggle(path, line, cx);
                        }
                        return;
                    }
                    "o" => {
                        let at = this.sel.and_then(|i| this.rows.borrow().get(i).cloned());
                        if let Some((path, line, true)) = at {
                            cx.stop_propagation();
                            window.close_dialog(cx);
                            this.review.update(cx, |r, cx| r.go_to_line(&path, Some(line), 2, cx));
                        }
                        return;
                    }
                    _ => return,
                };
                cx.stop_propagation();
                this.sel = Some(this.sel.map_or(0, |i| (i as i32 + by).clamp(0, n as i32 - 1) as usize));
                this.reveal.set(true);
                cx.notify();
            }))
            .max_h(px(600.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap_3()
            .child(crumbs);
        let answer = match &entry.answer {
            None => return body.child(muted("looking…".into())).into_any_element(),
            Some(Err(error)) => return body.child(div().text_sm().text_color(l.risk).child(format!("Couldn't look it up: {error}"))).into_any_element(),
            Some(Ok(answer)) => answer,
        };
        let text = |key: &str| answer.get(key).and_then(Value::as_str).map(str::to_string);
        let (via, pending) = (text("via").unwrap_or_default(), answer["pending"].as_bool().unwrap_or(false));
        let server = answer.get("server").filter(|s| s.is_object());
        // Why it found less than it might: types still loading, or no language server for this code.
        let lacking = if pending {
            ": types are still loading, try again in a moment".to_string()
        } else {
            match server.filter(|s| s["state"] != "done") {
                Some(server) => format!(": locals and members of values need the {} language server", server["title"].as_str().unwrap_or("")),
                None => String::new(),
            }
        };
        let badge = match via.as_str() {
            "lsp" => Some(("types", "Found by the language server")),
            "syntax" => Some(("imports", "Found through imports and the syntax tree, without types")),
            _ => None,
        };
        let badge = badge.map(|(name, tip)| div().id("via").flex_none().px(px(5.)).rounded(px(2.)).border_1().border_color(l.line).text_size(px(10.)).text_color(l.muted).child(name.to_uppercase()).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)));
        if answer["changed"].as_bool().unwrap_or(false) {
            body = body.child(div().text_sm().text_color(l.warn).child("This file has changed since the review started, so it's answered from imports alone. Restart Bobby to inspect it with types."));
        }
        if entry.uses {
            let refs = answer["refs"].as_array().cloned().unwrap_or_default();
            let total = answer["total"].as_u64().unwrap_or(refs.len() as u64) as usize;
            // In the diff first, then the PR's files, then the rest; the file you clicked in first of each.
            let mut uses: Vec<(usize, String, u32, String, String, Option<&'static str>)> = refs.iter().map(|r| {
                let (path, line) = (r["path"].as_str().unwrap_or("").to_string(), r["line"].as_u64().unwrap_or(0) as u32);
                let (scope, text) = (r["scope"].as_str().unwrap_or(""), r["text"].as_str().unwrap_or(""));
                let kind = use_kind(text, r["col"].as_u64().unwrap_or(0) as usize, &entry.word, scope);
                // "import" as a scope's last part says what the kind chip already does.
                let scope = scope.strip_suffix(" › import").unwrap_or(if scope == "import" { "" } else { scope }).to_string();
                (Self::group(review, &path, line), path, line, scope, text.trim().to_string(), kind)
            }).collect();
            uses.sort_by(|a, b| (a.0, a.1 != entry.path, &a.1, a.2).cmp(&(b.0, b.1 != entry.path, &b.1, b.2)));
            uses.dedup_by(|a, b| a.1 == b.1 && a.2 == b.2);
            let counts: Vec<usize> = (0..4).map(|g| uses.iter().filter(|u| g == 0 || u.0 == g).count()).collect();
            let count = move |g: usize| counts[g];
            let files = uses.iter().map(|u| &u.1).collect::<std::collections::HashSet<_>>().len();
            if uses.is_empty() {
                let why = if pending { ": types are still loading, try again in a moment" } else if via == "lsp" { "" } else { " through imports (uses through a value need the language server)" };
                return body.child(h_flex().gap_2().children(badge).child(muted(format!("No uses found{why}.")))).into_any_element();
            }
            body = body.child(h_flex().gap_2().children(badge).child(muted(format!("Used {total} time{} in {files} file{}", if total == 1 { "" } else { "s" }, if files == 1 { "" } else { "s" }))));
            let (only, kind) = (self.only, self.kind);
            let kinds = ["call", "import"].map(|k| (k, uses.iter().filter(|u| u.5 == Some(k)).count()));
            let kind_chips = kinds.into_iter().map(|(k, n)| {
                div().id(k).px_2().py_0p5().rounded_full().border_1().border_color(if kind == Some(k) { l.signal } else { l.line }).text_xs().text_color(if n == 0 { l.faint } else if kind == Some(k) { l.text } else { l.muted }).when(n > 0, |c| c.cursor_pointer()).child(format!("{k} {n}")).on_click(cx.listener(move |this, _, _, cx| {
                    if n > 0 {
                        this.kind = if this.kind == Some(k) { None } else { Some(k) };
                        this.sel = None;
                        cx.notify();
                    }
                }))
            }).collect::<Vec<_>>();
            body = body.child(h_flex().gap_1().children([(0, "All"), (1, "In the diff"), (2, "In the PR"), (3, "Elsewhere")].into_iter().map(|(g, name)| {
                let n = count(g);
                div().id(("only", g)).px_2().py_0p5().rounded_full().border_1().border_color(if only == g { l.signal } else { l.line }).text_xs().text_color(if n == 0 { l.faint } else if only == g { l.text } else { l.muted }).when(n > 0, |c| c.cursor_pointer()).child(format!("{name} {n}")).on_click(cx.listener(move |this, _, _, cx| {
                    if n > 0 {
                        this.only = g;
                        this.sel = None;
                        cx.notify();
                    }
                }))
            })).child(div().w(px(6.))).children(kind_chips));
            // A card per file and group, its uses a row each.
            let mut card: Option<(usize, String, Div)> = None;
            let mut cards: Vec<Div> = Vec::new();
            for (i, (group, path, line, scope, code, _)) in uses.into_iter().filter(|u| (only == 0 || u.0 == only) && (kind.is_none() || u.5 == kind)).take(200).enumerate() {
                if card.as_ref().is_none_or(|c| c.0 != group || c.1 != path) {
                    cards.extend(card.take().map(|c| c.2));
                    let (dir, name) = path.rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), path.clone()));
                    let tag = ["", "in diff", "in PR", "elsewhere"][group];
                    card = Some((group, path.clone(), v_flex().rounded_md().border_1().border_color(l.line).child(
                        h_flex().gap_2().px_2().py_1().bg(l.raised).rounded_t_md().font_family(l.mono.clone()).text_xs()
                            .child(div().flex_none().px(px(5.)).rounded(px(2.)).border_1().border_color(l.line).text_size(px(10.)).text_color(if group == 1 { l.signal } else { l.muted }).child(tag.to_uppercase()))
                            .child(div().flex_none().font_weight(FontWeight::BOLD).child(name))
                            .child(div().flex_1().min_w_0().truncate().text_color(l.faint).child(dir)),
                    )));
                }
                let (model, go, shown) = (self.review.clone(), path.clone(), review.pid_at(&path, Some(line)).is_some());
                rows.borrow_mut().push((path.clone(), line, shown));
                let on = self.sel == Some(i);
                let (scroll, reveal) = (self.scroll.clone(), self.reveal.clone());
                let row = h_flex()
                    .id(("use", i))
                    .gap_3()
                    .px_2()
                    .py_0p5()
                    .font_family(l.mono.clone())
                    .text_xs()
                    .cursor_pointer()
                    .hover(|row| row.bg(l.raised))
                    .when(on, |row| {
                        // The one the keyboard is on: marked, and brought into sight when a key moved it there.
                        row.bg(l.signal_soft).relative().child(
                            canvas(
                                move |bounds, window, _| {
                                    if reveal.replace(false) {
                                        let (view, mut offset) = (scroll.bounds(), scroll.offset());
                                        if bounds.top() < view.top() {
                                            offset.y += view.top() - bounds.top() + px(8.);
                                        } else if bounds.bottom() > view.bottom() {
                                            offset.y -= bounds.bottom() - view.bottom() + px(8.);
                                        } else {
                                            return;
                                        }
                                        scroll.set_offset(offset);
                                        window.refresh();
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(go.clone(), line, cx)))
                    .child(div().w(px(44.)).flex_none().text_right().text_color(l.faint).child(line.to_string()))
                    .child(div().flex_1().min_w_0().truncate().child(code))
                    .when(!scope.is_empty(), |row| row.child(div().flex_none().max_w(px(240.)).truncate().text_color(l.faint).child(scope)));
                // Its code, in place under it: the lines around it, more on request, and the ways on from here.
                let opened = (self.open.as_ref() == Some(&(path.clone(), line))).then(|| {
                    let view = v_flex().gap_1().px_2().py_2().border_t_1().border_b_1().border_color(l.line).font_family(l.mono.clone()).text_xs();
                    let Some(Some(lines)) = self.files.get(&path) else {
                        return view.child(div().text_color(l.muted).child("loading…"));
                    };
                    let key = (path.clone(), line);
                    let around = (line.saturating_sub(6).max(1), line + 6);
                    let (from, to) = self.spans.get(&key).copied().unwrap_or(around);
                    let to = to.min(lines.len() as u32).max(from);
                    let slice = &lines[(from as usize - 1).min(lines.len())..(to as usize).min(lines.len())];
                    let styles = colours(slice, path.rsplit('.').next().unwrap_or(""), cx);
                    let more = |id: &'static str, text: &'static str, up: bool, key: (String, u32)| {
                        div().id((id, i)).text_color(l.muted).cursor_pointer().hover(|row| row.text_color(l.text)).child(text).on_click(cx.listener(move |this, _, _, cx| {
                            let span = this.spans.entry(key.clone()).or_insert(around);
                            *span = if up { (span.0.saturating_sub(12).max(1), span.1) } else { (span.0, span.1 + 12) };
                            cx.notify();
                        }))
                    };
                    let pr = &review.graph.pr;
                    let github = (!pr.local()).then(|| format!("https://github.com/{}/{}/blob/{}/{}#L{}", pr.owner, pr.repo, pr.head_sha, path, line));
                    let (go_path, model) = (path.clone(), model.clone());
                    view.when(from > 1, |view| view.child(more("above", "▲ more above", true, key.clone())))
                        .child(v_flex().id(("opened", i)).overflow_x_scroll().children(self.code_lines(&path, from as usize, slice, &styles, Some(line as usize), cx)))
                        .when((to as usize) < lines.len(), |view| view.child(more("below", "▼ more below", false, key.clone())))
                        .child(
                            h_flex()
                                .gap_2()
                                .pt_1()
                                .font_family(l.sans.clone())
                                .when(shown && group < 3, |row| {
                                    row.child(Button::new(("open-in-diff", i)).xsmall().label("Open in diff").tooltip("Close this and focus its diff node · o").on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        model.update(cx, |r, cx| r.go_to_line(&go_path, Some(line), 2, cx));
                                    }))
                                })
                                .when_some(github, |row, url| row.child(Button::new(("use-github", i)).xsmall().label("GitHub ↗").on_click(move |_, _, cx| crate::ui::open_url(&url, cx))))
                                .child(div().text_color(l.faint).child("⌘-click a name here to inspect it")),
                        )
                });
                if let Some(card) = card.as_mut() {
                    card.2 = std::mem::replace(&mut card.2, div()).child(row).children(opened);
                }
            }
            cards.extend(card.map(|c| c.2));
            body = body.children(cards).child(div().text_xs().text_color(l.faint).child("Click a use to read it here · ↑ ↓ to move, enter to open, o for its diff node · esc to go back"));
            let listed = count(only).min(200);
            if count(only) > listed {
                body = body.child(muted(format!("and {} more", count(only) - listed)));
            }
        } else {
            let to = answer.get("to").filter(|t| t.is_object());
            let pr = &review.graph.pr;
            let place = match (to, text("ext")) {
                (Some(to), _) => {
                    let (path, line) = (to["path"].as_str().unwrap_or("").to_string(), to["line"].as_u64().unwrap_or(0));
                    let link = (!pr.local()).then(|| format!("https://github.com/{}/{}/blob/{}/{}#L{}{}", pr.owner, pr.repo, pr.head_sha, path, line, to["end"].as_u64().map(|e| format!("-L{e}")).unwrap_or_default()));
                    h_flex().gap_2().children(badge).child(div().font_family(l.mono.clone()).text_xs().text_color(l.muted).child(format!("{path}:{line}"))).when_some(link, |row, link| row.child(div().id("on-github").text_xs().text_color(l.signal).cursor_pointer().child("GitHub ↗").on_click(move |_, _, cx| crate::ui::open_url(&link, cx))))
                }
                (None, Some(ext)) => h_flex().gap_2().children(badge).child(muted(format!("in {ext}, outside this repo"))),
                _ => h_flex().gap_2().children(badge).child(muted(format!("not found{lacking}"))),
            };
            body = body.child(place);
            if let Some(hover) = text("hover") {
                let hover: String = hover.chars().take(1200).collect();
                body = body.child(gpui_kit::component::text::TextView::markdown("hover", hover).selectable(true));
            }
            if !entry.code.is_empty() {
                let shown = entry.code.len().min(300);
                let file = to.and_then(|t| t["path"].as_str()).unwrap_or("").to_string();
                let from = entry.from;
                let lines = self.code_lines(&file, from, &entry.code[..shown], entry.styles.as_deref().unwrap_or(&[]), None, cx);
                body = body.child(v_flex().id("declared").overflow_x_scroll().p_3().rounded_md().border_1().border_color(l.line).bg(l.raised).font_family(l.mono.clone()).text_xs().children(lines));
                if entry.code.len() > shown {
                    body = body.child(muted(format!("⋯ {} more lines", entry.code.len() - shown)));
                }
            }
        }
        body.into_any_element()
    }
}

// ── Stack ───────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Opens another PR of the stack as a review.
pub fn open_layer(layer: &Value, bobby: &WeakEntity<crate::app::Bobby>, window: &mut Window, cx: &mut App) {
    let (number, url) = (layer["number"].as_u64().unwrap_or(0), layer["url"].as_str().unwrap_or("").to_string());
    bobby.update(cx, |bobby, cx| bobby.open(json!({ "arg": url }), format!("Opening #{number}…"), window, cx)).ok();
}

/// The stack: each PR in it, top first, with how it stands and how far you've got in it; and, for a stack you keep in
/// Bobby, editing it, retargeting its PRs on GitHub, and removing it (native/WEBAPP.md §8.3).
pub fn open_stack(review: Entity<Review>, bobby: WeakEntity<crate::app::Bobby>, window: &mut Window, cx: &mut App) {
    review.update(cx, |r, cx| r.load_stack(true, cx));
    let input = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("Add a PR: its number or link"));
    let view = cx.new(|cx| {
        cx.observe(&review, |_, _, cx| cx.notify()).detach();
        StackView { review, bobby, screen: StackScreen::List, input, on_top: true, error: None, busy: false, failed: false }
    });
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        let _ = (first.replace(false), &window);
        let title = view.read(cx).title(cx);
        dialog.title(title).w(px(700.)).child(view.clone())
    });
}

enum StackScreen {
    List,
    /// The PRs, top first, being edited.
    Edit(Vec<u64>),
    /// The PRs to retarget: number, from, to.
    Retarget(Vec<(u64, String, String)>),
    /// What retargeting did.
    Retargeted(Vec<String>),
}

pub struct StackView {
    review: Entity<Review>,
    bobby: WeakEntity<crate::app::Bobby>,
    screen: StackScreen,
    input: Entity<gpui_kit::component::input::InputState>,
    on_top: bool,
    error: Option<String>,
    busy: bool,
    /// The last retarget's request failed: its button offers to try again.
    failed: bool,
}

/// The layers each PR could be retargeted to: open, on an open PR below whose head isn't its base yet.
fn retargets(stack: &Value) -> Vec<(u64, String, String)> {
    let layers = stack["layers"].as_array().cloned().unwrap_or_default();
    layers
        .windows(2)
        .filter(|w| w[0]["state"] == "OPEN" && w[1]["state"] == "OPEN" && w[1]["base"] != w[0]["head"])
        .map(|w| (w[1]["number"].as_u64().unwrap_or(0), w[1]["base"].as_str().unwrap_or("").to_string(), w[0]["head"].as_str().unwrap_or("").to_string()))
        .collect()
}

/// `1234`, `#1234` or a link to a PR of this repository.
fn pr_number(text: &str, owner: &str, repo: &str) -> Option<u64> {
    let t = text.trim().trim_start_matches('#');
    if let Ok(n) = t.parse() {
        return Some(n);
    }
    let link = regex::Regex::new(r"github\.com/([\w.-]+)/([\w.-]+)/pull/(\d+)").ok()?;
    let c = link.captures(text)?;
    (c[1].eq_ignore_ascii_case(owner) && c[2].eq_ignore_ascii_case(repo)).then(|| c[3].parse().ok()).flatten()
}

impl StackView {
    fn title(&self, cx: &App) -> &'static str {
        match &self.screen {
            StackScreen::List => "Stack",
            StackScreen::Edit(_) if self.review.read(cx).stack.is_none() => "Define a stack",
            StackScreen::Edit(_) => "Edit stack",
            StackScreen::Retarget(_) | StackScreen::Retargeted(_) => "Retarget on GitHub",
        }
    }

    fn save(&mut self, numbers_top_first: Vec<u64>, cx: &mut Context<Self>) {
        let (client, id) = { let r = self.review.read(cx); (r.client.clone(), r.id.clone()) };
        let numbers: Vec<u64> = numbers_top_first.into_iter().rev().collect();
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.send_raw(&id, "stack", json!({ "numbers": numbers })) }).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match answer {
                    Ok(v) if v.get("error").is_none() => {
                        this.error = None;
                        this.screen = StackScreen::List;
                        // The answer is the stack as it now stands; what its PRs do with this one's code follows.
                        let stack = v.get("stack").cloned().filter(|s| s["layers"].as_array().is_some_and(|l| l.len() > 1));
                        this.review.update(cx, |r, cx| {
                            r.stack = stack;
                            r.stack_ctx = None;
                            r.load_stack(false, cx);
                            cx.notify();
                        });
                    }
                    Ok(v) => this.error = Some(v["error"].as_str().unwrap_or("Couldn't save the stack").to_string()),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn retarget(&mut self, cx: &mut Context<Self>) {
        let (client, id) = { let r = self.review.read(cx); (r.client.clone(), r.id.clone()) };
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.send_raw(&id, "stack/retarget", json!({})) }).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                // An answer says what was done and what failed; anything else (an error, or a server that broke
                // without saying) is a request that didn't go through: the button offers to try again.
                let answered = |v: &Value| v.get("done").is_some() || v.get("failed").is_some();
                this.failed = !matches!(&answer, Ok(v) if answered(v));
                match answer {
                    Ok(v) if answered(&v) => {
                        let mut lines: Vec<String> = v["done"].as_array().into_iter().flatten().map(|d| format!("#{} now targets {}", d["number"], d["to"].as_str().unwrap_or(""))).collect();
                        lines.extend(v["failed"].as_array().into_iter().flatten().map(|f| format!("#{} couldn't be changed: {}", f["number"], f["error"].as_str().unwrap_or(""))));
                        this.screen = StackScreen::Retargeted(lines);
                        this.review.update(cx, |r, cx| r.load_stack(true, cx));
                    }
                    Ok(v) => this.review.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Couldn't retarget: {}", v["error"].as_str().unwrap_or("Bobby's server didn't say why"))))),
                    Err(e) => this.review.update(cx, |_, cx| cx.emit(Changed::Toast(format!("Couldn't retarget: {e}")))),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = crate::ui::look(cx);
        let r = self.review.read(cx);
        let (pr, me) = (r.graph.pr.clone(), r.graph.pr.number);
        let Some(stack) = r.stack.clone() else {
            return v_flex()
                .gap_3()
                .child(div().font_family(l.prose.clone()).text_color(l.muted).child(format!("#{me} isn't in a stack: GitHub has none for it, and no open PR's branch leads to or from it. If it belongs with other PRs, define its stack: Bobby then shows each PR beside its neighbours.")))
                .child(h_flex().gap_2().justify_end().child(Button::new("define").primary().label("Define a stack").on_click(cx.listener(move |this, _, _, cx| {
                    this.screen = StackScreen::Edit(vec![me]);
                    cx.notify();
                }))).child(Button::new("done").label("Done").on_click(|_, window, cx| window.close_dialog(cx))))
                .into_any_element();
        };
        let layers = stack["layers"].as_array().cloned().unwrap_or_default();
        let at = stack["at"].as_u64().unwrap_or(0) as usize;
        let source = stack["source"].as_str().unwrap_or("").to_string();
        let trunk = stack["trunk"].as_str().unwrap_or("").to_string();
        let mut list = v_flex().gap_1();
        for (i, layer) in layers.iter().enumerate().rev() {
            let here = i == at;
            let open_state = layer["state"] == "OPEN";
            let (state, dot) = match (layer["state"].as_str().unwrap_or(""), layer["draft"].as_bool().unwrap_or(false)) {
                ("MERGED", _) => ("Merged", Some(gpui_kit::rgb(0xa371f7).into())),
                ("CLOSED", _) => ("Closed", Some(l.risk)),
                (_, true) => ("Draft", None),
                _ => ("Open", Some(l.ok)),
            };
            let how = if here {
                "you're here".to_string()
            } else {
                match layer["progress"].as_object() {
                    Some(p) => {
                        let drafts = layer["drafts"].as_u64().unwrap_or(0);
                        format!("{}/{} reviewed{}", p["done"], p["total"], if drafts > 0 { format!(" · {drafts} draft{}", if drafts == 1 { "" } else { "s" }) } else { String::new() })
                    }
                    None => "not opened in Bobby".into(),
                }
            };
            let mut flags: Vec<(String, Hsla)> = Vec::new();
            if open_state {
                if layer["restack"].as_bool().unwrap_or(false) {
                    flags.push(("needs restack".into(), l.risk));
                }
                match layer["decision"].as_str() {
                    Some("APPROVED") => flags.push(("approved".into(), l.ok)),
                    Some("CHANGES_REQUESTED") => flags.push(("changes requested".into(), l.risk)),
                    Some("REVIEW_REQUIRED") => flags.push(("review required".into(), l.muted)),
                    _ => {}
                }
                if let Some(n) = layer["unresolved"].as_u64().filter(|n| *n > 0) {
                    flags.push((format!("{n} unresolved"), l.muted));
                }
                match layer["checks"].as_str() {
                    Some("FAILURE") => flags.push(("checks failing".into(), l.risk)),
                    Some("PENDING") => flags.push(("checks running".into(), l.muted)),
                    Some("SUCCESS") => flags.push(("checks pass".into(), l.ok)),
                    _ => {}
                }
            }
            let url = layer["url"].as_str().unwrap_or("").to_string();
            let review = self.review.clone();
            list = list.child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded_md()
                    .border_l_2()
                    .border_color(if here { l.signal } else { l.bg.opacity(0.) })
                    .when(here, |row| row.bg(l.signal_soft))
                    .child(div().flex_none().size(px(9.)).rounded_full().when_some(dot, |d, c| d.bg(c)).when(dot.is_none(), |d| d.border_1().border_color(l.muted)).id(("dot", i)).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(state).build(window, cx)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(h_flex().gap_2().text_sm().child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(format!("#{}", layer["number"]))).child(div().flex_1().min_w_0().truncate().child(layer["title"].as_str().unwrap_or("").to_string())))
                            .child(div().text_xs().text_color(l.muted).truncate().child(format!("{} · {} · {how}", layer["author"].as_str().unwrap_or(""), layer["head"].as_str().unwrap_or("")))),
                    )
                    .children(flags.into_iter().map(|(text, colour)| div().flex_none().text_xs().text_color(colour).child(text)))
                    .when(!here, |row| {
                        row.child(Button::new(("open", i)).xsmall().outline().label("Open").on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let url = url.clone();
                            review.update(cx, |_, cx| cx.emit(Changed::OpenPr(url)));
                        }))
                    }),
            );
        }
        list = list.child(h_flex().gap_2().px_2().pt_1().text_xs().text_color(l.faint).child("↓").child(div().font_family(l.mono.clone()).child(trunk.clone())));
        // Next to merge: the lowest open PR, and what's in its way.
        let next = (source != "yours" || pr.onto.is_some()).then(|| layers.iter().find(|x| x["state"] == "OPEN")).flatten().map(|x| {
            let mut why: Vec<String> = Vec::new();
            if x["draft"].as_bool().unwrap_or(false) { why.push("it's a draft".into()); }
            if x["restack"].as_bool().unwrap_or(false) { why.push("it needs a restack".into()); }
            match x["decision"].as_str() {
                Some("CHANGES_REQUESTED") => why.push("changes were requested".into()),
                Some("REVIEW_REQUIRED") => why.push("it needs a review".into()),
                _ => {}
            }
            if let Some(n) = x["unresolved"].as_u64().filter(|n| *n > 0) {
                why.push(format!("{n} thread{} unresolved", if n == 1 { " is" } else { "s are" }));
            }
            match x["checks"].as_str() {
                Some("FAILURE") => why.push("its checks fail".into()),
                Some("PENDING") => why.push("its checks are running".into()),
                _ => {}
            }
            format!("Next to merge: #{}, the lowest open PR. {}", x["number"], if why.is_empty() { "Nothing in its way.".to_string() } else { format!("Waiting because {}.", why.join(", ")) })
        });
        let hint = match source.as_str() {
            "github" => "From GitHub's stack. Change it on GitHub, or with gh stack.".to_string(),
            "yours" => "Defined by you, in Bobby only: GitHub doesn't see it.".to_string(),
            _ => "Followed through branches: each PR's base is the branch of the one below.".to_string(),
        };
        // How this PR is compared, for a stack you defined.
        let layering = (source == "yours" && at > 0).then(|| {
            let (below, this) = (&layers[at - 1], &layers[at]);
            if below["head"] == this["base"] {
                None
            } else if let Some(onto) = pr.onto {
                Some(format!("#{me} is compared with the head of #{onto}, the PR below it, so you review only its own layer; on GitHub it still targets {}.", this["base"].as_str().unwrap_or("")))
            } else {
                Some(format!("#{me} isn't built on #{}'s commits, so it's compared with its base, as on GitHub.", below["number"]))
            }
        }).flatten();
        let moves = retargets(&stack);
        let edit_list: Vec<u64> = layers.iter().rev().filter_map(|x| x["number"].as_u64()).collect();
        v_flex()
            .gap_3()
            .child(list)
            .children(next.map(|text| div().text_sm().font_family(l.prose.clone()).child(text)))
            .child(div().text_xs().text_color(l.muted).font_family(l.prose.clone()).child(hint).children(layering.map(|t| div().pt_1().child(t))))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .when(source != "github", |row| {
                        row.child(Button::new("edit").label("Edit stack").on_click(cx.listener(move |this, _, _, cx| {
                            this.screen = StackScreen::Edit(edit_list.clone());
                            this.error = None;
                            cx.notify();
                        })))
                    })
                    .when(source == "yours" && !moves.is_empty(), |row| {
                        row.child(Button::new("retarget").label("Retarget on GitHub…").on_click(cx.listener(move |this, _, _, cx| {
                            this.screen = StackScreen::Retarget(moves.clone());
                            cx.notify();
                        })))
                    })
                    .when(source == "yours", |row| row.child(Button::new("remove").danger().label("Remove").on_click(cx.listener(|this, _, _, cx| this.save(Vec::new(), cx)))))
                    .child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))),
            )
            .into_any_element()
    }

    fn edit(&self, numbers: &[u64], cx: &mut Context<Self>) -> AnyElement {
        let l = crate::ui::look(cx);
        let r = self.review.read(cx);
        let (me, owner, repo) = (r.graph.pr.number, r.graph.pr.owner.clone(), r.graph.pr.repo.clone());
        let base = r.stack.as_ref().and_then(|s| s["trunk"].as_str().map(str::to_string)).or(r.graph.pr.base_ref.clone()).unwrap_or_else(|| "the base".into());
        let title_of = |n: u64| -> String {
            if n == me {
                format!("{} · this PR", r.graph.pr.title)
            } else {
                r.layer(n).and_then(|x| x["title"].as_str()).map(str::to_string).unwrap_or_default()
            }
        };
        let rows: Vec<(usize, u64, String)> = numbers.iter().enumerate().map(|(i, n)| (i, *n, title_of(*n))).collect();
        let count = numbers.len();
        v_flex()
            .gap_3()
            .child(div().text_sm().text_color(l.muted).font_family(l.prose.clone()).child(format!("Top first, the PR nearest {base} last. Kept in Bobby only: GitHub doesn't see it.")))
            .child(v_flex().gap_1().children(rows.into_iter().map(|(i, n, title)| {
                let shift = move |by: isize| move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    if let StackScreen::Edit(list) = &mut this.screen {
                        let j = i as isize + by;
                        if j >= 0 && (j as usize) < list.len() {
                            list.swap(i, j as usize);
                            cx.notify();
                        }
                    }
                };
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(l.line_soft)
                    .text_sm()
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(format!("#{n}")))
                    .child(div().flex_1().min_w_0().truncate().text_color(l.muted).child(title))
                    .child(Button::new(("up", i)).xsmall().ghost().label("↑").tooltip("Move up").disabled(i == 0).on_click(cx.listener(shift(-1))))
                    .child(Button::new(("down", i)).xsmall().ghost().label("↓").tooltip("Move down").disabled(i + 1 == count).on_click(cx.listener(shift(1))))
                    .when(n != me, |row| {
                        row.child(Button::new(("out", i)).xsmall().ghost().label("✕").tooltip("Take out").on_click(cx.listener(move |this, _, _, cx| {
                            if let StackScreen::Edit(list) = &mut this.screen {
                                list.remove(i);
                                cx.notify();
                            }
                        })))
                    })
            })))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(gpui_kit::component::input::Input::new(&self.input).small()))
                    .child(Button::new("top").small().label("on top").when(self.on_top, |b| b.primary()).on_click(cx.listener(|this, _, _, cx| {
                        this.on_top = true;
                        cx.notify();
                    })))
                    .child(Button::new("below").small().label("below").when(!self.on_top, |b| b.primary()).on_click(cx.listener(|this, _, _, cx| {
                        this.on_top = false;
                        cx.notify();
                    })))
                    .child(Button::new("add").small().label("Add").on_click(cx.listener(move |this, _, window, cx| {
                        let text = this.input.read(cx).value().to_string();
                        let Some(n) = pr_number(&text, &owner, &repo) else {
                            // A link to a PR somewhere else says so: a stack lives in one repository.
                            let elsewhere = text.contains("github.com/") && text.contains("/pull/");
                            this.error = Some(if elsewhere { format!("Only PRs in {owner}/{repo}: a stack lives in one repo") } else { "A PR's number (1234 or #1234) or its GitHub link".into() });
                            return cx.notify();
                        };
                        if let StackScreen::Edit(list) = &mut this.screen {
                            if list.contains(&n) {
                                this.error = Some(format!("#{n} is in the stack already"));
                            } else {
                                if this.on_top { list.insert(0, n) } else { list.push(n) }
                                this.error = None;
                                this.input.update(cx, |input, cx| input.set_value("", window, cx));
                            }
                        }
                        cx.notify();
                    }))),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(l.risk).child(e)))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(Button::new("cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.screen = StackScreen::List;
                        this.error = None;
                        cx.notify();
                    })))
                    .child(Button::new("save").primary().label(if self.busy { "Saving…" } else { "Save" }).disabled(self.busy).on_click(cx.listener(|this, _, _, cx| {
                        if let StackScreen::Edit(list) = &this.screen {
                            let list = list.clone();
                            this.save(list, cx);
                        }
                    }))),
            )
            .into_any_element()
    }
}

impl Render for StackView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        match &self.screen {
            StackScreen::List => self.list(cx),
            StackScreen::Edit(numbers) => {
                let numbers = numbers.clone();
                self.edit(&numbers, cx)
            }
            StackScreen::Retarget(moves) => {
                let k = moves.len();
                v_flex()
                    .gap_3()
                    .child(div().text_sm().font_family(l.prose.clone()).child("Sets each PR's base on GitHub to the branch of the PR below it, so GitHub too shows each one's own changes, and merges them in order. Everyone sees the change; you need write access to each PR."))
                    .child(v_flex().gap_1().children(moves.iter().map(|(n, from, to)| h_flex().gap_2().text_sm().child(div().font_weight(FontWeight::SEMIBOLD).child(format!("#{n}"))).child(div().font_family(l.mono.clone()).text_color(l.muted).child(format!("{from} → {to}"))))))
                    .child(div().text_xs().text_color(l.muted).font_family(l.prose.clone()).child("Once they all are, the branches are the stack: Bobby follows them, and the stack you defined goes."))
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(Button::new("cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                                this.screen = StackScreen::List;
                                cx.notify();
                            })))
                            .child(Button::new("go").primary().disabled(self.busy).label(if self.busy { "Retargeting…".to_string() } else if self.failed { "Try again".to_string() } else { format!("Retarget {k} PR{}", if k == 1 { "" } else { "s" }) }).on_click(cx.listener(|this, _, _, cx| this.retarget(cx)))),
                    )
                    .into_any_element()
            }
            StackScreen::Retargeted(lines) => v_flex()
                .gap_3()
                .children(lines.iter().map(|t| div().text_sm().child(t.clone())))
                .child(h_flex().justify_end().child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))))
                .into_any_element(),
        }
    }
}

// ── What's new ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// What's been added, oldest first: each offered once, as a chip at the end of the key hints.
pub const NEWS: [(&str, &str, &str); 7] = [
    ("palette", "Command palette", "⌘K searches every command, core, file and page, and runs what you pick."),
    ("tour", "A quick tour", "Let me show you how the walk, the views and the keys fit together, in four quick tips. You'll find it on {help} whenever you want it again."),
    ("inspect", "Inspect a name", "⌘-click a function, class or variable in the code to see where it's declared, its type and its code, in a window over the review. ⌘-click inside to go deeper, esc to come back."),
    ("uses", "Where it's used", "⌘⇧-click a name to list everywhere it's used: in the diff first, then elsewhere in the PR's files, then the rest of the codebase. Click a use to go there, or to read it right in the window."),
    ("keys", "Your own keys", "Bind any action to the keys you like: {help}, then Customize keys, or search \"keyboard shortcuts\" with ⌘K."),
    ("commits", "Review some of a PR's commits", "The commits under review sit in the bar under the top, as 4a16...c2dd. Click them to pick one commit, or everything between two, as a review of its own."),
    ("motion", "Motion: Off, all of it", "Prefer nothing moving? Set Motion to Off in Settings, or search \"motion\" with ⌘K. It now stops scrolls gliding too, so moving between files is instant."),
];

/// The oldest piece of news you haven't seen.
pub fn unseen_news(review: &Review) -> Option<(&'static str, &'static str, &'static str)> {
    let seen: Vec<&str> = review.settings.get("news").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    NEWS.iter().find(|n| !seen.contains(&n.0)).copied()
}

/// What a language server would bring, and the choices: install it (Bobby can) or how to (you do), not now, never.
pub fn server_card(review: Entity<Review>, id: String, window: &mut Window, cx: &mut App) {
    let Some(server) = review.read(cx).servers.iter().find(|s| s["id"] == id.as_str()).cloned() else { return };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let (title, state) = (text(&server["title"]), text(&server["state"]));
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = crate::ui::look(cx);
        let para = |t: String| div().text_sm().text_color(l.muted).child(t);
        let act = |name: &'static str, label: String, choice: &'static str, never: bool, primary: bool| {
            let (review, id) = (review.clone(), id.clone());
            let button = Button::new(name).label(label).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                review.update(cx, |r, cx| r.server_act(choice, id.clone(), never, cx));
            });
            if primary { button.primary() } else { button }
        };
        let later = |row: Div| row.child(act("later", "Not now".into(), "decline", false, false)).child(act("never", format!("Never for {title}"), "decline", true, false));
        let why = para(format!("With it, ⌘-click and hover know locals, methods called on values, and types in {title} code. Without it, they find what imports can."));
        let body = v_flex().gap_3();
        let (heading, body) = match state.as_str() {
            "consent" => {
                let fact = |name: &'static str, what: String| h_flex().gap_3().text_sm().child(div().w(px(70.)).flex_none().text_color(l.muted).child(name)).child(div().flex_1().child(what));
                (
                    format!("Set up {title} types?"),
                    body.child(why)
                        .child(v_flex().gap_1().child(fact("Installs", text(&server["offer"]["from"]))).child(fact("Size", text(&server["offer"]["size"]))).child(fact("Into", "~/.bobby/servers".into())).child(fact("Runs", "Only while Bobby does. It reads the PR's code and never runs it.".into())))
                        .child(later(h_flex().gap_2().child(act("install", "Install".into(), "install", false, true)))),
                )
            }
            "missing" => {
                let command = text(&server["command"]);
                let mut row = h_flex().gap_2();
                if !command.is_empty() {
                    let copied = command.clone();
                    row = row
                        .child(Button::new("copy").label("Copy command").on_click({
                            let review = review.clone();
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                                review.update(cx, |_, cx| cx.emit(Changed::Toast("Copied. Run it in a terminal, then Check again.".into())));
                            }
                        }))
                        .child(act("check", "Check again".into(), "check", false, true));
                }
                (
                    format!("{title} types need setup"),
                    body.child(why).child(para(text(&server["hint"]))).when(!command.is_empty(), |body| body.child(div().p_2().rounded_md().bg(l.raised).font_family(l.mono.clone()).text_xs().child(command.clone()))).child(later(row)),
                )
            }
            _ => (
                format!("{title} types are off"),
                body.child(para(format!("The {title} language server isn't running: {}", text(&server["error"])))).child(para("⌘-click and hover still find what imports can.".into())).child(later(h_flex().gap_2().child(act("again", "Try again".into(), "install", false, true)))),
            ),
        };
        dialog.title(heading).w(px(520.)).child(body)
    });
}

// ── Claude's references ─────────────────────────────────────────────────────────────────────────────────────────────

/// A reference to code in what Claude writes (`ref://head/src/a.ts#L3-L9`): the side ("head" or "base"), the path,
/// and the lines.
pub fn parse_ref(url: &str) -> Option<(String, String, u32, u32)> {
    let rest = url.strip_prefix("ref://")?;
    let (side, rest) = rest.split_once('/')?;
    let (path, lines) = rest.rsplit_once("#L")?;
    let (from, to): (u32, u32) = match lines.split_once("-L") {
        Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        None => (lines.parse().ok()?, lines.parse().ok()?),
    };
    let path = path.split('/').map(|part| urlencoding_decode(part)).collect::<Vec<_>>().join("/");
    matches!(side, "head" | "base").then(|| (side.to_string(), path, from, to.max(from)))
}

fn urlencoding_decode(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&part[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| part.to_string())
}

/// Markdown from Claude: its references to code open here, other links in the browser.
pub fn claude_md(id: impl Into<SharedString>, text: String, review: &Entity<Review>) -> gpui_kit::component::text::TextView {
    let review = review.clone();
    gpui_kit::component::text::TextView::markdown(id.into(), text).selectable(true).on_link_click(move |url, _, window, cx| match parse_ref(url) {
        Some((side, path, from, to)) => open_ref(review.clone(), path, side == "base", from, to, window, cx),
        None => crate::ui::open_url(url, cx),
    })
}

/// A reference's code: its lines marked, eight around them, and what the PR changed in that file highlighted (added
/// lines at the head, removed ones before the PR); a way to the page showing it, and to GitHub.
pub fn open_ref(review: Entity<Review>, path: String, base: bool, from: u32, to: u32, window: &mut Window, cx: &mut App) {
    let (client, id) = {
        let r = review.read(cx);
        (r.client.clone(), r.id.clone())
    };
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let file = path.clone();
        let lines = cx.background_spawn(async move { client.file(&id, &file, base) }).await.ok();
        cx.update_window(handle, move |_, window, cx| {
            let r = review.read(cx);
            let (t, mark) = if base { ("-", "−") } else { ("+", "+") };
            let changed: std::collections::HashSet<u32> = r.graph.hunks.iter().filter(|h| h.file == path).flat_map(|h| &h.lines).filter(|l| l.t == t).filter_map(|l| if base { l.o } else { l.n }).collect();
            let in_pr = r.graph.files.iter().any(|f| f.path == path);
            let pid = (!base).then(|| r.pid_at(&path, Some(from))).flatten();
            let pr = &r.graph.pr;
            let sha = if base { &pr.base_sha } else { &pr.head_sha };
            let github = (!pr.local()).then(|| format!("https://github.com/{}/{}/blob/{sha}/{path}#L{from}{}", pr.owner, pr.repo, if to > from { format!("-L{to}") } else { String::new() }));
            let name = format!("{}:{from}{}", path.rsplit('/').next().unwrap_or(&path), if to > from { format!("–{to}") } else { String::new() });
            let span = if to > from { format!("lines {from}–{to}") } else { format!("line {from}") };
            let when = if base { "before the PR" } else if in_pr { "after the PR" } else { "at the PR's head" };
            let mut where_ = format!("{path} · {span} · {when}");
            if !changed.is_empty() {
                where_.push_str(if base { " · removed lines highlighted" } else { " · added lines highlighted" });
            }
            let (review, path) = (review.clone(), path.clone());
            // How far it shows: 8 lines either side to begin with, 20 more a click.
            let total = lines.as_ref().map_or(0, |all| all.len() as u32);
            let shown = std::rc::Rc::new(Cell::new((from.saturating_sub(8).max(1), (to + 8).min(total))));
            // Coloured as the diff is: the file's colours worked out once (as far as 5000 lines), split by line.
            let styles = lines.as_ref().map(|all| colours(&all[..all.len().min(5000)], path.rsplit('.').next().unwrap_or(""), cx)).unwrap_or_default();
            // What was held as the button went down on the code: the click itself doesn't say.
            let held: std::rc::Rc<Cell<Modifiers>> = Default::default();
            let (first_time, focus) = (Cell::new(true), cx.focus_handle());
            window.open_dialog(cx, move |dialog, window, cx| {
                if first_time.replace(false) {
                    focus.focus(window, cx);
                }
                let l = crate::ui::look(cx);
                let in_diff = pid.clone().map(|_| {
                    let (review, path) = (review.clone(), path.clone());
                    move |window: &mut Window, cx: &mut App| {
                        // Every window goes, the one it was opened from too: the diff is what you asked to see.
                        window.close_all_dialogs(cx);
                        review.update(cx, |r, cx| {
                            if r.settings["view"] != "diff" {
                                r.set_view("diff", cx);
                            }
                            r.go_to_line(&path, Some(from), 2, cx)
                        });
                    }
                });
                let by_key = in_diff.clone();
                let mut body = v_flex()
                    .track_focus(&focus)
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if let ("o", Some(go)) = (event.keystroke.key.as_str(), &by_key) {
                            cx.stop_propagation();
                            go(window, cx);
                        }
                    })
                    .gap_2()
                    .child(div().text_xs().text_color(l.muted).child(where_.clone()));
                body = match &lines {
                    None => body.child(div().text_sm().text_color(l.muted).child("This code can't be read here.")),
                    Some(all) => {
                        let (first, last) = shown.get();
                        let more = |id: &'static str, text: String, up: bool| {
                            let shown = shown.clone();
                            div().id(id).px_2().py_0p5().text_color(l.muted).cursor_pointer().hover(|row| row.text_color(l.text)).child(text).on_click(move |_, window, _| {
                                let (first, last) = shown.get();
                                shown.set(if up { (first.saturating_sub(20).max(1), last) } else { (first, (last + 20).min(total)) });
                                window.refresh();
                            })
                        };
                        body.child(
                            v_flex().id("ref-code").max_h(px(460.)).overflow_y_scrollbar().rounded_md().border_1().border_color(l.line).bg(l.raised).font_family(l.mono.clone()).text_xs().py_1().when(first > 1, |code| code.child(more("ref-up", format!("⋯ {} lines above", first - 1), true))).children((first..=last).filter_map(|k| {
                                let text = all.get(k as usize - 1)?.clone();
                                let (at, chg) = (k >= from && k <= to, changed.contains(&k));
                                // At the head, a name takes a ⌘-click (⌘⇧ for its uses), as anywhere in the code:
                                // the inspector opens over this. Code from before the PR isn't at the head: it can't.
                                let (ranges, word, down, held, review, path) = (names(&text), text.clone(), held.clone(), held.clone(), review.clone(), path.clone());
                                let spots = ranges.clone();
                                let code = InteractiveText::new(("ref", k as usize), StyledText::new(if text.is_empty() { " ".to_string() } else { text.clone() }).with_highlights(styles.get(k as usize - 1).cloned().unwrap_or_default())).on_click(ranges, move |ix, window, cx| {
                                    let held = held.get();
                                    let Some(range) = spots.get(ix).filter(|_| held.platform && !base) else { return };
                                    let col = word[..range.start].encode_utf16().count();
                                    inspect(review.clone(), path.clone(), k, col, word[range.clone()].to_string(), held.shift, window, cx);
                                });
                                Some(
                                    h_flex()
                                        .px_2()
                                        .gap_2()
                                        // What the PR changed on this side is tinted, as in the diff; the referenced lines marked over it.
                                        .when(chg, |row| row.bg(if base { l.risk } else { l.ok }.opacity(0.12)))
                                        .when(at, |row| row.bg(l.signal_soft))
                                        .child(div().w(px(36.)).flex_none().text_color(l.faint).child(k.to_string()))
                                        .child(div().w(px(10.)).flex_none().text_color(if base { l.risk } else { l.ok }).child(if chg { mark } else { "" }))
                                        .child(div().flex_1().min_w_0().whitespace_nowrap().on_mouse_down(MouseButton::Left, move |event, _, _| down.set(event.modifiers)).child(code)),
                                )
                            }))
                            .when(last < total, |code| code.child(more("ref-down", format!("⋯ {} lines below", total - last), false))),
                        )
                    }
                };
                let actions = h_flex()
                    .gap_2()
                    .children(in_diff.map(|go| Button::new("ref-diff").small().outline().label("Show in diff").tooltip("Show it in the diff (o)").on_click(move |_, window, cx| go(window, cx))))
                    .children(github.clone().map(|url| Button::new("ref-github").small().ghost().label("GitHub ↗").on_click(move |_, _, cx| crate::ui::open_url(&url, cx))));
                let actions = actions.child(div().flex_1()).child(div().text_xs().text_color(l.faint).child(if pid.is_some() { "o to show it in the diff · esc to close" } else { "esc to close" }));
                dialog.title(h_flex().gap_2().child(div().font_family(l.mono.clone()).child(name.clone())).child(div().px_1p5().rounded_full().border_1().border_color(l.line).text_xs().text_color(l.muted).child(if base { "before" } else { "code" }))).w(px(760.)).child(body.child(actions))
            });
        })
        .ok();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{parse_ref, typed_pr};

    #[test]
    fn a_typed_link_to_a_commit_names_that_commit() {
        let o = |owner: &str, repo: &str, n: u64, at: &str| Some((owner.to_string(), repo.to_string(), n, at.to_string()));
        assert_eq!(typed_pr("https://github.com/a/b/pull/12/commits/3E6D41B551A9a04bab0e?w=1", "", ""), o("a", "b", 12, "@3e6d41b"));
        assert_eq!(typed_pr("https://github.com/a/b/pull/12/changes/ba08e21adbdbf..3e6d41b551a9", "", ""), o("a", "b", 12, "@ba08e21..3e6d41b"));
        assert_eq!(typed_pr("https://github.com/a/b/pull/12/files", "", ""), o("a", "b", 12, ""));
        assert_eq!(typed_pr("a/b#12", "", ""), o("a", "b", 12, ""));
        assert_eq!(typed_pr("#7", "c", "d"), o("c", "d", 7, ""));
        assert_eq!(typed_pr("#7", "", ""), None);
    }

    #[test]
    fn a_reference_names_its_side_path_and_lines() {
        assert_eq!(parse_ref("ref://head/src/math.ts#L1-L3"), Some(("head".into(), "src/math.ts".into(), 1, 3)));
        assert_eq!(parse_ref("ref://base/src/a%20b.ts#L7"), Some(("base".into(), "src/a b.ts".into(), 7, 7)));
    }

    #[test]
    fn other_links_are_not_references() {
        assert_eq!(parse_ref("https://github.com"), None);
        assert_eq!(parse_ref("ref://elsewhere/a.ts#L1"), None);
    }
}
