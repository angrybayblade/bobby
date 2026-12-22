//! The window's root: the home page, a review being built, or a review.
use crate::api::{Asked, Building, Client, OpenError};
use crate::api::Session;
use crate::home::HomeView;
use crate::model::Review;
use crate::review::ReviewView;
use crate::Launch;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::*;
use serde_json::Value;
use std::time::Duration;

enum Screen {
    Home(Entity<HomeView>),
    /// A review the server is building: what it says of its progress, or why it failed.
    Opening { id: Option<String>, title: String, building: Building, error: Option<String> },
    /// A review Bobby has never opened: opening it clones its repository, so it asks.
    Ask { id: String },
    /// HTTPS couldn't clone it: the error, and what to open again over SSH.
    Ssh { error: String, body: Value, title: String },
    Review(Entity<ReviewView>),
}

pub struct Bobby {
    pub client: Client,
    pub launch: Launch,
    screen: Screen,
    /// Counts the screens shown, so an answer that arrives after you've moved on is dropped.
    turn: usize,
    /// What the next review to open should say first: what a refresh came to.
    pub told: Option<String>,
    _appearance: Subscription,
}

impl Bobby {
    /// The review on screen, if one is: what a screenshot run's checks look at.
    #[cfg(feature = "shots")]
    pub fn review_view(&self) -> Option<Entity<ReviewView>> {
        match &self.screen {
            Screen::Review(view) => Some(view.clone()),
            _ => None,
        }
    }

    pub fn new(launch: Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let client = Client::new(&launch.server);
        let home = Self::home_view(&client, window, cx);
        let _appearance = cx.observe_window_appearance(window, |_, window, cx| crate::theme::follow_system(window, cx));
        let mut bobby = Self { client, launch, screen: Screen::Home(home), turn: 0, told: None, _appearance };
        if let Some(id) = bobby.launch.review.clone() {
            bobby.open_id(id.clone(), id, window, cx);
        } else if crate::ui::shot() {
            bobby.pretend(window, cx);
        }
        bobby
    }

