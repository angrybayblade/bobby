//! Conversation: the PR's description, comments, reviews and checks, as on GitHub (native/WEBAPP.md §4.2). Read
//! live from GitHub through the server, not from the graph.
use crate::api::{ago, Check, Conversation, Reaction, Thread, TimelineItem};
use crate::model::{Changed, Review};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const REACTIONS: [(&str, &str); 8] = [("THUMBS_UP", "👍"), ("THUMBS_DOWN", "👎"), ("LAUGH", "😄"), ("HOORAY", "🎉"), ("CONFUSED", "😕"), ("HEART", "❤️"), ("ROCKET", "🚀"), ("EYES", "👀")];

pub struct ConversationView {
    review: Entity<Review>,
    data: Option<Conversation>,
    error: Option<String>,
    comment: Entity<TextareaState>,
    /// The threads being replied to (each by its first comment's id), and what's being written in each: a box per
    /// thread, kept while the view is, as the web keeps a draft per composer.
    replies: Vec<(String, Entity<TextareaState>)>,
    /// The boxes being posted (`new`, or `r:<first comment id>`): their button says so meanwhile.
    posting: std::collections::HashSet<String>,
    /// Why posting a box failed, by the same keys: said in it, under what you wrote, which stays to send again.
    errors: HashMap<String, String>,
    /// The comment box has been posted: emptied the next time it's drawn.
    posted: bool,
    /// A box was sent, whatever came of it: it lets go of the keys at the next draw, as the web's does, so j and k
    /// move through the thread again.
    sent: bool,
    /// Threads you've opened or folded yourself; the rest are open unless resolved or outdated.
    folds: HashMap<String, bool>,
    /// The thread, drawn an item at a time as it scrolls by: only what's on screen is laid out. `rows` are its items.
    list: ListState,
    rows: Vec<Row>,
    /// The item j and k last went to.
    item: usize,
    /// A comment of yours being edited (its id), and one a second click deletes.
    editing: Option<(String, Entity<TextareaState>)>,
    confirm: Option<String>,
    /// Why the last save of the comment being edited failed: said under its box, which stays open.
    edit_error: Option<String>,
    /// The comment you're choosing a reaction for.
    picking: Option<String>,
    /// A thread just scrolled to the top, moved to the middle once it's measured, as the web centres it; and the frames tried.
    centre: Option<(usize, u8)>,
    _subscriptions: Vec<Subscription>,
}

