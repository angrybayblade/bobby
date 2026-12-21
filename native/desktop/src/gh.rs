//! Setting up GitHub's CLI, which Bobby reads PRs and posts reviews through (native/WEBAPP.md §8.6).
use crate::api::Client;
use crate::ui::look;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::*;
use serde_json::{json, Value};
use std::time::Duration;

pub struct GhSetup {
    client: Client,
    /// How things stand, as the server last said.
    status: Value,
    busy: bool,
    copied: bool,
    /// Bumped by each poll started, so only the latest goes on.
    polls: usize,
    /// Whether it was ready when last drawn; and what to do once it becomes ready here: open the PR that needed it,
    /// or let the home page drop its button and read the lists again.
    was_ready: bool,
    then: Option<Box<dyn FnOnce(&mut Window, &mut App)>>,
    /// Drawn into the welcome page's step, not a dialog: skipping it there is "don't ask again", and it says when it's
    /// set up or skipped with `Setup`.
    inline: bool,
}

/// What an inline setup (the welcome page's step) says: the tool is set up (how it now stands), or you skipped it.
pub enum Setup {
    Ready(Value),
    Skipped,
}

impl EventEmitter<Setup> for GhSetup {}

/// How GitHub's CLI stands: `(ready, installed)`. Asked off the main thread by the caller.
pub fn ready(status: &Value) -> bool {
    status["installed"].as_bool().unwrap_or(false) && status["loggedIn"].as_bool().unwrap_or(false)
}

/// Asks the server how GitHub's CLI stands, and opens the setup: whatever it says (`force`), or only when it asks to
/// be offered.
pub fn offer(client: Client, force: bool, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let asked = client.clone();
            let Ok(status) = cx.background_spawn(async move { asked.global("gh", None) }).await else { return };
            if force || status["ask"].as_bool().unwrap_or(false) {
                cx.update(|window, cx| GhSetup::open(client, status, window, cx)).ok();
            }
        })
        .detach();
}

impl GhSetup {
    pub fn open(client: Client, status: Value, window: &mut Window, cx: &mut App) {
        Self::open_then(client, status, None, window, cx)
    }