    /// For a screenshot of what the dev server can't be made to do (`--do`): HTTPS failing to clone, and each step
    /// of setting up GitHub's CLI. Their buttons would really clone or install: a shot doesn't press them.
    fn pretend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gh = match self.launch.act.as_deref() {
            Some("ssh") => {
                let error = "Cloning over HTTPS failed: Authentication failed for 'https://github.com/acme/widgets.git/'".to_string();
                self.screen = Screen::Ssh { error, body: serde_json::json!({ "arg": "https://github.com/acme/widgets/pull/1" }), title: "acme/widgets#1".into() };
                return;
            }
            Some("gh-install") => serde_json::json!({ "installed": false, "loggedIn": false }),
            Some("gh-login") => serde_json::json!({ "installed": true, "loggedIn": false, "version": "2.63.0" }),
            Some("gh-code") => serde_json::json!({ "installed": true, "loggedIn": false, "version": "2.63.0", "code": "ABCD-1234" }),
            Some(claude) if claude.starts_with("claude-") => {
                let status = match claude {
                    "claude-install" => serde_json::json!({ "installed": false, "loggedIn": false, "install": "curl -fsSL https://claude.ai/install.sh | bash" }),
                    "claude-login" => serde_json::json!({ "installed": true, "loggedIn": false, "version": "2.1.332" }),
                    "claude-code" => serde_json::json!({ "installed": true, "loggedIn": false, "version": "2.1.332", "step": "login", "url": "https://claude.ai/oauth/authorize" }),
                    _ => serde_json::json!({ "installed": true, "loggedIn": true, "version": "2.1.332", "email": "you@example.com", "method": "claude.ai" }),
                };
                let client = self.client.clone();
                window.defer(cx, move |window, cx| crate::claude::ClaudeSetup::open(client, status, window, cx));
                return;
            }
            _ => return,
        };
        let client = self.client.clone();
        window.defer(cx, move |window, cx| crate::gh::GhSetup::open(client, gh, window, cx));
    }

    fn home_view(client: &Client, window: &mut Window, cx: &mut Context<Self>) -> Entity<HomeView> {
        let (client, bobby) = (client.clone(), cx.weak_entity());
        cx.new(|cx| HomeView::new(client, bobby, window, cx))
    }

    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn += 1;
        self.screen = Screen::Home(Self::home_view(&self.client, window, cx));
        cx.notify();
    }

    /// Opens what the home page chose: a PR by link (`arg`) or a local branch, as `POST /api/open` takes it.
    pub fn open(&mut self, mut body: Value, title: String, window: &mut Window, cx: &mut Context<Self>) {
        // A screenshot run must never set Claude to work on someone's PR: it opens reviews without it.
        if self.launch.shot.is_some() {
            body["noLlm"] = Value::Bool(true);
        }
        self.turn += 1;
        let (turn, client) = (self.turn, self.client.clone());
        let from_home = matches!(self.screen, Screen::Home(_));
        // From a review, you stay in it until the other is ready to show: a note says it's on its way.
        let from_review = match &self.screen {
            Screen::Review(view) => {
                view.update(cx, |view, cx| view.tell(title.clone(), 0, cx));
                true
            }
            _ => false,
        };
        if !from_review {
            self.screen = Screen::Opening { id: None, title: title.clone(), building: Building::default(), error: None };
        }
        cx.notify();
        let body_again = body.clone();
        cx.spawn_in(window, async move |this, cx| {
            let opened = cx.background_spawn(async move { client.open(body) }).await;
            this.update_in(cx, |this, window, cx| {
                if this.turn != turn {
                    return;
                }
                // Still in the review it was asked from: what went wrong is said there, and you keep your place.
                let stayed = match (&this.screen, &opened) {
                    (Screen::Review(view), Err(failed)) if from_review => Some((view.clone(), failed.clone())),
                    _ => None,
                };
                if let Some((view, OpenError { error, ask, setup })) = stayed {
                    let what = title.trim_start_matches("Opening ").trim_end_matches('…').to_string();
                    if setup.as_deref() == Some("gh") {
                        view.update(cx, |view, cx| view.tell(format!("Couldn't open {what}: GitHub's CLI isn't set up."), 10, cx));
                        return crate::gh::offer(this.client.clone(), true, window, cx);
                    }
                    let how = if ask.as_deref() == Some("ssh") { " Open it from the home page to try SSH." } else { "" };
                    return view.update(cx, |view, cx| view.tell(format!("Couldn't open {what}: {error}{how}"), 10, cx));
                }
                match opened {
                    Ok(id) => this.open_id(id, title, window, cx),
                    Err(OpenError { error, ask, .. }) if ask.as_deref() == Some("ssh") => {
                        this.screen = Screen::Ssh { error, body: body_again, title };
                        cx.notify();
                    }
                    // GitHub isn't set up: back home, with its setup open and why.
                    // Once it's set up, the PR opens.
                    Err(OpenError { setup, .. }) if setup.as_deref() == Some("gh") => {
                        this.go_home(window, cx);
                        let (client, bobby) = (this.client.clone(), cx.weak_entity());
                        let then: Box<dyn FnOnce(&mut Window, &mut App)> = Box::new(move |window, cx| {
                            gpui_kit::component::WindowExt::close_dialog(window, cx);
                            bobby.update(cx, |bobby, cx| bobby.open(body_again, title, window, cx)).ok();
                        });
                        cx.spawn_in(window, async move |_, cx| {
                            let asked = client.clone();
                            let Ok(status) = cx.background_spawn(async move { asked.global("gh", None) }).await else { return };
                            cx.update(|window, cx| crate::gh::GhSetup::open_then(client, status, Some(then), window, cx)).ok();
                        })
                        .detach();
                    }
                    // From the home page, a PR that won't open leaves you there, with why.
                    Err(OpenError { error, .. }) if from_home => {
                        this.go_home(window, cx);
                        if let Screen::Home(home) = &this.screen {
                            home.update(cx, |home, cx| home.say_error(error, cx));
                        }
                    }
                    Err(OpenError { error, .. }) => this.fail(error, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens a review by id: asks the server to hold it if it doesn't, then waits for its graph.
    pub fn open_id(&mut self, id: String, title: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_held(id, title, false, window, cx)
    }

    /// `confirmed`: you've said yes to opening a review Bobby has never opened.
    fn open_held(&mut self, id: String, title: String, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.turn += 1;
        let (turn, client) = (self.turn, self.client.clone());
        self.screen = Screen::Opening { id: Some(id.clone()), title, building: Building::default(), error: None };
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut asked_to_open = false;
            loop {
                let asked = {
                    let (client, id) = (client.clone(), id.clone());
                    cx.background_spawn(async move { client.graph(&id) }).await
                };
                match asked {
                    Ok(Asked::Ready(graph)) => {
                        let session = {
                            let (client, id) = (client.clone(), id.clone());
                            cx.background_spawn(async move { client.review::<Session>(&id, "session") }).await
                        };
                        this.update_in(cx, |this, window, cx| {
                            if this.turn != turn {
                                return;
                            }
                            match session {
                                Ok(session) => {
                                    crate::review::keys::bind(&session.settings, cx);
                                    crate::theme::look(&session.settings, None, Some(window), cx);
                                    let (client, launch, id) = (this.client.clone(), this.launch.clone(), id.clone());
                                    let review = cx.new(|cx| {
                                        let mut review = Review::new(id, client, *graph, session, cx);
                                        if let Some(view) = launch.view {
                                            review.view = view;
                                        }
                                        if let Some(focus) = launch.focus.filter(|f| review.walk_pos(f).is_some()) {
                                            review.focus = focus;
                                        }
                                        if let Some(level) = launch.level {
                                            review.level = level.min(2);
                                        }
                                        review
                                    });
                                    let bobby = cx.weak_entity();
                                    let act = this.launch.act.clone();
                                    let view = cx.new(|cx| ReviewView::new(review, bobby, act, window, cx));
                                    if let Some(text) = this.told.take() {
                                        view.update(cx, |view, cx| view.tell(text, 6, cx));
                                    }
                                    this.screen = Screen::Review(view);
                                    cx.notify();
                                }
                                Err(error) => this.fail(error, cx),
                            }
                        })
                        .ok();
                        return;
                    }
                    Ok(Asked::Building(building)) => {
                        let failed = building.error.is_some();
                        let live = this
                            .update(cx, |this, cx| {
                                if let (true, Screen::Opening { building: slot, error, title, .. }) = (this.turn == turn, &mut this.screen) {
                                    if !building.title.is_empty() {
                                        *title = building.title.clone();
                                    }
                                    *error = building.error.clone();
                                    *slot = building;
                                    cx.notify();
                                    true
                                } else {
                                    false
                                }
                            })
                            .unwrap_or(false);
                        if failed || !live {
                            return;
                        }
                        cx.background_executor().timer(Duration::from_millis(1000)).await;
                    }
                    Ok(Asked::Closed(known)) if !asked_to_open => {
                        asked_to_open = true;
                        if !known && !confirmed {
                            this.update(cx, |this, cx| {
                                if this.turn == turn {
                                    this.screen = Screen::Ask { id: id.clone() };
                                    cx.notify();
                                }
                            })
                            .ok();
                            return;
                        }
                        // Asking the server to open a review by id builds it with Claude: not from a screenshot run.
                        let shot = this.read_with(cx, |this, _| this.launch.shot.is_some()).unwrap_or(false);
                        if shot {
                            this.update(cx, |this, cx| this.fail("A screenshot run doesn't open reviews the server isn't holding: open it first, without Claude.".into(), cx)).ok();
                            return;
                        }
                        let (client, id) = (client.clone(), id.clone());
                        if let Err(error) = cx.background_spawn(async move { client.open_review(&id) }).await {
                            this.update(cx, |this, cx| if this.turn == turn { this.fail(error, cx) }).ok();
                            return;
                        }
                    }
                    Ok(Asked::Closed(_)) => cx.background_executor().timer(Duration::from_millis(500)).await,
                    Err(error) => {
                        this.update(cx, |this, cx| if this.turn == turn { this.fail(error, cx) }).ok();
                        return;
                    }
                }
            }
        })
        .detach();
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        if let Screen::Opening { error, .. } = &mut self.screen {
            *error = Some(message);
        }
        cx.notify();
    }

    fn render_opening(&self, id: &Option<String>, title: &str, building: &Building, error: &Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, danger, border, panel) = (theme.muted_foreground, theme.red, theme.border, theme.muted);
        let steps = steps_of(&building.steps, title);
        let heading = match (error, title.is_empty()) {
            (None, _) => "Building the review",
            (Some(_), false) => "Couldn't build this review",
            (Some(_), true) => "Couldn't load the review",
        };
        let last = steps.len().saturating_sub(1);
        let retry = id.clone();
        let title_again = title.to_string();
        v_flex().size_full().items_center().justify_center().child(
            v_flex()
                .w(px(520.))
                .gap_3()
                .p_6()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(panel)
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(heading))
                .child(div().text_color(muted).child(title.to_string()))
                .children(steps.into_iter().enumerate().map(|(i, (step, details))| {
                    let now = i == last && error.is_none();
                    h_flex()
                        .items_start()
                        .gap_2()
                        .child(div().w(px(16.)).pt(px(2.)).child(if now { Spinner::new().small().into_any_element() } else { div().text_color(muted).child("✓").into_any_element() }))
                        .child(v_flex().child(step).children(details.into_iter().map(|d| div().text_xs().text_color(muted).child(d))))
                }))
                .child(match error {
                    Some(error) => div().text_color(danger).child(error.clone()),
                    None => div().text_xs().text_color(muted).child(format!(
                        "{}s · It opens by itself when it's ready. The terminal Bobby runs in has the details.",
                        (building.elapsed / 1000.) as u64
                    )),
                })
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("home").label("Back home").small().on_click(cx.listener(|this, _, window, cx| this.go_home(window, cx))))
                        .children(error.as_ref().and(retry).map(|id| {
                            Button::new("retry").label("Try again").small().primary().on_click(cx.listener(move |this, _, window, cx| this.open_id(id.clone(), title_again.clone(), window, cx)))
                        })),
                ),
        )
        .into_any_element()
    }
}

