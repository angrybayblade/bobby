//! Setting up Claude Code, which Bobby asks to organise each PR, answer your questions and review the change: install
//! it with Anthropic's installer, then sign in with a link and a code pasted back (public/app/claude-setup.js).
use crate::api::Client;
use crate::ui::look;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::*;
use serde_json::{json, Value};
use std::time::Duration;

pub struct ClaudeSetup {
    client: Client,
    /// How things stand, as the server last said.
    status: Value,
    /// What's under way here: getting a sign-in link.
    busy: bool,
    code: Entity<InputState>,
    /// Bumped by each look again, so only the latest goes on.
    polls: usize,
    /// Drawn into the welcome page's step, not a dialog (`crate::gh::Setup` says when it's set up or skipped); and
    /// whether it was set up when last drawn.
    inline: bool,
    was_ready: bool,
    /// The code box has had the focus since the sign-in link came: it's ready to paste into, as on the web.
    focused: bool,
    _subscription: Subscription,
}

impl EventEmitter<crate::gh::Setup> for ClaudeSetup {}

/// Whether Claude Code is installed and signed in.
pub fn ready(status: &Value) -> bool {
    status["installed"].as_bool().unwrap_or(false) && status["loggedIn"].as_bool().unwrap_or(false)
}

/// The header's way back to the setup while Claude isn't ready: what it says.
pub fn offer_label(status: &Value) -> &'static str {
    if status["installed"].as_bool().unwrap_or(false) { "Sign in to Claude" } else { "Set up Claude" }
}

/// Asks the server how Claude stands, and opens the setup: whatever it says (`force`), or only when it asks to be
/// offered (not ready, and you haven't said not now or never).
pub fn offer(client: Client, force: bool, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let asked = client.clone();
            let Ok(status) = cx.background_spawn(async move { asked.global("claude", None) }).await else { return };
            if force || status["ask"].as_bool().unwrap_or(false) {
                cx.update(|window, cx| ClaudeSetup::open(client, status, window, cx)).ok();
            }
        })
        .detach();
}

/// GitHub's CLI if it isn't set up and you haven't said not to ask, then, once that has closed, Claude Code on the
/// same terms: what the home page offers as it opens, and a review `first` (a moment) after it opens. Waits while a
/// dialog is open or `busy` says something else is (the tour), as long as five minutes. `gh_then`: what GitHub's setup
/// does once it's ready. A screenshot run offers neither, unless $BOBBY_SHOT_SETUP asks it to.
pub fn offer_setup(client: Client, first: Duration, busy: Box<dyn Fn(&mut Window, &mut App) -> bool>, gh_then: Option<Box<dyn FnOnce(&mut Window, &mut App)>>, window: &mut Window, cx: &mut App) {
    if crate::ui::shot() && std::env::var_os("BOBBY_SHOT_SETUP").is_none() {
        return;
    }
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(first).await;
            for _ in 0..150 {
                if !cx.update(|window, cx| window.has_active_dialog(cx) || busy(window, cx)).unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(2000)).await;
            }
            let asked = client.clone();
            let gh = cx.background_spawn(async move { asked.global("gh", None) }).await.unwrap_or_default();
            if gh["ask"].as_bool().unwrap_or(false) {
                let shown = client.clone();
                cx.update(|window, cx| crate::gh::GhSetup::open_then(shown, gh, gh_then, window, cx)).ok();
                // Claude's turn comes when GitHub's setup has closed, however long that takes.
                loop {
                    cx.background_executor().timer(Duration::from_millis(1000)).await;
                    match cx.update(|window, cx| window.has_active_dialog(cx)) {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(_) => return,
                    }
                }
            }
            let asked = client.clone();
            let Ok(status) = cx.background_spawn(async move { asked.global("claude", None) }).await else { return };
            if status["ask"].as_bool().unwrap_or(false) {
                cx.update(|window, cx| ClaudeSetup::open(client, status, window, cx)).ok();
            }
        })
        .detach();
}

