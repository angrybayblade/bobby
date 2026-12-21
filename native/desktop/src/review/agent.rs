//! Claude reviewing the PR (public/app/agent.js, agent-walk.js): nothing happens until you ask. The top bar's pill
//! opens a prompt (what to focus on, and which of your own tools Claude may use), then shows what Claude is doing,
//! then says it's done; its findings are gone through one at a time, each added to your review or dismissed.
use super::dialogs::claude_md;
use crate::api::Finding;
use crate::model::{Changed, Review};
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Selectable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{json, Value};

/// Ideas for what to focus on: a click adds the line to the box.
const IDEAS: [(&str, &str); 6] = [
    ("Bugs and edge cases", "Look hard for bugs and missed edge cases in the changed logic."),
    ("Callers", "Check every caller of what changed: can any of them break?"),
    ("Security", "Look for security problems: auth, input validation, secrets, injection."),
    ("Errors", "Check error handling: what happens when each call fails?"),
    ("Concurrency", "Look for races, ordering and retry problems."),
    ("Tests", "Are the changes tested? What important case is missing a test?"),
];

/// The pill's click, and Q: the findings if any are left, else the prompt (or, while it runs, its progress).
pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
    let r = review.read(cx);
    if !r.agent.running && r.agent.open > 0 && !r.open_findings().is_empty() {
        return Walk::open(review, window, cx);
    }
    Ask::open(review, false, window, cx);
}

/// Goes through Claude's open findings; says so when there are none.
pub fn next_finding(review: Entity<Review>, window: &mut Window, cx: &mut App) {
    if review.read(cx).open_findings().is_empty() {
        return review.update(cx, |_, cx| cx.emit(Changed::Toast("No open findings from Claude.".into())));
    }
    Walk::open(review, window, cx);
}

// ── The prompt ──────────────────────────────────────────────────────────────────────────────────────────────────────

pub struct Ask {
    review: Entity<Review>,
    focus: Entity<TextareaState>,
    /// Your tools for Claude: open or folded, and what the server said (or its error) once it answered.
    tools_open: bool,
    tools: Option<Result<Value, String>>,
    /// Stop it was pressed: the button waits until the review has stopped.
    stopping: bool,
    _subscriptions: Vec<Subscription>,
}