impl ConversationView {
    pub fn new(review: Entity<Review>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let comment = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 12).placeholder("Leave a comment on this PR"));
        let subscriptions = vec![
            cx.subscribe(&review, |this: &mut Self, _, change: &Changed, cx| {
                if matches!(change, Changed::Comments) {
                    this.load(true, cx);
                }
            }),
            cx.subscribe(&comment, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                    this.post_comment(cx);
                }
            }),
        ];
        let mut view = Self { review, data: None, error: None, comment, replies: Vec::new(), posting: Default::default(), errors: HashMap::new(), posted: false, sent: false, folds: HashMap::new(), list: ListState::new(0, ListAlignment::Top, px(600.)), rows: Vec::new(), item: 0, editing: None, confirm: None, picking: None, edit_error: None, centre: None, _subscriptions: subscriptions };
        view.load(false, cx);
        // GitHub moves on while you read: ask again every half minute.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            if this.update(cx, |this, cx| this.load(false, cx)).is_err() {
                return;
            }
        })
        .detach();
        view
    }

    /// j and k: to the next or previous item of the thread, its top at the top.
    pub fn step(&mut self, by: i32, cx: &mut Context<Self>) {
        // The description, each comment and review, and the comment box are the stops; the next one down from the
        // top of where you've scrolled to, or the one before the one you're in.
        let stops: Vec<usize> = self.rows.iter().enumerate().filter(|(_, row)| matches!(row, Row::Description | Row::Comment(_) | Row::Verdict(_) | Row::Pending | Row::Composer)).map(|(i, _)| i).collect();
        if stops.is_empty() {
            return;
        }
        let top = self.list.logical_scroll_top().item_ix;
        let below = stops.iter().position(|row| *row > top).unwrap_or(stops.len()) as i32;
        self.item = stops[(if by > 0 { below } else { below - 2 }).clamp(0, stops.len() as i32 - 1) as usize];
        self.list.scroll_to(ListOffset { item_ix: self.item, offset_in_item: px(0.) });
        cx.notify();
    }

    fn load(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            if r.graph.pr.local() {
                return;
            }
            (r.client.clone(), r.id.clone())
        };
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.review::<Conversation>(&id, if fresh { "conversation?fresh" } else { "conversation" }) }).await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(mut data) => {
                        // In the order things happened, whatever order GitHub lists them in.
                        data.timeline.sort_by(|a, b| a.created_at.cmp(&b.created_at));
                        this.data = Some(data);
                        this.error = None;
                    }
                    // A refresh that fails keeps what's shown.
                    Err(error) if this.data.is_none() => this.error = Some(error),
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Posts a box: `key` is `new` for the comment box, `r:<first comment id>` for a thread's reply.
    fn send(&mut self, key: String, route: &'static str, body: Value, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        self.posting.insert(key.clone());
        cx.notify();
        let review = self.review.clone();
        cx.spawn(async move |this, cx| {
            let sent = cx.background_spawn(async move { client.send::<Value>(&id, route, body) }).await;
            this.update(cx, |this, cx| {
                this.posting.remove(&key);
                this.sent = true;
                match sent {
                    Ok(_) => {
                        this.load(true, cx);
                        this.errors.remove(&key);
                        // What was written has gone: its box empties. A failure keeps it, to send again.
                        match key.strip_prefix("r:") {
                            None => this.posted = true,
                            Some(first) => {
                                this.replies.retain(|r| r.0 != first);
                                review.update(cx, |r, cx| r.reread_discussion(cx));
                            }
                        }
                    }
                    // Said in the box, where what you wrote waits to be sent again.
                    Err(error) => {
                        this.errors.insert(key, error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn post_comment(&mut self, cx: &mut Context<Self>) {
        let text = self.comment.read(cx).value().trim().to_string();
        if text.is_empty() || self.posting.contains("new") {
            return;
        }
        self.send("new".into(), "conversation/comment", json!({ "body": text }), cx);
    }

    fn post_reply(&mut self, to: &str, cx: &mut Context<Self>) {
        let Some((_, input)) = self.replies.iter().find(|r| r.0 == to).cloned() else { return };
        let (text, key) = (input.read(cx).value().trim().to_string(), format!("r:{to}"));
        if !text.is_empty() && !self.posting.contains(&key) {
            self.send(key, "conversation/reply", json!({ "body": text, "to": to }), cx);
        }
        cx.notify();
    }

    /// Under a box: why posting it failed, else how to post it.
    fn hint(&self, key: &str, cx: &App) -> Div {
        match self.errors.get(key) {
            Some(error) => div().flex_1().min_w_0().text_xs().text_color(cx.theme().red).child(error.clone()),
            None => div().flex_1().text_xs().text_color(cx.theme().muted_foreground).child("Markdown · ⌘+enter posts"),
        }
    }

    fn reactions(&self, key: &str, node: &Option<String>, list: &[Reaction], cx: &mut Context<Self>) -> Div {
        let mut row = h_flex().gap_1().flex_wrap();
        let Some(node) = node else { return row };
        let picking = self.picking.as_deref() == Some(key);
        for (kind, emoji) in REACTIONS {
            let found = list.iter().find(|r| r.content == kind);
            // While you're choosing, every reaction is offered; else the ones given.
            if found.is_none() && !picking {
                continue;
            }
            let (review, node, mine, count) = (self.review.clone(), node.clone(), found.is_some_and(|r| r.mine), found.map_or(0, |r| r.count));
            row = row.child(
                Button::new(SharedString::from(format!("react:{key}:{kind}")))
                    .xsmall()
                    .label(if count > 0 { format!("{emoji} {count}") } else { emoji.to_string() })
                    .when(mine, |b| b.primary())
                    .when(!mine, |b| b.outline())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picking = None;
                        this.review.update(cx, |r, cx| r.react(node.clone(), kind.to_string(), !mine, cx));
                        let _ = &review;
                        cx.notify();
                    })),
            );
        }
        let key = key.to_string();
        row.child(Button::new(SharedString::from(format!("pick:{key}"))).xsmall().ghost().label("☺").tooltip("Add a reaction").on_click(cx.listener(move |this, _, _, cx| {
            this.picking = if this.picking.as_deref() == Some(key.as_str()) { None } else { Some(key.clone()) };
            cx.notify();
        })))
    }

    fn avatar(&self, login: &str, avatar: &Option<String>, size: f32, cx: &App) -> Img {
        img(self.review.read(cx).client.avatar(avatar.as_deref().unwrap_or(login))).size(px(size)).rounded_full().flex_none()
    }

    /// Edit and Delete, on a comment of yours: `kind` is "issue" for a comment on the PR, "review" for one on code.
    fn own_actions(&self, kind: &'static str, id: &str, author: &str, body: &str, cx: &mut Context<Self>) -> Option<Div> {
        let mine = self.review.read(cx).me.as_ref().is_some_and(|me| me.login == author);
        if !mine || self.editing.as_ref().is_some_and(|e| e.0 == id) {
            return None;
        }
        let sure = self.confirm.as_deref() == Some(id);
        let (edit_id, delete_id, body) = (id.to_string(), id.to_string(), body.to_string());
        Some(
            h_flex()
                .gap_1()
                .child(Button::new(SharedString::from(format!("edit:{id}"))).xsmall().ghost().label("Edit").on_click(cx.listener(move |this, _, window, cx| {
                    let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 12).default_value(body.clone()));
                    input.update(cx, |state, cx| {
                        state.focus(window, cx);
                        let end = state.value().len();
                        state.set_selected_range(end..end, cx);
                    });
                    // ⌘↵ saves.
                    let id = edit_id.clone();
                    cx.subscribe(&input, move |this: &mut Self, input, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::PressEnter { secondary: true, .. }) && this.editing.as_ref().is_some_and(|e| e.0 == id) {
                            let body = input.read(cx).value().trim().to_string();
                            this.save_edit(kind, id.clone(), body, cx);
                        }
                    })
                    .detach();
                    this.editing = Some((edit_id.clone(), input));
                    this.edit_error = None;
                    cx.notify();
                })))
                .child(Button::new(SharedString::from(format!("gone:{id}"))).xsmall().ghost().label(if sure { "Delete it? Click again" } else { "Delete" }).on_click(cx.listener(move |this, _, _, cx| {
                    if sure {
                        this.confirm = None;
                        this.review.update(cx, |r, cx| r.delete_posted(kind, &delete_id, cx));
                    } else {
                        this.confirm = Some(delete_id.clone());
                        // Asked once: it stops asking after four seconds.
                        let asked = delete_id.clone();
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                            this.update(cx, |this, cx| {
                                if this.confirm.as_ref() == Some(&asked) {
                                    this.confirm = None;
                                    cx.notify();
                                }
                            })
                            .ok();
                        })
                        .detach();
                    }
                    cx.notify();
                }))),
        )
    }

    /// Saves an edit to a comment of yours on GitHub. The box closes once it's saved; a failed save keeps it open
    /// with what went wrong, and an empty one does nothing, as on the web.
    fn save_edit(&mut self, kind: &'static str, id: String, body: String, cx: &mut Context<Self>) {
        if body.is_empty() {
            return;
        }
        let me = cx.entity().downgrade();
        self.review.update(cx, |r, cx| {
            r.edit_posted(kind, &id.clone(), body, cx, move |failed, cx| {
                me.update(cx, |this, cx| {
                    if this.editing.as_ref().is_some_and(|e| e.0 == id) {
                        match failed {
                            None => {
                                this.editing = None;
                                this.edit_error = None;
                            }
                            Some(error) => this.edit_error = Some(format!("Couldn't save it: {error}")),
                        }
                        cx.notify();
                    }
                })
                .ok();
            })
        });
    }

    /// A comment's text; or, while you're editing it, the box and its Save.
    fn body_of(&self, kind: &'static str, id: &str, body: &str, html: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let Some((_, input)) = self.editing.clone().filter(|e| e.0 == id) else {
            return div().font_family(crate::ui::look(cx).prose).child(super::code::gh_body(format!("body:{id}"), html, body.to_string(), &self.review)).into_any_element();
        };
        let (id, saved) = (id.to_string(), input.clone());
        v_flex()
            .gap_1()
            // Esc cancels the edit, and goes no further.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.editing = None;
                    this.edit_error = None;
                    cx.notify();
                }
            }))
            .child(Textarea::new(&input))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .children(self.edit_error.clone().map(|error| div().flex_1().min_w_0().text_xs().text_color(cx.theme().red).child(error)))
                    .child(Button::new("edit-cancel").xsmall().ghost().label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.editing = None;
                        this.edit_error = None;
                        cx.notify();
                    })))
                    .child(Button::new("edit-save").xsmall().primary().label("Save").on_click(cx.listener(move |this, _, _, cx| {
                        let body = saved.read(cx).value().trim().to_string();
                        this.save_edit(kind, id.clone(), body, cx);
                    }))),
            )
            .into_any_element()
    }

    /// A card with a header line and a Markdown body.
    fn card(&self, key: &str, login: &str, avatar: &Option<String>, verb: &str, at: &str, body: &str, html: Option<&str>, node: &Option<String>, reactions: &[Reaction], cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        h_flex().items_start().gap_3().child(self.avatar(login, avatar, 32., cx)).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .child(h_flex().gap_1p5().px_3().py_2().bg(theme.muted).rounded_t_md().border_b_1().border_color(theme.border).text_sm().child(div().font_weight(FontWeight::SEMIBOLD).child(login.to_string())).child(div().text_color(theme.muted_foreground).child(format!("{verb} {}", ago(at)))))
                .child(v_flex().gap_2().px_3().py_2().child(if body.trim().is_empty() { div().italic().text_color(theme.muted_foreground).child("No description provided.").into_any_element() } else { super::code::gh_body(format!("body:{key}"), html, body.to_string(), &self.review).into_any_element() }).child(self.reactions(key, node, reactions, cx))),
        )
    }

    fn thread(&self, thread: &Thread, cx: &mut Context<Self>) -> AnyElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, panel, mono) = (theme.muted_foreground, theme.border, theme.muted, theme.mono_font_family.clone());
        let open = self.folds.get(&thread.id).copied().unwrap_or(!(thread.resolved || thread.outdated));
        let first = thread.comments.first().map(|c| c.id.clone());
        let place = match (thread.start_line, thread.line) {
            (Some(start), Some(line)) if start != line => format!("{}:{start}–{line}", thread.path),
            (_, Some(line)) => format!("{}:{line}", thread.path),
            _ => thread.path.clone(),
        };
        let page = review.pid_at(&thread.path, thread.line).filter(|_| !thread.outdated);
        let tag = |text: &'static str| div().flex_none().px_1p5().rounded_full().border_1().border_color(border).text_xs().text_color(muted).child(text);
        let id = thread.id.clone();
        let mut block = v_flex().rounded_md().border_1().border_color(border).child(
            h_flex()
                .id(SharedString::from(format!("thread:{}", thread.id)))
                .gap_2()
                .px_3()
                .py_1p5()
                .bg(panel)
                .rounded_t_md()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.folds.insert(id.clone(), !open);
                    cx.notify();
                }))
                .child(div().flex_1().min_w_0().truncate().font_family(mono.clone()).text_xs().child(place))
                .when(thread.resolved, |row| row.child(tag("Resolved")))
                .when(thread.outdated, |row| row.child(tag("Outdated")))
                .when(!open, |row| row.child(div().flex_none().text_xs().text_color(muted).child(format!("{} comment{}", thread.comments.len(), if thread.comments.len() == 1 { "" } else { "s" }))))
                .children(page.map(|pid| {
                    let model = self.review.clone();
                    Button::new(SharedString::from(format!("code:{}", thread.id))).xsmall().ghost().label("View code →").tooltip("Open this code in the Diff view").on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        model.update(cx, |r, cx| {
                            r.set_focus(&pid, Some(1), cx);
                            r.set_view("diff", cx);
                        })
                    })
                })),
        );
        if !open {
            return block.into_any_element();
        }
        // The lines it's on, as they were when it was written: the end of the hunk GitHub kept.
        let marked = match (thread.start_line, thread.line) {
            (Some(start), Some(line)) if line >= start => (line - start + 1) as usize,
            _ => 1,
        };
        // Each line with its numbers as they were then: old and new, counted from the hunk's heading.
        let mut lines = thread.hunk.lines();
        let heading = lines.next().unwrap_or("");
        let start = |sign: char| heading.split(sign).nth(1).and_then(|rest| rest.split([',', ' ']).next()).and_then(|n| n.parse::<u32>().ok());
        let (mut old, mut new) = (start('-').unwrap_or(1), start('+').unwrap_or(1));
        let rows: Vec<(char, Option<u32>, Option<u32>, &str)> = lines
            .filter(|l| !l.is_empty() && !l.starts_with('\\') && !l.starts_with("@@"))
            .map(|l| {
                let kind = l.chars().next().unwrap_or(' ');
                let text = l.get(1..).unwrap_or("");
                match kind {
                    '+' => {
                        new += 1;
                        ('+', None, Some(new - 1), text)
                    }
                    '-' => {
                        old += 1;
                        ('-', Some(old - 1), None, text)
                    }
                    _ => {
                        old += 1;
                        new += 1;
                        (' ', Some(old - 1), Some(new - 1), text)
                    }
                }
            })
            .collect();
        let keep = marked.clamp(4, 20).min(rows.len());
        if keep > 0 {
            let hidden = rows.len() - keep;
            let number = |n: Option<u32>| div().w(px(38.)).flex_none().text_right().text_color(muted).child(n.map(|n| n.to_string()).unwrap_or_default());
            block = block.child(
                v_flex()
                    .py_1()
                    .border_t_1()
                    .border_color(border)
                    .font_family(mono)
                    .text_xs()
                    .when(hidden > 0 && marked > 20, |code| code.child(div().px_3().text_color(muted).child(format!("{hidden} more lines above"))))
                    .children(rows[hidden..].iter().enumerate().map(|(i, (kind, o, n, text))| {
                        let on = i + marked >= keep;
                        let bg = match kind {
                            '+' => Some(theme.green_light),
                            '-' => Some(theme.red_light),
                            _ => None,
                        };
                        h_flex()
                            .gap_2()
                            .pr_3()
                            .when_some(bg, |line, bg| line.bg(bg))
                            .when(!on, |line| line.text_color(muted))
                            .child(number(*o))
                            .child(number(*n))
                            .child(div().w(px(10.)).flex_none().child(match kind {
                                '+' => "+",
                                '-' => "−",
                                _ => " ",
                            }))
                            .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().child(text.to_string()))
                    })),
            );
        }
        for c in &thread.comments {
            block = block.child(
                v_flex()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(border)
                    .child(h_flex().gap_2().text_sm().child(self.avatar(&c.author.login, &c.author.avatar, 20., cx)).child(div().font_weight(FontWeight::SEMIBOLD).child(c.author.login.clone())).child(div().text_xs().text_color(muted).child(ago(&c.created_at))).child(div().flex_1()).children(self.own_actions("review", &c.id, &c.author.login, &c.body, cx)).children(out(format!("out:{}", c.id), &c.url, muted)))
                    .child({
                        // A suggestion reads as the change it asks for, when its lines are in the diff.
                        let shown = match (thread.side != "LEFT", thread.line) {
                            (true, Some(line)) => super::code::suggestion_md(&c.body, &self.review.read(cx).graph.hunks, &thread.path, thread.start_line.unwrap_or(line), line),
                            _ => c.body.clone(),
                        };
                        let html = c.html.as_deref().filter(|_| shown == c.body);
                        self.body_of("review", &c.id, &shown, html, cx)
                    })
                    .child(self.reactions(&c.id, &c.node, &c.reactions, cx)),
            );
        }
        let Some(first) = first else { return block.into_any_element() };
        let mut footer = h_flex().gap_2().px_3().py_2().border_t_1().border_color(border).bg(panel).rounded_b_md();
        match self.replies.iter().find(|r| r.0 == first) {
            Some((_, input)) => {
                let key = format!("r:{first}");
                let posting = self.posting.contains(&key);
                let (esc_first, send_first, cancel_first, esc_input) = (first.clone(), first.clone(), first.clone(), input.clone());
                footer = footer
                    .flex_col()
                    .items_stretch()
                    // Esc closes an empty reply box, and goes no further; one with something in it keeps it.
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            if esc_input.read(cx).value().trim().is_empty() {
                                this.replies.retain(|r| r.0 != esc_first);
                                this.errors.remove(&format!("r:{esc_first}"));
                                cx.notify();
                            } else {
                                window.blur(cx);
                            }
                        }
                    }))
                    .child(Textarea::new(input))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(self.hint(&key, cx))
                            .child(Button::new(SharedString::from(format!("reply-cancel:{first}"))).small().ghost().label("Cancel").on_click(cx.listener(move |this, _, _, cx| {
                                this.replies.retain(|r| r.0 != cancel_first);
                                this.errors.remove(&format!("r:{cancel_first}"));
                                cx.notify();
                            })))
                            .child(Button::new(SharedString::from(format!("reply-send:{first}"))).small().primary().label(if posting { "Posting…" } else { "Reply" }).disabled(posting).on_click(cx.listener(move |this, _, _, cx| this.post_reply(&send_first, cx)))),
                    );
            }
            None => {
                let (node, fold, resolved, model) = (thread.id.clone(), thread.id.clone(), thread.resolved, self.review.clone());
                footer = footer
                    .child(Button::new(SharedString::from(format!("reply:{first}"))).small().outline().label("Reply…").on_click(cx.listener(move |this, _, window, cx| {
                        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10).placeholder("Reply…"));
                        input.update(cx, |state, cx| state.focus(window, cx));
                        // ⌘↵ posts.
                        let to = first.clone();
                        cx.subscribe(&input, move |this: &mut Self, _, event: &InputEvent, cx| {
                            if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                                this.post_reply(&to, cx);
                            }
                        })
                        .detach();
                        this.replies.push((first.clone(), input));
                        cx.notify();
                    })))
                    .child(Button::new(SharedString::from(format!("resolve:{}", thread.id))).small().ghost().label(if resolved { "Unresolve conversation" } else { "Resolve conversation" }).on_click(cx.listener(move |this, _, _, cx| {
                        // Your open or folded choice goes: resolved, it folds as resolved threads start out.
                        this.folds.remove(&fold);
                        model.update(cx, |r, cx| r.resolve(&node, !resolved, cx));
                    })));
            }
        }
        block.child(footer).into_any_element()
    }

    fn status(&self, data: &Conversation, me: Entity<Self>, cx: &App) -> Div {
        let theme = cx.theme();
        let (muted, border, ok, danger, accent) = (theme.muted_foreground, theme.border, theme.green, theme.red, theme.blue);
        let section = |glyph: &'static str, colour: Hsla, title: String, sub: String| {
            v_flex().gap_0p5().px_3().py_2().child(h_flex().gap_2().child(div().w(px(16.)).text_color(colour).child(glyph)).child(div().font_weight(FontWeight::SEMIBOLD).child(title))).when(!sub.is_empty(), |s| s.child(div().pl(px(24.)).text_sm().text_color(muted).child(sub)))
        };
        let approvals = data.verdicts.iter().filter(|v| v.state == "APPROVED").count();
        let changes = data.verdicts.iter().filter(|v| v.state == "CHANGES_REQUESTED").count();
        let decision = data.decision.as_deref();
        let (glyph, colour, title) = if changes > 0 {
            ("±", danger, "Changes requested")
        } else if decision == Some("APPROVED") || (approvals > 0 && decision != Some("REVIEW_REQUIRED")) {
            ("✓", ok, "Approved")
        } else if decision == Some("REVIEW_REQUIRED") {
            ("●", accent, "Review required")
        } else {
            ("◌", muted, "No reviews yet")
        };
        let mut parts = Vec::new();
        if approvals > 0 {
            parts.push(format!("{approvals} approval{}", if approvals == 1 { "" } else { "s" }));
        }
        if changes > 0 {
            parts.push(format!("{changes} requesting changes"));
        }
        if !data.requested.is_empty() {
            parts.push(format!("{} waiting", data.requested.len()));
        }
        let people = data
            .verdicts
            .iter()
            .map(|v| format!("{} {}", v.author.login, match v.state.as_str() { "APPROVED" => "approved", "CHANGES_REQUESTED" => "requested changes", _ => "reviewed" }))
            .chain(data.requested.iter().map(|p| format!("{} awaiting review", p.login)));
        let count = |status: &str| data.checks.iter().filter(|c| c.status == status).count();
        let (cglyph, ccolour, ctitle) = if data.checks.is_empty() {
            ("◌", muted, "No checks")
        } else if count("failure") > 0 {
            ("✕", danger, "Some checks failed")
        } else if count("running") + count("queued") > 0 {
            ("●", accent, "Checks running")
        } else {
            ("✓", ok, "All checks passed")
        };
        let csub = [("failure", "failing"), ("running", "running"), ("queued", "queued"), ("cancelled", "cancelled"), ("neutral", "neutral"), ("success", "successful"), ("skipped", "skipped")]
            .iter()
            .filter(|(status, _)| count(status) > 0)
            .map(|(status, word)| format!("{} {word}", count(status)))
            .collect::<Vec<_>>()
            .join(" · ");
        // The ones that want you first; the rest only when none does (they'd bury what's failing).
        let is_loud = |c: &&Check| matches!(c.status.as_str(), "failure" | "running" | "queued" | "cancelled");
        let by = |statuses: &[&str]| -> Vec<&Check> { statuses.iter().flat_map(|status| data.checks.iter().filter(move |c| c.status == *status)).collect() };
        let (loud, quiet) = (by(&["failure", "running", "queued", "cancelled"]), data.checks.iter().filter(|c| !is_loud(c)).collect::<Vec<_>>());
        // The rest sit folded under the ones that want you; open when there are none of those.
        let others_open = self.folds.get("checks").copied().unwrap_or(loud.is_empty());
        let took = |c: &Check| {
            let seconds = c.started_at.as_deref().and_then(crate::api::parse_iso).zip(c.completed_at.as_deref().and_then(crate::api::parse_iso)).map(|(from, to)| to - from).filter(|s| *s >= 0);
            seconds.map(|s| if s < 60 { format!("{s}s") } else { format!("{}m {}s", s / 60, s % 60) })
        };
        let check_row = |c: &Check| {
            let name = match &c.workflow {
                Some(workflow) if !workflow.is_empty() => format!("{workflow} / {}", c.name),
                _ => c.name.clone(),
            };
            let url = c.url.clone().filter(|u| !u.is_empty());
            h_flex()
                .pl(px(24.))
                .gap_2()
                .text_sm()
                .child(div().text_color(match c.status.as_str() { "failure" => danger, "success" => ok, _ => muted }).child(match c.status.as_str() { "failure" => "✕", "running" => "●", "queued" => "○", "success" => "✓", _ => "⊘" }))
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .children(took(c).map(|t| div().flex_none().text_xs().text_color(muted).child(t)))
                .when_some(url, |row, url| row.child(div().id(SharedString::from(format!("check:{name}"))).flex_none().cursor_pointer().text_color(accent).child("Details").on_click(move |_, _, cx| crate::ui::open_url(&url, cx))))
        };
        let others = (!quiet.is_empty()).then(|| {
            let n = quiet.len();
            h_flex().id("other-checks").pl(px(24.)).gap_1().text_sm().text_color(muted).cursor_pointer().child(if others_open { "▾" } else { "▸" }).child(format!("{n} other check{}", if n == 1 { "" } else { "s" })).on_click(move |_, _, cx| {
                me.update(cx, |this, cx| {
                    this.folds.insert("checks".into(), !others_open);
                    cx.notify();
                })
            })
        });
        let (mglyph, mcolour, mtitle, msub) = match (data.state.as_str(), data.mergeable.as_str(), data.draft) {
            ("MERGED", _, _) => ("✓", accent, "Merged", ""),
            ("CLOSED", _, _) => ("✕", danger, "Closed", ""),
            (_, "CONFLICTING", _) => ("!", danger, "This branch has conflicts", "Resolve them on GitHub or locally"),
            (_, _, true) => ("◌", muted, "Draft", "Mark it ready for review on GitHub to merge"),
            (_, "MERGEABLE", _) => ("✓", ok, "No conflicts with the base branch", ""),
            _ => ("●", accent, "Checking whether it can merge", ""),
        };
        v_flex()
            .rounded_md()
            .border_1()
            .border_color(border)
            .child(section(glyph, colour, title.into(), parts.join(" · ")).children(people.map(|p| div().pl(px(24.)).text_sm().child(p))))
            .child(div().border_t_1().border_color(border).child(section(cglyph, ccolour, ctitle.into(), csub).children(loud.into_iter().map(check_row)).children(others).children(quiet.into_iter().filter(|_| others_open).map(check_row))))
            .child(div().border_t_1().border_color(border).child(section(mglyph, mcolour, mtitle.into(), msub.into())))
    }

    /// The `ix`th item of the thread, in the column the page reads down.
    fn row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(ix).cloned() else { return div().into_any_element() };
        let last = ix + 1 == self.rows.len();
        let item = self.row_body(row, cx);
        h_flex().w_full().justify_center().child(div().w_full().max_w(px(880.)).px_4().when(ix == 0, |d| d.pt_6()).pb(if last { px(96.) } else { px(16.) }).child(item)).into_any_element()
    }

    fn row_body(&mut self, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let review = self.review.read(cx);
        let theme = cx.theme();
        let (muted, border, ok, danger, accent, background, mono, panel) = (theme.muted_foreground, theme.border, theme.green, theme.red, theme.blue, theme.background, theme.mono_font_family.clone(), theme.muted);
        let pr = review.graph.pr.clone();
        let me = review.me.clone();
        let event = |glyph: &'static str, colour: Hsla, text: String| h_flex().gap_2().pl(px(8.)).text_sm().child(div().w(px(16.)).text_color(colour).child(glyph)).child(div().text_color(muted).child(text));
        if let Row::Title = row {
            // One text, so a long title wraps with its number after it.
            let text = format!("{}  #{}", pr.title, pr.number);
            let number = pr.title.len() + 2..text.len();
            return div().text_2xl().font_weight(FontWeight::SEMIBOLD).child(StyledText::new(text).with_highlights([(number, HighlightStyle { color: Some(muted), font_weight: Some(FontWeight::NORMAL), ..Default::default() })])).into_any_element();
        }
        if let Row::Waiting = row {
            let text = match &self.error {
                Some(error) => format!("Couldn't read the conversation: {error}"),
                None => "Reading the conversation from GitHub…".into(),
            };
            return div().text_color(if self.error.is_some() { danger } else { muted }).child(text).into_any_element();
        }
        let Some(data) = self.data.take() else { return div().into_any_element() };
        let element = match row {
            Row::Title | Row::Waiting => div().into_any_element(),
            Row::Meta => {
                let (badge, colour) = match (data.state.as_str(), data.draft) {
                    ("MERGED", _) => ("Merged", accent),
                    ("CLOSED", _) => ("Closed", muted),
                    (_, true) => ("Draft", muted),
                    _ => ("Open", ok),
                };
                h_flex()
                    .gap_2()
                    .text_sm()
                    .child(div().flex_none().px_2().py_0p5().rounded_full().bg(colour).text_color(background).font_weight(FontWeight::SEMIBOLD).child(badge))
                    .child(self.avatar(&data.author.login, &data.author.avatar, 20., cx))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(data.author.login.clone()))
                    .child(div().flex_1().min_w_0().truncate().text_color(muted).child(format!("wants to merge {} into {} · opened {}", data.head, data.base, ago(&data.created_at))))
                    .when(!data.url.is_empty(), |row| {
                        let url = data.url.clone();
                        row.child(div().id("on-github").flex_none().cursor_pointer().text_color(accent).child("Open on GitHub ↗").on_click(move |_, _, cx| crate::ui::open_url(&url, cx)))
                    })
                    .into_any_element()
            }
            Row::Description => self.card("description", &data.author.login, &data.author.avatar, "opened this", &data.created_at, &data.body, data.html.as_deref(), &data.node, &data.reactions, cx).into_any_element(),
            Row::Commits(i, end) => {
                let commits = &data.timeline[i..=end];
                let mut who: Vec<&str> = commits.iter().map(|c| c.author.login.as_str()).collect();
                who.dedup();
                v_flex()
                    .gap_0p5()
                    .child(event("⎔", muted, format!("{} added {} commit{} {}", who.join(", "), commits.len(), if commits.len() == 1 { "" } else { "s" }, ago(&commits[commits.len() - 1].created_at))))
                    .children(commits.iter().map(|c| {
                        let sha = c.sha.clone().unwrap_or_default();
                        let url = c.url.clone();
                        h_flex().id(SharedString::from(format!("commit:{sha}"))).pl(px(32.)).gap_2().text_sm().when(!url.is_empty(), |row| row.cursor_pointer().hover(|row| row.text_color(accent)).on_click(move |_, _, cx| crate::ui::open_url(&url, cx))).child(div().flex_1().min_w_0().truncate().child(c.subject.clone().unwrap_or_default())).child(div().flex_none().font_family(mono.clone()).text_xs().text_color(muted).child(sha[..sha.len().min(7)].to_string()))
                    }))
                    .into_any_element()
            }
            Row::Comment(i) => {
                let item: &TimelineItem = &data.timeline[i];
                let (actions, text) = (self.own_actions("issue", &item.id, &item.author.login, &item.body, cx), self.body_of("issue", &item.id, &item.body, item.html.as_deref(), cx));
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(self.avatar(&item.author.login, &item.author.avatar, 32., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .rounded_md()
                            .border_1()
                            .border_color(border)
                            .child(h_flex().gap_1p5().px_3().py_2().bg(panel).rounded_t_md().border_b_1().border_color(border).text_sm().child(div().font_weight(FontWeight::SEMIBOLD).child(item.author.login.clone())).child(div().text_color(muted).child(format!("commented {}", ago(&item.created_at)))).child(div().flex_1()).children(actions).children(out(format!("out:{}", item.id), &item.url, muted)))
                            .child(v_flex().gap_2().px_3().py_2().child(text).child(self.reactions(&item.id, &item.node, &item.reactions, cx))),
                    )
                    .into_any_element()
            }
            Row::Verdict(i) => {
                let item = &data.timeline[i];
                let (glyph, colour, verb) = match item.state.as_deref().unwrap_or("COMMENTED") {
                    "APPROVED" => ("✓", ok, "approved these changes"),
                    "CHANGES_REQUESTED" => ("±", danger, "requested changes"),
                    "DISMISSED" => ("◌", muted, "reviewed (dismissed)"),
                    _ => ("◉", muted, "reviewed"),
                };
                event(glyph, colour, format!("{} {verb} {}", item.author.login, ago(&item.created_at))).children(out(format!("out:{}", item.id), &item.url, muted)).into_any_element()
            }
            Row::ReviewBody(i) => {
                let item = &data.timeline[i];
                div().pl(px(44.)).child(v_flex().gap_2().px_3().py_2().rounded_md().border_1().border_color(border).child(super::code::gh_body(format!("body:{}", item.id), item.html.as_deref(), item.body.clone(), &self.review)).child(self.reactions(&item.id, &item.node, &item.reactions, cx))).into_any_element()
            }
            Row::Thread(t) => div().pl(px(44.)).child(self.thread(&data.threads[t], cx)).into_any_element(),
            Row::Pending => event("◌", muted, "In a review still pending on GitHub".into()).into_any_element(),
            Row::Composer => {
                let login = me.as_ref().map(|m| m.login.clone()).unwrap_or_else(|| "you".into());
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(self.avatar(&login, &None, 32., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_2()
                            .p_3()
                            .rounded_md()
                            .border_1()
                            .border_color(border)
                            .child(h_flex().child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("Add a comment")).child(Button::new("review").small().outline().label("Review changes…").tooltip("Your drafts on lines, with approve or request changes").on_click(cx.listener(|this, _, window, cx| super::dialogs::Submit::open(this.review.clone(), window, cx)))))
                            .child(Textarea::new(&self.comment))
                            .child(h_flex().gap_2().child(self.hint("new", cx)).child(Button::new("comment").small().primary().label(if self.posting.contains("new") { "Posting…" } else { "Comment" }).disabled(self.posting.contains("new")).on_click(cx.listener(|this, _, _, cx| this.post_comment(cx))))),
                    )
                    .into_any_element()
            }
            Row::StatusTitle => div().pt_4().text_lg().font_weight(FontWeight::SEMIBOLD).child("Status").into_any_element(),
            Row::Status => {
                let me = cx.entity();
                self.status(&data, me, cx).into_any_element()
            }
        };
        self.data = Some(data);
        element
    }
}