impl ClaudeSetup {
    fn new(client: Client, status: Value, inline: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("Paste the code"));
        let _subscription = cx.subscribe_in(&code, window, |this: &mut Self, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.send_code(cx);
            }
        });
        let mut view = Self { client, status, busy: false, code, polls: 0, inline, was_ready: false, focused: false, _subscription };
        view.poll(cx);
        view
    }

    /// The setup drawn into a page's own step (the welcome page's): asks how Claude stands, and says `Setup::Ready` at
    /// once if it already is.
    pub fn inline(client: Client, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let view = Self::new(client.clone(), json!({ "step": "idle", "asking": true }), true, window, cx);
            cx.spawn(async move |this, cx| {
                let status = cx.background_spawn(async move { client.global("claude", None) }).await;
                this.update(cx, |this, cx| {
                    this.status = status.unwrap_or_else(|error| json!({ "installed": false, "loggedIn": false, "step": "idle", "error": error }));
                    cx.notify();
                    this.poll(cx);
                })
                .ok();
            })
            .detach();
            view
        })
    }

    pub fn open(client: Client, status: Value, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(client, status, false, window, cx));
        // While it installs, or checks a code, it stays: esc and a click outside wait for it.
        window.open_dialog(cx, move |dialog, _, cx| {
            let free = !matches!(view.read(cx).step(), "installing" | "verifying");
            dialog.w(px(560.)).overlay_closable(free).keyboard(free).close_button(free).child(view.clone())
        });
    }

    fn step(&self) -> &str {
        self.status["step"].as_str().unwrap_or("idle")
    }

    /// Looks again shortly while something is under way: the installer, or checking a pasted code.
    fn poll(&mut self, cx: &mut Context<Self>) {
        self.polls += 1;
        if !matches!(self.step(), "installing" | "verifying") && !self.busy {
            return;
        }
        let (turn, client) = (self.polls, self.client.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let status = cx.background_spawn(async move { client.global("claude", None) }).await;
            this.update(cx, |this, cx| {
                if this.polls != turn {
                    return;
                }
                if let Ok(status) = status {
                    this.status = status;
                }
                cx.notify();
                cx.refresh_windows();
                this.poll(cx);
            })
            .ok();
        })
        .detach();
    }

    fn act(&mut self, route: &'static str, body: Value, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.global(route, Some(body)) }).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match answer {
                    Ok(status) if status.get("installed").is_some() => this.status = status,
                    Ok(_) => {}
                    Err(error) => {
                        this.status["error"] = json!(error);
                        if this.step() == "verifying" {
                            this.status["step"] = json!("login");
                        }
                    }
                }
                cx.notify();
                cx.refresh_windows();
                this.poll(cx);
            })
            .ok();
        })
        .detach();
    }

    fn send_code(&mut self, cx: &mut Context<Self>) {
        let code = self.code.read(cx).value().trim().to_string();
        if code.is_empty() || self.step() == "verifying" {
            return;
        }
        self.status["step"] = json!("verifying");
        self.status["error"] = Value::Null;
        cx.notify();
        cx.refresh_windows();
        self.act("claude/code", json!({ "code": code }), cx);
    }
}