    /// Opens the setup, and once GitHub's CLI is ready, does `then`.
    pub fn open_then(client: Client, status: Value, then: Option<Box<dyn FnOnce(&mut Window, &mut App)>>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let was_ready = ready(&status);
            let mut view = Self { client, status, busy: false, copied: false, polls: 0, was_ready, then, inline: false };
            view.poll(cx);
            view
        });
        // While it installs it stays: esc and a click outside wait for it.
        window.open_dialog(cx, move |dialog, _, cx| {
            let free = view.read(cx).step() != "installing";
            dialog.title("GitHub").w(px(560.)).overlay_closable(free).keyboard(free).close_button(free).child(view.clone())
        });
    }

    /// The setup drawn into a page's own step (the welcome page's): asks how gh stands, and says `Setup::Ready` at once
    /// if it already is.
    pub fn inline(client: Client, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut view = Self { client, status: json!({ "step": "idle", "asking": true }), busy: false, copied: false, polls: 0, was_ready: false, then: None, inline: true };
            view.act_get(cx);
            view
        })
    }

    /// Asks how things stand now.
    fn act_get(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let status = cx.background_spawn(async move { client.global("gh", None) }).await;
            this.update(cx, |this, cx| {
                this.status = status.unwrap_or_else(|error| json!({ "installed": false, "loggedIn": false, "step": "idle", "error": error }));
                cx.notify();
                this.poll(cx);
            })
            .ok();
        })
        .detach();
    }

    fn step(&self) -> &str {
        self.status["step"].as_str().unwrap_or("idle")
    }

    /// Asks again while something is under way: an install, or a sign-in waiting on GitHub.
    fn poll(&mut self, cx: &mut Context<Self>) {
        self.polls += 1;
        let (turn, client) = (self.polls, self.client.clone());
        let wait = match self.step() {
            "installing" => 1200,
            "login" => 2000,
            _ => return,
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let status = cx.background_spawn(async move { client.global("gh", None) }).await;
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
        self.busy = true;
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.global(route, Some(body)) }).await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match answer {
                    Ok(status) if status.get("installed").is_some() => this.status = status,
                    Ok(_) => {}
                    Err(error) => this.status["error"] = json!(error),
                }
                cx.notify();
                cx.refresh_windows();
                this.poll(cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Render for GhSetup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.was_ready && ready(&self.status) {
            self.was_ready = true;
            if let Some(then) = self.then.take() {
                window.defer(cx, then);
            }
            if self.inline {
                cx.emit(Setup::Ready(self.status.clone()));
            }
        }
        let l = look(cx);
        let s = &self.status;
        let text = |key: &str| s[key].as_str().unwrap_or("").to_string();
        let (installed, signed_in, busy) = (s["installed"].as_bool().unwrap_or(false), s["loggedIn"].as_bool().unwrap_or(false), self.busy);
        let inline = self.inline;
        let later = |cx: &mut Context<Self>| {
            if inline {
                // On the welcome page: skipped is "don't ask again"; Settings and the palette still set it up.
                return h_flex().child(Button::new("skip").ghost().label("Skip: review local branches only").tooltip("You can still set it up from Settings, or the command palette").on_click(cx.listener(|this, _, _, cx| {
                    this.act("gh/dismiss", json!({ "never": true }), cx);
                    cx.emit(Setup::Skipped);
                })));
            }
            h_flex()
                .gap_2()
                .child(Button::new("later").ghost().label("Not now").on_click(cx.listener(|this, _, window, cx| {
                    this.act("gh/dismiss", json!({ "never": false }), cx);
                    window.close_dialog(cx);
                })))
                .child(Button::new("never").ghost().label("Don't ask again").tooltip("You can still set it up from the home page").on_click(cx.listener(|this, _, window, cx| {
                    this.act("gh/dismiss", json!({ "never": true }), cx);
                    window.close_dialog(cx);
                })))
        };
        let mut body = v_flex().gap_3();
        // In a step, its headings are the size of its text.
        let title = |t: &'static str| if inline { div().text_sm() } else { div().text_lg() }.font_weight(FontWeight::SEMIBOLD).child(t);
        let para = |t: String| div().text_sm().text_color(l.muted).child(t);
        // Nothing to say until the server has said how it stands.
        body = if s["asking"].as_bool().unwrap_or(false) {
            body
        } else if self.step() == "installing" {
            body.child(title("Installing GitHub CLI…")).child(para("Bobby is downloading gh from GitHub's releases.".into())).child(div().p_2().rounded_md().bg(l.raised).font_family(l.mono.clone()).text_xs().child(if text("log").is_empty() { "Starting…".to_string() } else { text("log") }))
        } else if !installed {
            body.child(title("Set up GitHub CLI?"))
                .child(para("Bobby reads PRs and posts your reviews through GitHub's CLI, gh, signed in as you. Without it, Bobby reviews local branches only.".into()))
                .child(para("Bobby downloads it from GitHub's releases, checks it against their checksums, and puts it in ~/.local/bin. No sudo, nothing else changed.".into()))
                .child(h_flex().gap_2().child(Button::new("install").primary().label("Install GitHub CLI").disabled(busy).on_click(cx.listener(|this, _, _, cx| this.act("gh/install", json!({}), cx)))).child(later(cx)))
        } else if !signed_in && !text("code").is_empty() {
            let (code, url, copied) = (text("code"), if text("url").is_empty() { "https://github.com/login/device".to_string() } else { text("url") }, self.copied);
            body.child(title("Sign in to GitHub"))
                .child(para("Enter this one-time code on GitHub, and authorize GitHub CLI. Bobby notices when you're done.".into()))
                .child(
                    h_flex()
                        .gap_2()
                        .child(div().px_3().py_1p5().rounded_md().border_1().border_color(l.line).font_family(l.mono.clone()).child(code.clone()))
                        .child(Button::new("copy").primary().label(if copied { "Copied · open GitHub ↗" } else { "Copy and open GitHub ↗" }).on_click(cx.listener(move |this, _, _, cx| {
                            crate::ui::copy(&code, cx);
                            crate::ui::open_url(&url, cx);
                            this.copied = true;
                            cx.notify();
                        }))),
                )
                .child(h_flex().gap_3().child(Button::new("cancel").ghost().label("Cancel").on_click(cx.listener(|this, _, _, cx| this.act("gh/cancel", json!({}), cx)))).child(div().text_sm().text_color(l.muted).child("Waiting for GitHub…")))
        } else if !signed_in {
            body.child(title("Sign in to GitHub"))
                .child(para(format!("GitHub CLI {} is installed, but not signed in. Bobby gets a one-time code from it: you enter it on github.com, and authorize it.", text("version"))))
                .child(h_flex().gap_2().child(Button::new("login").primary().label(if busy { "Getting a code…" } else { "Get a sign-in code" }).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.act("gh/login", json!({}), cx)))).child(later(cx)))
        } else if inline {
            let login = text("login");
            body.child(div().text_sm().child(format!("GitHub CLI {} is signed in{}.", text("version"), if login.is_empty() { String::new() } else { format!(" as {login}") })))
        } else {
            body.child(title("GitHub is ready")).child(para(format!("GitHub CLI {} is signed in as {}.", text("version"), text("login")))).child(h_flex().child(Button::new("done").primary().label("Done").on_click(|_, window, cx| window.close_dialog(cx))))
        };
        if !text("error").is_empty() {
            body = body.child(div().text_sm().text_color(l.risk).child(text("error")));
        }
        body
    }
}