impl Render for ConversationView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.posted) {
            self.comment.update(cx, |state, cx| state.set_value("", window, cx));
        }
        if std::mem::take(&mut self.sent) {
            window.blur(cx);
        }
        let rows = self.data.as_ref().map_or_else(|| vec![Row::Title, Row::Waiting], rows);
        if rows.len() != self.list.item_count() {
            // A comment added or gone: the page stays where you were reading, not back at the top.
            let at = self.list.logical_scroll_top();
            self.list.splice(0..self.list.item_count(), rows.len());
            if at.item_ix < rows.len() {
                self.list.scroll_to(at);
            }
        }
        self.rows = rows;
        // The thread scrolled to last frame has its height now: it moves down to the middle. One taller than the
        // pane stays at the top, so its header shows (the web would centre it and cut the header off).
        if let Some((at, tries)) = self.centre.take() {
            match self.list.bounds_for_item(at) {
                Some(item) => {
                    let view = self.list.viewport_bounds();
                    let want = view.top() + ((view.size.height - item.size.height) / 2.).max(px(0.));
                    self.list.scroll_by(item.top() - want);
                }
                None if tries < 4 => {
                    self.centre = Some((at, tries + 1));
                    cx.notify();
                }
                None => {}
            }
        }
        // Sent here for a file's outdated threads: its first unresolved one, opened and brought into view.
        if let (Some(path), Some(data)) = (self.review.read(cx).conv_target.clone(), self.data.as_ref()) {
            let pick = |want_open: bool| self.rows.iter().position(|row| matches!(row, Row::Thread(t) if data.threads[*t].path == path && data.threads[*t].outdated && (!want_open || !data.threads[*t].resolved)));
            if let Some(at) = pick(true).or_else(|| pick(false)) {
                if let Row::Thread(t) = &self.rows[at] {
                    self.folds.insert(data.threads[*t].id.clone(), true);
                }
                self.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
                self.centre = Some((at, 0));
                cx.notify();
            }
            self.review.update(cx, |r, _| r.conv_target = None);
        }
        // Sent here by `N` for one outdated thread: it opens and comes into view.
        if let (Some(id), Some(data)) = (self.review.read(cx).conv_thread.clone(), self.data.as_ref()) {
            if let Some(at) = self.rows.iter().position(|row| matches!(row, Row::Thread(t) if data.threads[*t].comments.first().is_some_and(|c| c.id == id))) {
                if let Row::Thread(t) = &self.rows[at] {
                    self.folds.insert(data.threads[*t].id.clone(), true);
                }
                self.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
                self.centre = Some((at, 0));
                cx.notify();
            }
            self.review.update(cx, |r, _| r.conv_thread = None);
        }
        list(self.list.clone(), cx.processor(|this: &mut Self, ix: usize, _, cx| this.row(ix, cx))).size_full().into_any_element()
    }
}