/// The server's build log as steps: a line starting with ▸ starts one, and the lines after it are its details.
fn steps_of(lines: &[String], title: &str) -> Vec<(String, Vec<String>)> {
    let mut steps: Vec<(String, Vec<String>)> = Vec::new();
    for line in lines {
        let line = line.trim();
        if let Some(step) = line.strip_prefix('▸') {
            let step = step.trim().trim_end_matches('…');
            let mut chars = step.chars();
            let step = chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
            steps.push((step, Vec::new()));
        } else if let (false, Some(last)) = (line.is_empty(), steps.last_mut()) {
            let detail = line.strip_prefix("✓ ").unwrap_or(line);
            if detail != title {
                last.1.push(detail.to_string());
            }
        }
    }
    if steps.is_empty() {
        steps.push(("Starting".into(), Vec::new()));
    }
    steps
}

impl Render for Bobby {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.render_body(window, cx);
        if crate::frames::on() {
            crate::frames::Timed::new(body).into_any_element()
        } else {
            body
        }
    }
}

impl Bobby {
    fn render_body(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.screen {
            Screen::Home(home) => home.clone().into_any_element(),
            Screen::Opening { id, title, building, error } => self.render_opening(id, title, building, error, cx),
            Screen::Review(review) => review.clone().into_any_element(),
            Screen::Ask { id } => {
                let id = id.clone();
                let again = id.clone();
                let (muted, border, panel) = (cx.theme().muted_foreground, cx.theme().border, cx.theme().muted);
                v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(
                        v_flex()
                            .w(px(520.))
                            .gap_3()
                            .p_6()
                            .rounded_lg()
                            .border_1()
                            .border_color(border)
                            .bg(panel)
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Open this review?"))
                            .child(div().child(id))
                            .child(div().text_xs().text_color(muted).child("Bobby hasn't opened it before. Opening it clones its repository and reads its code."))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(Button::new("open").small().primary().label("Open").on_click(cx.listener(move |this, _, window, cx| this.open_held(again.clone(), again.clone(), true, window, cx))))
                                    .child(Button::new("home").small().label("Back home").on_click(cx.listener(|this, _, window, cx| this.go_home(window, cx)))),
                            ),
                    )
                    .into_any_element()
            }
            Screen::Ssh { error, body, title } => {
                let (muted, border, panel) = (cx.theme().muted_foreground, cx.theme().border, cx.theme().muted);
                let retry = |key: &'static str, body: &Value, title: &str| {
                    let (mut body, title) = (body.clone(), title.to_string());
                    body[key] = Value::Bool(true);
                    move |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| this.open(body.clone(), title.clone(), window, cx)
                };
                v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(
                        v_flex()
                            .w(px(560.))
                            .gap_3()
                            .p_6()
                            .rounded_lg()
                            .border_1()
                            .border_color(border)
                            .bg(panel)
                            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Couldn't clone over HTTPS"))
                            .child(div().text_sm().text_color(muted).child(error.clone()))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(Button::new("ssh").small().primary().label("Try SSH").on_click(cx.listener(retry("ssh", body, title))))
                                    .child(Button::new("always").small().label("Always try SSH").tooltip("From now on, try SSH without asking when HTTPS fails").on_click(cx.listener(retry("sshAlways", body, title))))
                                    .child(Button::new("no").small().ghost().label("Not now").on_click(cx.listener(|this, _, window, cx| this.go_home(window, cx)))),
                            ),
                    )
                    .into_any_element()
            }
        };
        div().size_full().bg(cx.theme().background).text_color(cx.theme().foreground).font_family(cx.theme().font_family.clone()).child(body)
            .into_any_element()
    }
}