impl Ask {
    pub fn open(review: Entity<Review>, tools_open: bool, window: &mut Window, cx: &mut App) {
        review.update(cx, |r, _| r.agent_error_seen = r.agent.error.clone());
        let view = cx.new(|cx| {
            let focus = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8).placeholder("e.g. Could this break existing API clients? Is the retry logic safe under load?"));
            let subscriptions = vec![
                cx.observe(&review, |_, _, cx| cx.notify()),
                cx.subscribe_in(&focus, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                        this.start(window, cx);
                    }
                }),
            ];
            let mut view = Self { review, focus, tools_open, tools: None, stopping: false, _subscriptions: subscriptions };
            view.load_tools(false, cx);
            view
        });
        let focus = view.read(cx).focus.clone();
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                focus.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog.w(px(620.)).child(view.clone())
        });
    }

    fn load_tools(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        let route = if fresh { "agent/tools?fresh=1" } else { "agent/tools" };
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.review::<Value>(&id, route) }).await;
            this.update(cx, |this, cx| {
                this.tools = Some(answer.and_then(|a| if a["ok"].as_bool().unwrap_or(false) { Ok(a) } else { Err(a["error"].as_str().unwrap_or("couldn't read your Claude Code setup").to_string()) }));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_tool(&mut self, name: String, to: &'static str, cx: &mut Context<Self>) {
        let Some(Ok(tools)) = &mut self.tools else { return };
        let mut selection = tools["selection"].as_object().cloned().unwrap_or_default();
        if to == "off" {
            selection.remove(&name);
        } else {
            selection.insert(name, json!(to));
        }
        tools["selection"] = Value::Object(selection.clone());
        tools["source"] = json!("pr");
        cx.notify();
        self.review.update(cx, |r, cx| r.post("agent/tools", json!({ "selection": selection }), cx));
    }

    fn reset_tools(&mut self, cx: &mut Context<Self>) {
        let (client, id) = {
            let r = self.review.read(cx);
            (r.client.clone(), r.id.clone())
        };
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async move { client.send::<Value>(&id, "agent/tools", json!({ "selection": null })) }).await.ok();
            this.update(cx, |this, cx| this.load_tools(false, cx)).ok();
        })
        .detach();
    }

    /// Starts the review, once Claude Code is set up: else its setup.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.review.read(cx).agent.running {
            return;
        }
        let focus = self.focus.read(cx).value().to_string();
        let (review, client) = (self.review.clone(), self.review.read(cx).client.clone());
        cx.spawn_in(window, async move |_, cx| {
            let asked = client.clone();
            let claude = cx.background_spawn(async move { asked.global("claude", None) }).await.unwrap_or_default();
            cx.update(|window, cx| {
                if claude.get("installed").is_some() && !crate::claude::ready(&claude) {
                    window.close_dialog(cx);
                    return crate::claude::ClaudeSetup::open(client, claude, window, cx);
                }
                review.update(cx, |r, cx| r.start_agent(focus, cx));
            })
            .ok();
        })
        .detach();
    }

    fn render_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = crate::ui::look(cx);
        let short = |name: &str| name.strip_prefix("claude.ai ").unwrap_or(name).to_string();
        let summary = match &self.tools {
            None => "checking your Claude Code setup…".to_string(),
            Some(Err(_)) => "couldn't read your Claude Code setup".to_string(),
            Some(Ok(tools)) => {
                let on: Vec<String> = tools["selection"].as_object().into_iter().flatten().map(|(name, access)| format!("{}{}", short(name), if access == "all" { " (all)" } else { "" })).collect();
                if on.is_empty() { "none".to_string() } else { on.join(", ") }
            }
        };
        let source = match &self.tools {
            Some(Ok(tools)) if tools["selection"].as_object().is_some_and(|s| !s.is_empty()) => Some(if tools["source"] == "pr" { "this PR" } else { "launch default" }),
            _ => None,
        };
        let head = h_flex()
            .id("tools-head")
            .gap_2()
            .px_2()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|row| row.bg(l.raised))
            .text_sm()
            .on_click(cx.listener(|this, _, _, cx| {
                this.tools_open = !this.tools_open;
                cx.notify();
            }))
            .child(div().flex_1().min_w_0().truncate().child(format!("Your tools for this PR: {summary}")))
            .children(source.map(|s| div().px_1p5().rounded_full().border_1().border_color(l.line).text_xs().text_color(l.muted).child(s)))
            .child(div().text_color(l.muted).child(if self.tools_open { "▴" } else { "▾" }));
        let mut boxed = v_flex().gap_2().rounded_md().border_1().border_color(l.line).p_1().child(head);
        if !self.tools_open {
            return boxed.into_any_element();
        }
        let muted = |t: String| div().text_xs().text_color(l.muted).child(t);
        boxed = match &self.tools {
            Some(Err(error)) => boxed.child(div().px_2().text_sm().text_color(l.risk).child(error.clone())).child(h_flex().px_2().child(Button::new("tools-retry").small().label("Try again").on_click(cx.listener(|this, _, _, cx| {
                this.tools = None;
                this.load_tools(true, cx);
            })))),
            None => boxed.child(div().px_2().child(muted("Asking Claude Code what you have connected…".into()))),
            Some(Ok(tools)) => {
                let servers = tools["servers"].as_array().cloned().unwrap_or_default();
                if servers.is_empty() {
                    boxed.child(div().px_2().child(muted("Your Claude Code has no MCP servers or connectors.".into())))
                } else {
                    let selection = tools["selection"].clone();
                    let rows = servers.iter().enumerate().map(|(i, v)| {
                        let name = v["name"].as_str().unwrap_or("").to_string();
                        let current = selection[&name].as_str().unwrap_or("off").to_string();
                        let status = v["status"].as_str().unwrap_or("").to_string();
                        h_flex()
                            .px_2()
                            .gap_2()
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .text_sm()
                                    .child(div().truncate().child(short(&name)))
                                    .when(name.starts_with("claude.ai "), |row| row.child(muted("connector".into())))
                                    .when(status != "connected" && !status.is_empty(), |row| row.child(div().text_xs().text_color(l.warn).child(status.clone())))
                                    .child(muted(format!("{} read · {} other", v["read"], v["write"]))),
                            )
                            .child(ButtonGroup::new(("tool", i)).xsmall().children(["off", "read", "all"].map(|to| {
                                let name = name.clone();
                                Button::new(SharedString::from(format!("tool:{i}:{to}"))).label(match to {
                                    "off" => "Off",
                                    "read" => "Read",
                                    _ => "All",
                                })
                                .selected(current == to)
                                .on_click(cx.listener(move |this, _, _, cx| this.set_tool(name.clone(), to, cx)))
                            })))
                    });
                    let spec = tools["spec"].as_str().unwrap_or("").to_string();
                    let foot = if tools["source"] == "pr" {
                        h_flex().child(Button::new("tools-reset").xsmall().ghost().label(if spec.is_empty() { "Use the launch default (none)".to_string() } else { format!("Use the launch default ({spec})") }).on_click(cx.listener(|this, _, _, cx| this.reset_tools(cx))))
                    } else {
                        h_flex().child(muted(if spec.is_empty() { "A change here is for this PR; --agent-tools sets it for every PR.".into() } else { format!("From --agent-tools {spec}; a change here is for this PR.") }))
                    };
                    boxed
                        .child(div().px_2().child(muted("Your MCP servers and claude.ai connectors, for context the code doesn't have: the PR's ticket, docs, discussions, alerts. Read lets Claude use only the tools that read; All lets it post and change things too.".into())))
                        .child(v_flex().id("tools-rows").max_h(px(240.)).overflow_y_scrollbar().gap_1().children(rows))
                        .child(foot.px_2().gap_2().child(div().flex_1()).child(Button::new("tools-refresh").xsmall().ghost().label("Refresh").on_click(cx.listener(|this, _, _, cx| this.load_tools(true, cx)))))
                }
            }
        };
        boxed.into_any_element()
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        let r = self.review.read(cx);
        let (agent, review) = (r.agent.clone(), r.agent_review.clone());
        if !agent.running {
            self.stopping = false;
        }
        let title = |t: &'static str| div().text_lg().font_weight(FontWeight::SEMIBOLD).child(t);
        let para = |t: String| div().text_sm().text_color(l.muted).child(t);
        if agent.running {
            let steps = if agent.steps.is_empty() { vec!["Starting".to_string()] } else { agent.steps.clone() };
            let last = steps.len() - 1;
            return v_flex()
                .gap_3()
                .child(title("Claude is reviewing…"))
                .child(match &agent.focus {
                    Some(focus) => para(format!("Focusing on: {focus}")),
                    None => para("Reading the diff, then checking the code around it.".into()),
                })
                .child(v_flex().gap_1().children(steps.into_iter().enumerate().map(|(k, step)| {
                    h_flex().gap_2().text_sm().text_color(if k == last { l.text } else { l.muted }).child(div().w(px(18.)).text_color(if k == last { l.signal } else { l.faint }).child(format!("{}.", k + 1))).child(step)
                })))
                .child(div().text_xs().text_color(l.muted).child("It usually takes a minute or two. Close this and keep reviewing: the ✦ pill says when it's done."))
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("keep").primary().label("Keep reviewing").on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("stop").label("Stop it").disabled(self.stopping).on_click(cx.listener(|this, _, _, cx| {
                            this.stopping = true;
                            cx.notify();
                            this.review.update(cx, |r, cx| r.cancel_agent(cx));
                        }))),
                )
                .into_any_element();
        }
        let left = review.as_ref().map_or(0, |r| r.findings.iter().filter(|f| f.status == "open").count());
        let replaces = review.as_ref().map(|_| {
            let mut said = "This replaces the last review".to_string();
            if left > 0 {
                said.push_str(&format!(", and its {left} finding{} you haven't added or dismissed", if left == 1 { "" } else { "s" }));
            }
            said.push_str(". What you've added to your review stays.");
            said
        });
        v_flex()
            .gap_3()
            .child(title("Review with Claude"))
            .child(para("Claude reads the diff and checks the code around it, then suggests comments for you to add or dismiss. Nothing is posted unless you add it and submit.".into()))
            .child(h_flex().gap_2().text_sm().child("What should it focus on?").child(div().text_xs().text_color(l.muted).child("Optional")))
            .child(Textarea::new(&self.focus))
            .child(h_flex().flex_wrap().gap_1().children(IDEAS.iter().enumerate().map(|(k, (name, line))| {
                let focus = self.focus.clone();
                Button::new(("idea", k)).xsmall().outline().label(*name).on_click(move |_, window, cx| {
                    focus.update(cx, |state, cx| {
                        let text = state.value().trim().to_string();
                        if !text.contains(line) {
                            state.set_value(if text.is_empty() { line.to_string() } else { format!("{text}\n{line}") }, window, cx);
                        }
                    })
                })
            })))
            .child(self.render_tools(cx))
            .children(replaces.map(|t| div().text_xs().text_color(l.muted).child(t)))
            .children(agent.error.filter(|e| e != "Stopped").map(|e| div().text_sm().text_color(l.risk).child(format!("The last review failed: {e}"))))
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("start").primary().label("Start review  ⌘↵").on_click(cx.listener(|this, _, window, cx| this.start(window, cx))))
                    .child(Button::new("cancel").label("Cancel").on_click(|_, window, cx| window.close_dialog(cx))),
            )
            .into_any_element()
    }
}

