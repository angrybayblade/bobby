//! The home page: the reviews you've opened, and your PRs on GitHub (native/WEBAPP.md §3.1).
use crate::api::{ago, Client, Home, ListedPr, PrLists, Recent};
use crate::app::Bobby;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use std::time::Duration;

/// A row the arrow keys can land on: a recent, or a PR of one of the three GitHub lists.
#[derive(Clone, Copy, PartialEq)]
enum RowAt {
    Recent(usize),
    Pr(usize, usize),
}

pub struct HomeView {
    client: Client,
    bobby: WeakEntity<Bobby>,
    home: Option<Home>,
    error: Option<String>,
    lists: Option<PrLists>,
    loading: bool,
    /// The filters the shown lists were asked with, to drop an answer for older ones.
    asked: (String, String, String),
    repo: String,
    author: String,
    search: Entity<InputState>,
    selected: usize,
    /// Where the selected row was last drawn, for its menu to open at from the keyboard.
    selected_at: std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
    scroll: ScrollHandle,
    /// Set by a key that moved the selection: the next paint scrolls it into sight.
    reveal: std::rc::Rc<std::cell::Cell<bool>>,
    /// Bumped by each filter change; the list load it started waits 400 ms and runs only if it's still the latest.
    typing: usize,
    focus_handle: FocusHandle,
    /// How GitHub's CLI stands, once asked.
    gh: Option<serde_json::Value>,
    /// How Claude Code stands, for the header's way to set it up.
    claude: Option<serde_json::Value>,
    /// The first launch's welcome: whether it's showing, decided once the tools' states are in (and false once you've
    /// started reviewing); how each step ended, GitHub's then Claude Code's (`Some(tag)` set up, its tag saying as whom;
    /// `None` skipped); the setup drawn into the open step; and why saving that it's done failed, if it did.
    welcoming: Option<bool>,
    settled: [Option<Option<String>>; 2],
    gh_step: Option<Entity<crate::gh::GhSetup>>,
    claude_step: Option<Entity<crate::claude::ClaudeSetup>>,
    welcome_error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl HomeView {
    pub fn new(client: Client, bobby: WeakEntity<Bobby>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search titles, or paste a PR link to review it"));
        let subscription = cx.subscribe_in(&search, window, |this: &mut Self, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.refilter(cx),
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            _ => {}
        });
        search.update(cx, |state, cx| state.focus(window, cx));
        let mut view = Self {
            client,
            bobby,
            home: None,
            error: None,
            lists: None,
            loading: false,
            asked: Default::default(),
            repo: String::new(),
            author: String::new(),
            search,
            selected: usize::MAX,
            selected_at: Default::default(),
            scroll: ScrollHandle::new(),
            reveal: Default::default(),
            typing: 0,
            focus_handle: cx.focus_handle(),
            gh: None,
            claude: None,
            welcoming: None,
            settled: [None, None],
            gh_step: None,
            claude_step: None,
            welcome_error: None,
            _subscriptions: vec![subscription],
        };
        view.load(cx);
        view.load_lists("stale", cx);
        // How GitHub's CLI and Claude Code stand: for the welcome page, the header's buttons, and offering their setup
        // (once the welcome is decided, in `render`).
        let client = view.client.clone();
        cx.spawn(async move |this, cx| {
            let asked = client.clone();
            let Ok(status) = cx.background_spawn(async move { asked.global("gh", None) }).await else { return };
            let claude = cx.background_spawn(async move { client.global("claude", None) }).await.ok();
            this.update(cx, |this, cx| {
                this.gh = Some(status);
                this.claude = claude;
                cx.notify();
            })
            .ok();
        })
        .detach();
        // GitHub's lists again every three minutes; what you've opened, whenever the window comes back to the front.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(180)).await;
            if this.update(cx, |this, cx| this.load_lists("", cx)).is_err() {
                return;
            }
        })
        .detach();
        view._subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.load(cx);
                // Set up elsewhere meanwhile, or here in a dialog: the header's offer goes once it's done.
                let client = this.client.clone();
                cx.spawn(async move |this, cx| {
                    let claude = cx.background_spawn(async move { client.global("claude", None) }).await.ok();
                    this.update(cx, |this, cx| {
                        this.claude = claude;
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }));
        view
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_spawn(async move { client.home() }).await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(home) => {
                        // Your style, before a review's settings come.
                        crate::theme::look(&home.settings, None, None, cx);
                        this.home = Some(home);
                    }
                    Err(error) => this.error = Some(format!("Couldn't reach Bobby: {error}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn query(&self, cx: &App) -> String {
        let text = self.search.read(cx).value().trim().to_string();
        if as_link(&text).is_some() { String::new() } else { text }
    }

    fn load_lists(&mut self, flag: &'static str, cx: &mut Context<Self>) {
        let filters = (self.repo.clone(), self.author.clone(), self.query(cx));
        self.asked = filters.clone();
        self.loading = true;
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let asked = filters.clone();
            let answer = cx.background_spawn(async move { client.pr_lists(&asked.0, &asked.1, &asked.2, flag) }).await;
            this.update(cx, |this, cx| {
                if this.asked != filters {
                    return;
                }
                match answer {
                    // Last time's lists came at once: show them, and ask GitHub for today's.
                    Ok(lists) if lists.stale => {
                        this.lists = Some(lists);
                        this.load_lists("", cx);
                    }
                    Ok(lists) => {
                        this.lists = Some(lists);
                        this.loading = false;
                    }
                    Err(error) => {
                        this.lists = Some(PrLists { error: Some(error), ..Default::default() });
                        this.loading = false;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Once GitHub is set up here: its button goes, and the lists and recents are read again, now as you.
    pub fn when_gh_ready(&self, cx: &mut Context<Self>) -> Option<Box<dyn FnOnce(&mut Window, &mut App)>> {
        let home = cx.weak_entity();
        Some(Box::new(move |_, cx| {
            home.update(cx, |home, cx| home.gh_ready(cx)).ok();
        }))
    }

    fn gh_ready(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let status = cx.background_spawn(async move { client.global("gh", None) }).await;
            this.update(cx, |this, cx| {
                if let Ok(status) = status {
                    this.gh = Some(status);
                }
                this.load(cx);
                this.load_lists("", cx);
            })
            .ok();
        })
        .detach();
    }

    /// Says why something couldn't be opened, under the tools.
    pub fn say_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error);
        cx.notify();
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.typing += 1;
        let typing = self.typing;
        cx.notify();
        if (self.repo.clone(), self.author.clone(), self.query(cx)) == self.asked {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |this, cx| {
                if this.typing == typing {
                    this.load_lists("", cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn recents(&self, cx: &App) -> Vec<&Recent> {
        let (repo, author, q) = (self.repo.to_lowercase(), self.author.to_lowercase(), self.query(cx).to_lowercase());
        let Some(home) = &self.home else { return Vec::new() };
        home.recents
            .iter()
            .filter(|r| {
                let text = format!("{} {} {}", r.title, r.commit.as_ref().map(|c| c.subject.as_str()).unwrap_or(""), r.branch.as_deref().unwrap_or("")).to_lowercase();
                (repo.is_empty() || format!("{}/{}", r.owner, r.repo).to_lowercase().contains(&repo))
                    && (author.is_empty() || r.author.as_deref().unwrap_or("").to_lowercase() == author)
                    && (q.is_empty() || text.contains(&q))
            })
            .collect()
    }

    fn sections(&self) -> [(&'static str, &'static str, &[ListedPr]); 3] {
        let empty: &[ListedPr] = &[];
        let lists = self.lists.as_ref();
        [
            ("Review requested", "Nothing waiting on your review.", lists.map(|l| l.review.as_slice()).unwrap_or(empty)),
            ("My PRs", "No open PRs of yours.", lists.map(|l| l.mine.as_slice()).unwrap_or(empty)),
            ("All", "No open PRs involve you.", lists.map(|l| l.all.as_slice()).unwrap_or(empty)),
        ]
    }

    fn rows(&self, cx: &App) -> Vec<RowAt> {
        let mut rows: Vec<RowAt> = (0..self.recents(cx).len()).map(RowAt::Recent).collect();
        for (s, (_, _, prs)) in self.sections().iter().enumerate() {
            rows.extend((0..prs.len()).map(|i| RowAt::Pr(s, i)));
        }
        rows
    }

    fn open_row(&mut self, at: RowAt, window: &mut Window, cx: &mut Context<Self>) {
        let open_ids: Vec<String> = self.home.iter().flat_map(|h| h.recents.iter().filter(|r| r.open).map(|r| r.id.clone())).collect();
        let (body, id, title) = match at {
            RowAt::Recent(i) => {
                let Some(r) = self.recents(cx).get(i).copied().cloned() else { return };
                let body = if r.kind == "local" { json!({ "repo": r.repo_dir, "base": r.base_ref }) } else { json!({ "arg": r.arg, "repo": r.repo_dir }) };
                (body, r.open.then(|| r.id.clone()), r.title)
            }
            RowAt::Pr(s, i) => {
                let Some(pr) = self.sections()[s].2.get(i).cloned() else { return };
                let id = format!("{}/{}/{}", pr.owner, pr.repo, pr.number);
                (json!({ "arg": pr.url }), open_ids.contains(&id).then_some(id), pr.title)
            }
        };
        self.bobby
            .update(cx, |bobby, cx| match id {
                Some(id) => bobby.open_id(id, title, window, cx),
                None => bobby.open(body, title, window, cx),
            })
            .ok();
    }

    /// A row's page on GitHub, if it has one.
    fn url_of(&self, at: RowAt, cx: &App) -> Option<String> {
        match at {
            RowAt::Recent(i) => self.recents(cx).get(i).and_then(|r| r.url.clone()),
            RowAt::Pr(s, i) => self.sections()[s].2.get(i).map(|pr| pr.url.clone()),
        }
    }

    /// A row's review, as a link to it in the web app.
    fn link_of(&self, at: RowAt, cx: &App) -> Option<String> {
        let id = match at {
            RowAt::Recent(i) => self.recents(cx).get(i).map(|r| r.id.clone()),
            RowAt::Pr(s, i) => self.sections()[s].2.get(i).map(|pr| format!("{}/{}/{}", pr.owner, pr.repo, pr.number)),
        };
        id.map(|id| format!("{}/r/{id}", self.client.base()))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_string();
        if let Some(link) = as_link(&text) {
            self.bobby.update(cx, |bobby, cx| bobby.open(json!({ "arg": link }), link.clone(), window, cx)).ok();
            return;
        }
        let rows = self.rows(cx);
        match rows.get(self.selected).or(rows.first()).copied() {
            Some(at) => self.open_row(at, window, cx),
            None if text.is_empty() => {}
            None => {
                self.error = Some("Nothing matches. To review a PR, paste its link (…/pull/123, or a commit of it) or type owner/repo#123.".into());
                cx.notify();
            }
        }
    }

    fn set_filter(&mut self, repo: Option<String>, author: Option<String>, cx: &mut Context<Self>) {
        if let Some(repo) = repo {
            self.repo = repo;
        }
        if let Some(author) = author {
            self.author = author;
        }
        self.refilter(cx);
    }

    /// Every repo and author the lists and recents name, for the two filters.
    fn choices(&self) -> (Vec<String>, Vec<String>) {
        let (mut repos, mut authors): (Vec<String>, Vec<String>) = Default::default();
        for r in self.home.iter().flat_map(|h| &h.recents).filter(|r| r.kind != "local") {
            repos.push(format!("{}/{}", r.owner, r.repo));
            authors.extend(r.author.clone());
        }
        for pr in self.sections().iter().flat_map(|s| s.2) {
            repos.push(format!("{}/{}", pr.owner, pr.repo));
            authors.push(pr.author.clone());
        }
        let me = self.home.as_ref().and_then(|h| h.me.as_ref()).map(|m| m.login.clone());
        for list in [&mut repos, &mut authors] {
            list.retain(|x| !x.is_empty() && Some(x) != me.as_ref());
            list.sort_by_key(|x| x.to_lowercase());
            list.dedup();
        }
        (repos, authors)
    }
}

/// A PR's link, if `text` is one: a github.com pull URL (a commit of it too), or owner/repo#123.
fn as_link(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    for scheme in ["https://github.com/", "http://github.com/"] {
        if lower.starts_with(scheme) {
            let rest: Vec<&str> = text[scheme.len()..].split('/').collect();
            if rest.len() >= 4 && rest[2].eq_ignore_ascii_case("pull") && rest[3].chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return Some(text.split(['?', '#']).next().unwrap_or(text).to_string());
            }
            return None;
        }
    }
    let (repo, number) = text.split_once('#')?;
    let (owner, name) = repo.split_once('/')?;
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c));
    (word(owner) && word(name) && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())).then(|| format!("https://github.com/{owner}/{name}/pull/{number}"))
}

fn tag(text: &'static str, cx: &App) -> Div {
    div().px_1p5().rounded_full().border_1().border_color(cx.theme().border).text_xs().text_color(cx.theme().muted_foreground).child(text)
}

impl HomeView {
    /// The first launch: until you've been through it, while either tool is neither set up nor declined for good
    /// (src/onboarding.ts). `None` until the settings and the tools' states are in.
    fn needs_welcome(&self) -> Option<bool> {
        if std::env::var_os("BOBBY_SHOT_WELCOME").is_some() {
            return Some(true);
        }
        let (Some(home), Some(gh)) = (&self.home, &self.gh) else { return None };
        let never = |key: &str| home.settings.get(key).and_then(|v| v.as_str()) == Some("never");
        let unsettled = (!crate::gh::ready(gh) && !never("gh")) || (self.claude.as_ref().is_some_and(|claude| !crate::claude::ready(claude)) && !never("claude"));
        Some(home.settings.get("onboarded").is_none_or(|v| v.is_null()) && unsettled)
    }

    /// Decides, once, whether the welcome shows: if it does, its first step opens; if not, each tool's setup is offered
    /// if it isn't set up and you haven't said not to ask, GitHub's first.
    fn decide_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.welcoming.is_some() {
            return;
        }
        let Some(welcome) = self.needs_welcome() else { return };
        self.welcoming = Some(welcome);
        if welcome {
            self.open_step(0, window, cx);
        } else {
            crate::claude::offer_setup(self.client.clone(), Duration::ZERO, Box::new(|_, _| false), self.when_gh_ready(cx), window, cx);
        }
    }

    /// Opens a welcome step: its setup drawn into it, which says when it's set up or skipped. GitHub's settling opens
    /// Claude Code's (public/app/welcome.js).
    fn open_step(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        use crate::gh::Setup;
        if k == 0 {
            let view = crate::gh::GhSetup::inline(self.client.clone(), cx);
            self._subscriptions.push(cx.subscribe_in(&view, window, |this: &mut Self, _, event: &Setup, window, cx| {
                let tag = match event {
                    Setup::Ready(status) => Some(status["login"].as_str().map_or("Signed in".to_string(), |login| format!("Signed in as {login}"))),
                    Setup::Skipped => None,
                };
                if this.settle(0, tag.clone(), window, cx) && tag.is_some() {
                    this.gh_ready(cx);
                }
            }));
            self.gh_step = Some(view);
        } else {
            let view = crate::claude::ClaudeSetup::inline(self.client.clone(), window, cx);
            self._subscriptions.push(cx.subscribe_in(&view, window, |this: &mut Self, _, event: &Setup, window, cx| {
                let tag = match event {
                    Setup::Ready(status) => {
                        this.claude = Some(status.clone());
                        Some(status["email"].as_str().map_or("Signed in".to_string(), |email| format!("Signed in as {email}")))
                    }
                    Setup::Skipped => None,
                };
                this.settle(1, tag, window, cx);
            }));
            self.claude_step = Some(view);
        }
        cx.notify();
    }

    /// A step ends, set up (`tag`) or skipped, once: GitHub's opens Claude Code's. Says whether it ended now.
    fn settle(&mut self, k: usize, tag: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.settled[k].is_some() {
            return false;
        }
        self.settled[k] = Some(tag);
        if k == 0 {
            self.open_step(1, window, cx);
        }
        cx.notify();
        true
    }

    /// Welcome to Bobby: the two things to set up, once, a step each, the open one with its setup drawn in it
    /// (public/welcome.html). Start reviewing waits until both are set up or skipped.
    fn welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = crate::ui::look(cx);
        let step = |k: usize, title: &'static str, about: &'static str, body: Option<AnyView>| {
            let (settled, on) = (self.settled[k].clone(), self.settled[k].is_none() && body.is_some());
            let (badge, badge_text, badge_line, badge_fill) = match &settled {
                Some(Some(_)) => ("✓".to_string(), l.ok, l.ok, None),
                Some(None) => ("–".to_string(), l.faint, l.line, None),
                None if on => ((k + 1).to_string(), l.signal_ink, l.signal, Some(l.signal)),
                None => ((k + 1).to_string(), l.muted, l.line, None),
            };
            let tag = match settled {
                Some(Some(tag)) => tag,
                Some(None) => "Skipped".to_string(),
                None => String::new(),
            };
            v_flex()
                .rounded(px(4.))
                .border_1()
                .border_color(if on { l.muted } else { l.line })
                .bg(cx.theme().secondary)
                .child(
                    h_flex()
                        .gap_3()
                        .px(px(18.))
                        .py(px(14.))
                        .child(div().flex_none().size(px(24.)).rounded_full().border_1().border_color(badge_line).when_some(badge_fill, |d, fill| d.bg(fill)).flex().items_center().justify_center().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(badge_text).child(badge))
                        .child(v_flex().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_sm().text_color(l.muted).child(about)))
                        .child(div().flex_none().text_xs().text_color(l.faint).child(tag)),
                )
                .when(on, |card| card.child(div().pl(px(54.)).pr(px(18.)).pb(px(18.)).children(body)))
        };
        let settled = self.settled.iter().all(Option::is_some);
        v_flex()
            .id("welcome")
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .child(
                v_flex()
                    .w(px(640.))
                    .pt(px(56.))
                    .pb(px(80.))
                    .child(h_flex().gap_3().child(img(format!("{}/bobby.svg", self.client.base())).size(px(26.))).child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child("bobby")))
                    .child(div().mt(px(28.)).mb(px(8.)).text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child("Welcome to Bobby"))
                    .child(div().mb(px(28.)).text_color(l.muted).child("Two things to set up, once. Bobby installs each for you, with no sudo, and you sign in with your own accounts."))
                    .child(
                        v_flex()
                            .gap(px(10.))
                            .child(step(0, "GitHub", "Reads PRs and posts your reviews, through GitHub's CLI, gh", self.gh_step.clone().map(AnyView::from)))
                            .child(step(1, "Claude Code", "Organises each PR into a few core changes, and answers your questions", self.claude_step.clone().map(AnyView::from))),
                    )
                    .child(
                        h_flex()
                            .mt(px(24.))
                            .gap(px(14.))
                            .child(gpui_kit::component::Disableable::disabled(Button::new("start").primary().label("Start reviewing"), !settled).on_click(cx.listener(|this, _, window, cx| {
                                let client = this.client.clone();
                                cx.spawn_in(window, async move |this, cx| {
                                    let saved = cx.background_spawn(async move { client.global("onboarding/done", Some(json!({}))) }).await;
                                    this.update_in(cx, |this, window, cx| {
                                        match saved {
                                            // On to the home page, as if it had just opened: read again, and each
                                            // setup offered on its usual terms (skipped is "don't ask again").
                                            Ok(_) => {
                                                this.welcoming = Some(false);
                                                this.load(cx);
                                                this.load_lists("", cx);
                                                crate::claude::offer_setup(this.client.clone(), Duration::ZERO, Box::new(|_, _| false), this.when_gh_ready(cx), window, cx);
                                            }
                                            Err(error) => this.welcome_error = Some(format!("Couldn't save that setup is done ({error}): is Bobby still running?")),
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                                })
                                .detach();
                            })))
                            .when(settled, |row| row.child(div().text_size(px(12.5)).text_color(l.faint).child("Set either up later from Settings, or the command palette (⌘K)."))),
                    )
                    .children(self.welcome_error.clone().map(|error| div().mt_3().text_sm().text_color(l.risk).child(error))),
            )
            .into_any_element()
    }
}

impl Render for HomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.decide_welcome(window, cx);
        if self.welcoming == Some(true) {
            return self.welcome(cx);
        }
        let theme = cx.theme();
        let (muted, border, hover, accent, ok, danger, bar) = (theme.muted_foreground, theme.border, theme.list_hover, theme.list_active, theme.green, theme.red, theme.secondary_active);
        let mono = theme.mono_font_family.clone();
        let recents: Vec<Recent> = self.recents(cx).into_iter().cloned().collect();
        let (repos, authors) = self.choices();
        let me = self.home.as_ref().and_then(|h| h.me.as_ref()).map(|m| m.login.clone());
        let open_ids: Vec<String> = self.home.iter().flat_map(|h| h.recents.iter().filter(|r| r.open).map(|r| r.id.clone())).collect();
        let progress_of = |id: &str| self.home.as_ref().and_then(|h| h.recents.iter().find(|r| r.id == id)).and_then(|r| r.progress.clone());
        let selected = self.rows(cx).get(self.selected).copied();
        let view = cx.entity();

        let heading = |name: &str, count: Option<usize>| {
            h_flex().gap_2().pt_5().pb_1().px_3().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(name.to_uppercase()).children(count.map(|n| div().child(n.to_string())))
        };
        let row = |at: RowAt, cx: &mut Context<Self>| {
            let chosen = selected == Some(at);
            h_flex()
                .id(match at {
                    RowAt::Recent(i) => ("recent", i),
                    RowAt::Pr(s, i) => ("pr", s * 1000 + i),
                })
                .w_full()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(chosen, |row| {
                    let (slot, reveal, scroll) = (self.selected_at.clone(), self.reveal.clone(), self.scroll.clone());
                    row.bg(accent).relative().child(
                        canvas(
                            move |bounds, window, _| {
                                slot.set(Some(bounds.origin));
                                if reveal.take() {
                                    let (view, mut offset) = (scroll.bounds(), scroll.offset());
                                    if bounds.top() < view.top() {
                                        offset.y += view.top() - bounds.top();
                                    } else if bounds.bottom() > view.bottom() {
                                        offset.y -= bounds.bottom() - view.bottom();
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
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                })
                .hover(|row| row.bg(hover))
                .on_click(cx.listener(move |this, _, window, cx| this.open_row(at, window, cx)))
                .context_menu({
                    let (view, url, link) = (view.clone(), self.url_of(at, cx), self.link_of(at, cx));
                    move |menu, window, _| {
                        let mut menu = menu.item(PopupMenuItem::new("Open review").on_click(window.listener_for(&view, move |this: &mut Self, _, window, cx| this.open_row(at, window, cx))));
                        if let Some(url) = url.clone() {
                            let copy = url.clone();
                            menu = menu.separator().item(PopupMenuItem::new("Open on GitHub").on_click(move |_, _, cx| crate::ui::open_url(&url, cx))).item(PopupMenuItem::new("Copy GitHub link").on_click(move |_, _, cx| crate::ui::copy(&copy, cx)));
                        }
                        if let Some(link) = link.clone() {
                            menu = menu.item(PopupMenuItem::new("Copy review link").on_click(move |_, _, cx| crate::ui::copy(&link, cx)));
                        }
                        menu
                    }
                })
        };

        let mut list = v_flex().w_full().max_w(px(980.)).mx_auto().px_6().pb_20();
        list = list.child(heading("Recents", (!recents.is_empty()).then_some(recents.len())));
        if recents.is_empty() {
            let none = self.home.as_ref().is_some_and(|h| h.recents.is_empty());
            list = list.child(div().px_3().py_2().text_color(muted).child(if self.home.is_none() {
                "Loading…"
            } else if none {
                "Reviews you open show here, with how far you got."
            } else {
                "None match the filters."
            }));
        }
        for (i, r) in recents.iter().enumerate() {
            let local = r.kind == "local";
            let first = if local {
                h_flex().gap_2().child(div().font_family(mono.clone()).child(format!("⎇ {}", r.branch.clone().unwrap_or_default()))).child(div().text_color(muted).child(format!("vs {}", r.base_ref.clone().unwrap_or_default())))
            } else {
                h_flex()
                    .gap_2()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("#{}", r.number)))
                    .children(r.commit.as_ref().map(|c| div().font_family(mono.clone()).text_color(muted).child(format!("@ {}", &c.sha[..c.sha.len().min(7)]))))
                    .child(div().truncate().child(r.title.clone()))
            };
            let second = if local { format!("local · {}", r.repo) } else { format!("{}/{} · {}", r.owner, r.repo, r.author.clone().unwrap_or_default()) };
            list = list.child(
                row(RowAt::Recent(i), cx)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(first.when(r.approved && !local, |x| x.child(tag("approved", cx))).when(r.open, |x| x.child(tag("open", cx))))
                            .child(div().text_xs().text_color(muted).child(second)),
                    )
                    .children(r.progress.as_ref().filter(|p| p.total > 0).map(|p| {
                        let share = p.done as f32 / p.total as f32;
                        h_flex()
                            .gap_2()
                            .text_xs()
                            .text_color(muted)
                            .child(div().w(px(64.)).h(px(4.)).rounded_full().bg(bar).child(div().h_full().w(relative(share)).rounded_full().bg(ok)))
                            .child(format!("{}/{}", p.done, p.total))
                    }))
                    .when(r.drafts > 0, |x| x.child(div().text_xs().text_color(muted).child(format!("{} draft{}", r.drafts, if r.drafts == 1 { "" } else { "s" }))))
                    .child(div().w(px(64.)).text_xs().text_color(muted).text_right().child(ago(&r.opened_at))),
            );
        }
        let lists_error = self.lists.as_ref().and_then(|l| l.error.clone());
        let waiting = self.lists.is_none() || (self.loading && self.asked != (self.repo.clone(), self.author.clone(), self.query(cx)));
        for (s, (name, empty, prs)) in self.sections().into_iter().enumerate() {
            let known = !waiting && lists_error.is_none();
            list = list.child(heading(name, known.then_some(prs.len())));
            if !known || prs.is_empty() {
                let text = match (&lists_error, waiting) {
                    (Some(error), _) => format!("Couldn't list PRs: {error}"),
                    (None, true) => "Asking GitHub…".into(),
                    (None, false) => empty.to_string(),
                };
                list = list.child(div().px_3().py_2().text_color(muted).child(text));
                continue;
            }
            for (i, pr) in prs.iter().enumerate() {
                let id = format!("{}/{}/{}", pr.owner, pr.repo, pr.number);
                list = list.child(
                    row(RowAt::Pr(s, i), cx)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .min_w_0()
                                        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("#{}", pr.number)))
                                        .child(div().truncate().child(pr.title.clone()))
                                        .when(pr.draft, |x| x.child(tag("draft", cx)))
                                        .when(pr.approved, |x| x.child(tag("approved", cx)))
                                        .when(open_ids.contains(&id), |x| x.child(tag("open", cx))),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(format!("{}/{} ·", pr.owner, pr.repo))
                                        .child(img(self.client.avatar(&pr.author)).size(px(16.)).rounded_full())
                                        .child(pr.author.clone()),
                                ),
                        )
                        .children(progress_of(&id).map(|p| div().text_xs().text_color(muted).child(format!("{}/{}", p.done, p.total))))
                        .when(pr.comments > 0, |x| x.child(div().text_xs().text_color(muted).child(format!("◂ {}", pr.comments))))
                        .child(div().w(px(64.)).text_xs().text_color(muted).text_right().child(ago(&pr.updated_at))),
                );
            }
        }

        let filter = |id: &'static str, label: String, on: bool| Button::new(id).label(label).small().dropdown_caret(true).when(on, |b| b.primary()).when(!on, |b| b.outline());
        let repo_menu = {
            let (view, repos) = (view.clone(), repos.clone());
            filter("repo", if self.repo.is_empty() { "All repos".into() } else { self.repo.clone() }, !self.repo.is_empty()).dropdown_menu(move |mut menu, window, _| {
                for repo in std::iter::once(String::new()).chain(repos.iter().cloned()) {
                    let label = if repo.is_empty() { "All repos".to_string() } else { repo.clone() };
                    menu = menu.item(PopupMenuItem::new(label).on_click(window.listener_for(&view, move |this: &mut Self, _, _, cx| this.set_filter(Some(repo.clone()), None, cx))));
                }
                menu
            })
        };
        let author_menu = {
            let (view, authors, me) = (view.clone(), authors.clone(), me.clone());
            let label = match (&self.author, &me) {
                (a, _) if a.is_empty() => "Anyone".to_string(),
                (a, Some(me)) if a == me => "Me".to_string(),
                (a, _) => a.clone(),
            };
            filter("author", label, !self.author.is_empty()).dropdown_menu(move |mut menu, window, _| {
                let people = std::iter::once((String::new(), "Anyone".to_string())).chain(me.iter().map(|m| (m.clone(), "Me".to_string()))).chain(authors.iter().map(|a| (a.clone(), a.clone())));
                for (login, label) in people {
                    menu = menu.item(PopupMenuItem::new(label).on_click(window.listener_for(&view, move |this: &mut Self, _, _, cx| this.set_filter(None, Some(login.clone()), cx))));
                }
                menu
            })
        };

        let version = self.home.as_ref().map(|h| h.version.clone()).filter(|v| !v.is_empty()).map(|v| format!("v{v}"));
        let release = self.home.as_ref().and_then(|h| h.release.clone());
        let is_link = as_link(self.search.read(cx).value().trim()).is_some();
        v_flex()
            .id("home")
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let rows = this.rows(cx).len();
                let typing = this.search.read(cx).focus_handle(cx).is_focused(window);
                match event.keystroke.key.as_str() {
                    // Out of the search box, back to the lists.
                    "escape" if typing => this.focus_handle.focus(window, cx),
                    "j" if !typing && rows > 0 => this.selected = this.selected.wrapping_add(1).min(rows - 1),
                    "k" if !typing && this.selected != usize::MAX => this.selected = this.selected.saturating_sub(1),
                    "enter" if !typing => {
                        if let Some(at) = this.rows(cx).get(this.selected).copied() {
                            this.open_row(at, window, cx);
                        }
                    }
                    "/" if !this.search.read(cx).focus_handle(cx).is_focused(window) => {
                        this.search.update(cx, |state, cx| state.focus(window, cx));
                        cx.stop_propagation();
                    }
                    "o" if !this.search.read(cx).focus_handle(cx).is_focused(window) => {
                        if let Some(url) = this.rows(cx).get(this.selected).and_then(|at| this.url_of(*at, cx)) {
                            crate::ui::open_url(&url, cx);
                        }
                    }
                    // The selected row's menu, as a right-click on it would open.
                    "f10" if event.keystroke.modifiers.shift && !typing && this.selected != usize::MAX => {
                        if let Some(origin) = this.selected_at.get() {
                            let position = origin + point(px(48.), px(24.));
                            window.defer(cx, move |window, cx| {
                                let modifiers = Modifiers::default();
                                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Right, position, modifiers, click_count: 1, first_mouse: false }), cx);
                                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Right, position, modifiers, click_count: 1 }), cx);
                            });
                        }
                    }
                    "down" if rows > 0 => this.selected = this.selected.wrapping_add(1).min(rows - 1),
                    "up" if this.selected != usize::MAX => this.selected = this.selected.saturating_sub(1),
                    _ => return,
                }
                this.reveal.set(true);
                cx.notify();
            }))
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(980.))
                    .mx_auto()
                    .px_6()
                    .pt_10()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .px_3()
                            .child(img(format!("{}/bobby.svg", self.client.base())).size(px(22.)).flex_none()).child(div().text_xl().font_weight(FontWeight::BOLD).child("bobby"))
                            .children(version.map(|v| div().text_xs().text_color(muted).child(v)))
                            .child(div().flex_1())
                            .children(self.gh.clone().filter(|status| !crate::gh::ready(status) || std::env::var_os("BOBBY_SHOT_GH").is_some()).map(|status| {
                                let label = if status["installed"].as_bool().unwrap_or(false) { "Sign in to GitHub" } else { "Set up GitHub" };
                                Button::new("gh").small().outline().label(label).on_click(cx.listener(move |this, _, window, cx| crate::gh::GhSetup::open_then(this.client.clone(), status.clone(), this.when_gh_ready(cx), window, cx)))
                            }))
                            .children(self.claude.clone().filter(|status| !crate::claude::ready(status) || std::env::var_os("BOBBY_SHOT_GH").is_some()).map(|status| {
                                Button::new("claude").small().outline().label(crate::claude::offer_label(&status)).on_click(cx.listener(|this, _, window, cx| crate::claude::offer(this.client.clone(), true, window, cx)))
                            }))
                            .children(release.map(|r| {
                                let (tip, url) = (format!("Bobby {} is out. Update with: {}", r.version, r.how.clone().unwrap_or_default()), r.url.clone());
                                // In the accent, as the web's .pill.signal: news, not a control.
                                let signal = crate::ui::look(cx).signal;
                                div()
                                    .id("release")
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(signal)
                                    .text_color(signal)
                                    .text_xs()
                                    .cursor_pointer()
                                    .child(format!("Update · {}", r.version))
                                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                                    .on_click(move |_, _, cx| crate::ui::open_url(&url, cx))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .px_3()
                            .child(div().flex_1().child(Input::new(&self.search).prefix(Icon::new(IconName::Search).small()).when(is_link, |input| input.suffix(div().text_xs().text_color(muted).child("↵ open")))))
                            .child(repo_menu)
                            .child(author_menu)
                            .child(Button::new("refresh").icon(IconName::Redo).small().ghost().loading(self.loading).tooltip("Ask GitHub again").on_click(cx.listener(|this, _, _, cx| this.load_lists("fresh", cx)))),
                    )
                    .children(self.error.clone().map(|error| div().px_3().text_color(danger).child(error))),
            )
            .child(div().id("lists").flex_1().min_h_0().w_full().overflow_y_scroll().track_scroll(&self.scroll).child(list))
            .child(
                div().w_full().px_6().py_2().border_t_1().border_color(border).text_xs().text_color(muted).child("/ search or paste a link · ↑ ↓ or j k move · enter open · o on GitHub · right-click: more"),
            )
            .into_any_element()
    }
}