/// One item of the thread as the list draws it, read from the conversation when it's on screen.
#[derive(Clone)]
enum Row {
    Title,
    /// Still reading, or why it couldn't.
    Waiting,
    /// The state, the author, and where it merges.
    Meta,
    Description,
    /// A push: the commits from one index of the timeline to another.
    Commits(usize, usize),
    Comment(usize),
    /// A review's verdict, and its own text when it has some.
    Verdict(usize),
    ReviewBody(usize),
    Thread(usize),
    Pending,
    Composer,
    StatusTitle,
    Status,
}

/// The way out to GitHub from a comment or a review: a small arrow; nothing without an address.
fn out(id: String, url: &str, colour: Hsla) -> Option<Stateful<Div>> {
    let url = url.to_string();
    (!url.is_empty()).then(|| div().id(SharedString::from(id)).flex_none().px_1().cursor_pointer().text_color(colour).child("↗").on_click(move |_, _, cx| crate::ui::open_url(&url, cx)))
}

/// The thread's items, in order: what the list counts.
fn rows(data: &Conversation) -> Vec<Row> {
    let mut rows = vec![Row::Title, Row::Meta, Row::Description];
    let mut shown: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < data.timeline.len() {
        let item = &data.timeline[i];
        match item.kind.as_str() {
            "commit" => {
                let mut end = i;
                while end + 1 < data.timeline.len() && data.timeline[end + 1].kind == "commit" {
                    end += 1;
                }
                rows.push(Row::Commits(i, end));
                i = end;
            }
            "comment" => rows.push(Row::Comment(i)),
            _ => {
                let threads: Vec<usize> = (0..data.threads.len()).filter(|&t| data.threads[t].review_id.as_deref() == Some(item.id.as_str())).collect();
                let state = item.state.as_deref().unwrap_or("COMMENTED");
                // A bare "commented" review with nothing of its own is a reply made in someone's thread.
                if !(state == "COMMENTED" && item.body.trim().is_empty() && threads.is_empty()) {
                    rows.push(Row::Verdict(i));
                    if !item.body.trim().is_empty() {
                        rows.push(Row::ReviewBody(i));
                    }
                    for t in threads {
                        shown.push(&data.threads[t].id);
                        rows.push(Row::Thread(t));
                    }
                }
            }
        }
        i += 1;
    }
    let pending: Vec<usize> = (0..data.threads.len()).filter(|&t| !shown.contains(&data.threads[t].id.as_str())).collect();
    if !pending.is_empty() {
        rows.push(Row::Pending);
        rows.extend(pending.into_iter().map(Row::Thread));
    }
    rows.extend([Row::Composer, Row::StatusTitle, Row::Status]);
    rows
}