// ── The walk through the findings ───────────────────────────────────────────────────────────────────────────────────

pub struct Walk {
    review: Entity<Review>,
    ids: Vec<String>,
    /// The finding shown; one past the last is the end.
    at: usize,
    /// Its comment being edited before it's added.
    editing: Option<Entity<TextareaState>>,
    added: usize,
    dismissed: usize,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Walk {
    pub fn open(review: Entity<Review>, window: &mut Window, cx: &mut App) {
        let ids: Vec<String> = review.read(cx).open_findings().into_iter().map(|f| f.id).collect();
        if ids.is_empty() {
            return;
        }
        let view = cx.new(|cx| Self { _subscriptions: vec![cx.observe(&review, |_, _, cx| cx.notify())], review, ids, at: 0, editing: None, added: 0, dismissed: 0, focus: cx.focus_handle() });
        let focus = view.read(cx).focus.clone();
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                focus.focus(window, cx);
            }
            dialog.w(px(720.)).child(view.clone())
        });
    }

    fn finding(&self, cx: &App) -> Option<Finding> {
        let id = self.ids.get(self.at)?;
        self.review.read(cx).agent_review.as_ref()?.findings.iter().find(|f| f.id == *id).cloned()
    }

    fn go(&mut self, by: i32, cx: &mut Context<Self>) {
        self.editing = None;
        self.at = (self.at as i32 + by).clamp(0, self.ids.len() as i32) as usize;
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.finding(cx).filter(|f| f.status == "open") else { return };
        let body = self.editing.take().map(|input| input.read(cx).value().to_string());
        self.review.update(cx, |r, cx| r.finding_act(&f.id, "draft", body, false, cx));
        self.added += 1;
        self.go(1, cx);
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.finding(cx).filter(|f| f.status == "open") else { return };
        self.review.update(cx, |r, cx| r.finding_act(&f.id, "dismiss", None, false, cx));
        self.dismissed += 1;
        self.go(1, cx);
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.finding(cx).filter(|f| f.status == "open") else { return };
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 14).default_value(f.body.clone()));
        input.update(cx, |state, cx| state.focus(window, cx));
        self._subscriptions.push(cx.subscribe(&input, |this: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { secondary: true, .. }) {
                this.add(cx);
            }
        }));
        self.editing = Some(input);
        cx.notify();
    }

    /// Closes the walk on the finding's lines, in Diff.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.finding(cx) else { return };
        window.close_dialog(cx);
        let found = self.review.update(cx, |r, cx| match r.pid_at(&f.path, Some(f.line)) {
            Some(_) => {
                if r.view != "diff" {
                    r.set_view("diff", cx);
                }
                r.go_to_line(&f.path, Some(f.line), 2, cx);
                true
            }
            None => false,
        });
        if !found {
            self.review.update(cx, |_, cx| cx.emit(Changed::Toast("That file is hidden by a filter (Tests, Generated or Unchanged).".into())));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if self.editing.is_some() {
            if k.key == "escape" {
                self.editing = None;
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        }
        let done = self.at >= self.ids.len();
        match k.key.as_str() {
            "j" | "right" | "down" if !done => self.go(1, cx),
            "k" | "left" | "up" => self.go(-1, cx),
            "a" if !done => self.add(cx),
            "enter" if !done => self.add(cx),
            "enter" => window.close_dialog(cx),
            "e" if !done => self.edit(window, cx),
            "d" | "x" if !done => self.dismiss(cx),
            "o" if !done => self.show(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The lines around the finding, from its hunk: its own lines marked.
    fn excerpt(&self, f: &Finding, cx: &App) -> Option<AnyElement> {
        let l = crate::ui::look(cx);
        let left = f.side == "LEFT";
        let at = |line: &crate::api::DiffLine| if left { (line.t == "-").then_some(line.o).flatten() } else { (line.t != "-").then_some(line.n).flatten() };
        let r = self.review.read(cx);
        let hunk = r.graph.hunks.iter().find(|h| h.file == f.path && h.lines.iter().any(|line| at(line) == Some(f.line)))?;
        let k = hunk.lines.iter().position(|line| at(line) == Some(f.line))?;
        let first = f.start_line.and_then(|s| hunk.lines.iter().position(|line| at(line) == Some(s))).unwrap_or(k);
        let (from, to) = (first.saturating_sub(5), (k + 4).min(hunk.lines.len()));
        let lo = f.start_line.unwrap_or(f.line);
        Some(
            v_flex()
                .rounded_md()
                .border_1()
                .border_color(l.line)
                .bg(l.raised)
                .py_1()
                .font_family(l.mono.clone())
                .text_xs()
                .children(hunk.lines[from..to].iter().map(|line| {
                    let hit = at(line).is_some_and(|n| n >= lo && n <= f.line);
                    let bg = match line.t.as_str() {
                        "+" => Some(l.ok.opacity(0.12)),
                        "-" => Some(l.risk.opacity(0.12)),
                        _ => None,
                    };
                    h_flex()
                        .px_2()
                        .gap_2()
                        .when_some(bg, |row, bg| row.bg(bg))
                        .when(hit, |row| row.border_l_2().border_color(l.signal))
                        .child(div().w(px(36.)).flex_none().text_color(l.faint).child(if line.t == "-" { line.o } else { line.n }.map(|n| n.to_string()).unwrap_or_default()))
                        .child(div().w(px(10.)).flex_none().text_color(l.muted).child(if line.t == " " { String::new() } else { line.t.clone() }))
                        .child(div().flex_1().min_w_0().whitespace_nowrap().child(if line.s.is_empty() { " ".to_string() } else { line.s.clone() }))
                }))
                .into_any_element(),
        )
    }
}

impl Render for Walk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = crate::ui::look(cx);
        let n = self.ids.len();
        let f = self.finding(cx);
        let r = self.review.read(cx);
        let statuses: Vec<String> = self.ids.iter().map(|id| r.agent_review.as_ref().and_then(|rv| rv.findings.iter().find(|f| f.id == *id)).map(|f| f.status.clone()).unwrap_or_default()).collect();
        let summary = r.agent_review.as_ref().map(|rv| (rv.summary.clone(), rv.focus.clone()));
        let review = self.review.clone();
        let dots = h_flex().gap_1().children(statuses.iter().enumerate().map(|(k, s)| {
            div().size(px(7.)).rounded_full().when(k == self.at, |d| d.bg(l.signal)).when(k != self.at, |d| match s.as_str() {
                "drafted" => d.bg(l.ok),
                "dismissed" => d.bg(l.faint),
                _ => d.border_1().border_color(l.muted),
            })
        }));
        let head = h_flex()
            .gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("✦ Claude's review"))
            .child(div().text_sm().text_color(l.muted).child(if f.is_some() { format!("{} of {n}", self.at + 1) } else { "Done".into() }))
            .child(dots)
            .child(div().flex_1())
            .child(Button::new("new").xsmall().ghost().label("New review…").tooltip("Ask Claude for a new review, about something in particular").on_click(cx.listener(|this, _, window, cx| {
                window.close_dialog(cx);
                let review = this.review.clone();
                window.defer(cx, move |window, cx| Ask::open(review, false, window, cx));
            })));
        let body = v_flex().id("walk").track_focus(&self.focus).on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.key(event, window, cx))).gap_3().max_h(px(620.)).overflow_y_scrollbar().child(head);
        let Some(f) = f else {
            let mut said = format!("That's all {}", if n == 1 { "of it".to_string() } else { format!("{n} of them") });
            let parts: Vec<String> = [(self.added, "added to your review"), (self.dismissed, "dismissed")].into_iter().filter(|(k, _)| *k > 0).map(|(k, what)| format!("{k} {what}")).collect();
            if !parts.is_empty() {
                said.push_str(&format!(": {}", parts.join(", ")));
            }
            said.push('.');
            let left = statuses.iter().any(|s| s == "open");
            return body
                .child(div().child(said))
                .when(self.added > 0, |b| b.child(div().text_sm().text_color(l.muted).child("They're drafts now: edit them in place, and they're posted when you submit your review.")))
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx)))
                        .when(left, |row| {
                            row.child(Button::new("first").label("Back to the ones left").on_click(cx.listener(move |this, _, _, cx| {
                                let r = this.review.read(cx);
                                this.at = this.ids.iter().position(|id| r.agent_review.as_ref().and_then(|rv| rv.findings.iter().find(|f| f.id == *id)).is_some_and(|f| f.status == "open")).unwrap_or(0);
                                cx.notify();
                            })))
                        }),
                )
                .into_any_element();
        };
        let open = f.status == "open";
        let at = format!("{}:{}{}{} ↗", f.path, f.start_line.map(|s| format!("{s}–")).unwrap_or_default(), f.line, if f.side == "LEFT" { " (removed)" } else { "" });
        let comment: AnyElement = match &self.editing {
            Some(input) => v_flex().gap_1().child(Textarea::new(input)).child(div().text_xs().text_color(l.muted).child("⌘↵ adds it as edited · esc stops editing")).into_any_element(),
            None => div().font_family(l.prose.clone()).child(claude_md(SharedString::from(format!("finding:{}", f.id)), f.body.clone(), &review)).into_any_element(),
        };
        let state: Option<AnyElement> = match f.status.as_str() {
            "drafted" => Some(div().text_sm().text_color(l.ok).child("Added to your review").into_any_element()),
            "dismissed" => {
                let id = f.id.clone();
                Some(
                    h_flex()
                        .gap_2()
                        .text_sm()
                        .text_color(l.muted)
                        .child("Dismissed")
                        .child(Button::new("restore").xsmall().outline().label("Bring it back").on_click(cx.listener(move |this, _, _, cx| {
                            this.dismissed = this.dismissed.saturating_sub(1);
                            this.review.update(cx, |r, cx| r.finding_act(&id, "restore", None, false, cx));
                        })))
                        .into_any_element(),
                )
            }
            _ => None,
        };
        let acts = h_flex()
            .gap_2()
            .when(open && self.editing.is_some(), |row| {
                row.child(Button::new("add").primary().label("Add to review  ⌘↵").on_click(cx.listener(|this, _, _, cx| this.add(cx)))).child(Button::new("unedit").label("Cancel edit").on_click(cx.listener(|this, _, _, cx| {
                    this.editing = None;
                    cx.notify();
                })))
            })
            .when(open && self.editing.is_none(), |row| {
                row.child(Button::new("add").primary().label("Add to review  a").on_click(cx.listener(|this, _, _, cx| this.add(cx))))
                    .child(Button::new("edit").label("Edit first  e").on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))))
                    .child(Button::new("dismiss").label("Dismiss  d").on_click(cx.listener(|this, _, _, cx| this.dismiss(cx))))
            })
            .child(div().flex_1())
            .child(Button::new("prev").label("←").tooltip("Previous (k)").disabled(self.at == 0).on_click(cx.listener(|this, _, _, cx| this.go(-1, cx))))
            .child(Button::new("next").label(if open { "Skip →" } else { "Next →" }).tooltip(if open { "Skip it for now (j)" } else { "Next (j)" }).on_click(cx.listener(|this, _, _, cx| this.go(1, cx))));
        body.when(self.at == 0, |b| {
            b.children(summary.filter(|s| !s.0.is_empty()).map(|(summary, focus)| {
                v_flex()
                    .gap_1()
                    .text_sm()
                    .children(focus.map(|focus| div().text_xs().text_color(l.muted).child(format!("You asked: {focus}"))))
                    .child(div().font_family(l.prose.clone()).child(claude_md("walk-summary", summary, &review)))
            }))
        })
        .child(
            h_flex()
                .gap_2()
                .child(div().px_1p5().rounded_full().border_1().border_color(match f.severity.as_str() {
                    "bug" => l.risk,
                    "risk" => l.warn,
                    _ => l.line,
                }).text_xs().child(f.severity_name().to_string()))
                .child(div().id("loc").font_family(l.mono.clone()).text_xs().text_color(l.signal).cursor_pointer().child(at).on_click(cx.listener(|this, _, window, cx| this.show(window, cx)))),
        )
        .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(f.title.clone()))
        .children(self.excerpt(&f, cx))
        .child(h_flex().gap_2().items_start().child(div().text_color(l.signal).child("✦")).child(div().flex_1().min_w_0().child(comment)))
        .children(state)
        .child(acts)
        .into_any_element()
    }
}