impl Render for ClaudeSetup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let s = &self.status;
        let text = |key: &str| s[key].as_str().unwrap_or("").to_string();
        let (installed, signed_in, step) = (s["installed"].as_bool().unwrap_or(false), s["loggedIn"].as_bool().unwrap_or(false), self.step().to_string());
        let inline = self.inline;
        if inline && !self.was_ready && ready(s) {
            self.was_ready = true;
            cx.emit(crate::gh::Setup::Ready(s.clone()));
        }
        let s = &self.status;
        let later = |cx: &mut Context<Self>| {
            if inline {
                // On the welcome page: skipped is "don't ask again"; Settings and the palette still set it up.
                return h_flex().child(Button::new("skip").ghost().label("Skip for now").tooltip("You can still set it up from Settings, or the command palette").on_click(cx.listener(|this, _, _, cx| {
                    this.act("claude/dismiss", json!({ "never": true }), cx);
                    cx.emit(crate::gh::Setup::Skipped);
                })));
            }
            h_flex()
                .gap_2()
                .child(Button::new("later").label("Not now").on_click(cx.listener(|this, _, window, cx| {
                    this.act("claude/dismiss", json!({ "never": false }), cx);
                    window.close_dialog(cx);
                })))
                .child(Button::new("never").ghost().label("Don't ask again").tooltip("You can still set it up from Settings, or the command palette").on_click(cx.listener(|this, _, window, cx| {
                    this.act("claude/dismiss", json!({ "never": true }), cx);
                    window.close_dialog(cx);
                })))
        };
        // In a step, its headings are the size of its text.
        let title = |t: &'static str| if inline { div().text_sm() } else { div().text_lg() }.font_weight(FontWeight::SEMIBOLD).child(t);
        let para = |t: String| div().text_sm().text_color(l.muted).child(t);
        let signed_as = || {
            let mut said = format!("Claude Code {} is signed in", text("version"));
            if !text("email").is_empty() {
                said.push_str(&format!(" as {}", text("email")));
            }
            if !text("method").is_empty() {
                said.push_str(&format!(" ({})", text("method")));
            }
            said
        };
        if text("url").is_empty() {
            self.focused = false;
        }
        let mut body = v_flex().gap_3();
        // Nothing to say until the server has said how it stands.
        body = if s["asking"].as_bool().unwrap_or(false) {
            body
        } else if step == "installing" {
            body.child(title("Installing Claude Code…"))
                .child(para("Anthropic's installer is running. It takes about a minute.".into()))
                .child(div().p_2().rounded_md().bg(l.raised).font_family(l.mono.clone()).text_xs().child(if text("log").is_empty() { "Starting…".to_string() } else { text("log") }))
        } else if !installed {
            body.child(title("Set up Claude Code?"))
                .child(para("Bobby works without it. With it, Bobby also asks Claude to organise each PR: the change in a few cores, foundations first, what each relies on and affects, and a question to look into for each.".into()))
                .child(
                    v_flex()
                        .gap_1()
                        .child(para("It runs here, with your own Claude account; the PR's code goes to Anthropic to do it. Bobby installs it with Anthropic's installer:".into()))
                        .child(div().id("privacy").text_sm().text_color(l.signal).cursor_pointer().child("What leaves your machine ↗").on_click(|_, _, cx| crate::ui::open_url("https://usebobby.app/docs/privacy.html", cx))),
                )
                .child(div().p_2().rounded_md().bg(l.raised).font_family(l.mono.clone()).text_xs().child(text("install")))
                .child(h_flex().gap_2().child(Button::new("install").primary().label("Install Claude Code").on_click(cx.listener(|this, _, _, cx| this.act("claude/install", json!({}), cx)))).child(later(cx)))
        } else if !signed_in && !text("url").is_empty() && step != "idle" {
            if !std::mem::replace(&mut self.focused, true) {
                self.code.update(cx, |state, cx| state.focus(window, cx));
            }
            let (url, verifying) = (text("url"), step == "verifying");
            body.child(title("Sign in to Claude"))
                .child(para("Open the sign-in page, sign in with your Claude account, and authorize Claude Code. It then shows a code: paste it here.".into()))
                .child(h_flex().child(Button::new("open").label("Open the sign-in page ↗").on_click(move |_, _, cx| crate::ui::open_url(&url, cx))))
                .child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.code).disabled(verifying)))
                        .child(Button::new("code").primary().label(if verifying { "Signing in…" } else { "Sign in" }).disabled(verifying).on_click(cx.listener(|this, _, _, cx| this.send_code(cx)))),
                )
                .child(h_flex().child(Button::new("cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| this.act("claude/cancel", json!({}), cx)))))
        } else if !signed_in {
            let busy = self.busy;
            body.child(title("Sign in to Claude"))
                .child(para(format!("Claude Code {} is installed, but not signed in. Bobby gets a sign-in link from it: you open it, sign in with your Claude account, and paste back the code it shows.", text("version"))))
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("login").primary().label(if busy { "Getting a link…" } else { "Get a sign-in link" }).disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                            this.busy = true;
                            cx.notify();
                            this.act("claude/login", json!({}), cx);
                        })))
                        .child(later(cx)),
                )
        } else if inline {
            body.child(div().text_sm().child(format!("{}.", signed_as())))
        } else {
            body.child(title("Claude is ready"))
                .child(para(format!("{}. Bobby asks it for the reviews you open, and the open ones that went without are asking it now.", signed_as())))
                .child(h_flex().child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))))
        };
        if !text("error").is_empty() {
            body = body.child(div().text_sm().text_color(l.risk).child(text("error")));
        }
        body
    }
}
