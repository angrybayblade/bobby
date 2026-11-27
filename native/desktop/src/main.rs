//! Bobby's desktop app: a native view of a Bobby server, local or on another machine.
//!
//!   bobby-desktop [--server URL] [REVIEW]
//!
//! REVIEW is a review's id (owner/repo/number), opened at launch. Without --server, $BOBBY_URL, then Bobby's own
//! default address.
mod api;
mod diff;
mod highlight;
mod theme;

use api::{Asked, Client, Graph, Home};
use diff::{Kind, Row, Rows};
use gpui::{
    actions, div, prelude::*, px, size, uniform_list, App, Application, Bounds, Context, FontWeight, HighlightStyle,
    KeyBinding, ScrollStrategy, SharedString, StyledText, TitlebarOptions, UniformListScrollHandle, Window,
    WindowBounds, WindowOptions,
};
use highlight::Span;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::Theme;

const DEFAULT_SERVER: &str = "http://127.0.0.1:4173";
const MONO: &str = "Menlo";
const ROW: f32 = 20.;

actions!(bobby, [Quit, Back]);

/// With $BOBBY_TIMING, how long after launch each step of opening a review was reached, on stderr.
fn timing(step: &str) {
    static LAUNCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let launch = *LAUNCH.get_or_init(Instant::now);
    if std::env::var_os("BOBBY_TIMING").is_some() {
        eprintln!("{step}: {} ms", launch.elapsed().as_millis());
    }
}

struct Review {
    graph: Arc<Graph>,
    rows: Arc<Rows>,
    /// Empty until the colours are worked out.
    spans: Arc<Vec<Vec<Span>>>,
    scroll: UniformListScrollHandle,
}

enum Screen {
    Home { home: Option<Home>, error: Option<String> },
    Opening { title: String, error: Option<String> },
    Review(Review),
}

struct Shell {
    client: Client,
    screen: Screen,
    /// Counts the screens shown, so an answer that arrives after you've moved on is dropped.
    turn: usize,
}

impl Shell {
    fn new(client: Client, review: Option<String>, cx: &mut Context<Self>) -> Self {
        let mut shell = Self { client, screen: Screen::Home { home: None, error: None }, turn: 0 };
        match review {
            Some(id) => shell.open(id.clone(), id, cx),
            None => shell.load_home(cx),
        }
        shell
    }

    fn load_home(&mut self, cx: &mut Context<Self>) {
        self.turn += 1;
        let (turn, client) = (self.turn, self.client.clone());
        self.screen = Screen::Home { home: None, error: None };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = cx.background_executor().spawn(async move { client.home() }).await;
            this.update(cx, |this, cx| {
                if this.turn != turn {
                    return;
                }
                this.screen = match answer {
                    Ok(home) => Screen::Home { home: Some(home), error: None },
                    Err(error) => Screen::Home { home: None, error: Some(error) },
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens a review: asks the server to build it if it isn't held, waits for its graph, then lays out its rows.
    fn open(&mut self, id: String, title: String, cx: &mut Context<Self>) {
        self.turn += 1;
        let (turn, client) = (self.turn, self.client.clone());
        self.screen = Screen::Opening { title, error: None };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let fail = |error: String, cx: &mut gpui::AsyncApp| {
                this.update(cx, |this, cx| {
                    if let (true, Screen::Opening { error: slot, .. }) = (this.turn == turn, &mut this.screen) {
                        *slot = Some(error);
                        cx.notify();
                    }
                })
                .ok();
            };
            let opened = {
                let (client, id) = (client.clone(), id.clone());
                cx.background_executor().spawn(async move { client.open(&id) }).await
            };
            if let Err(error) = opened {
                return fail(error, cx);
            }
            let (graph, rows) = loop {
                let asked = {
                    let (client, id) = (client.clone(), id.clone());
                    cx.background_executor()
                        .spawn(async move {
                            client.graph(&id).map(|asked| match asked {
                                Asked::Ready(graph) => {
                                    let rows = diff::build(&graph);
                                    Ok((Arc::new(*graph), Arc::new(rows)))
                                }
                                Asked::Building(building) => Err(building),
                            })
                        })
                        .await
                };
                match asked {
                    Ok(Ok(ready)) => break ready,
                    Ok(Err(building)) => {
                        if let Some(error) = building.error {
                            return fail(error, cx);
                        }
                        cx.background_executor().timer(Duration::from_millis(300)).await;
                    }
                    Err(error) => return fail(error, cx),
                }
            };
            let shown = this.update(cx, |this, cx| {
                if this.turn != turn {
                    return false;
                }
                this.screen = Screen::Review(Review {
                    graph,
                    rows: rows.clone(),
                    spans: Arc::new(Vec::new()),
                    scroll: UniformListScrollHandle::new(),
                });
                cx.notify();
                true
            });
            if !shown.unwrap_or(false) {
                return;
            }
            timing("rows laid out");
            let spans = {
                let rows = rows.clone();
                cx.background_executor().spawn(async move { Arc::new(diff::colour(&rows)) }).await
            };
            timing("colours worked out");
            this.update(cx, |this, cx| {
                if let (true, Screen::Review(review)) = (this.turn == turn, &mut this.screen) {
                    review.spans = spans;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_home(&self, home: &Option<Home>, error: &Option<String>, t: Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        let list = div().id("recents").flex_1().overflow_y_scroll().px_6().pb_6();
        let list = match (home, error) {
            (_, Some(error)) => list.child(div().text_color(t.del_text).child(error.clone())),
            (None, None) => list.child(div().text_color(t.muted).child("Loading…")),
            (Some(home), None) if home.recents.is_empty() => {
                list.child(div().text_color(t.muted).child("Nothing opened yet. Open a pull request with bobby <PR URL>."))
            }
            (Some(home), None) => list.children(home.recents.iter().enumerate().map(|(i, recent)| {
                let (id, title) = (recent.id.clone(), recent.title.clone());
                let place = if recent.number > 0 { format!("{}/{} #{}", recent.owner, recent.repo, recent.number) } else { recent.id.clone() };
                let progress = recent.progress.as_ref().map(|p| format!("{} of {} reviewed", p.done, p.total)).unwrap_or_default();
                div()
                    .id(("recent", i))
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.open(id.clone(), title.clone(), cx)))
                    .child(div().truncate().child(recent.title.clone()))
                    .child(
                        div().flex().gap_3().text_xs().text_color(t.muted).child(place).child(recent.author.clone()).child(progress),
                    )
            })),
        };
        let about = match home {
            Some(home) => format!("Bobby {} at {}", home.version, self.client.base()),
            None => self.client.base().to_string(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_6()
                    .pt_10()
                    .pb_4()
                    .px_9()
                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("Reviews"))
                    .child(div().text_xs().text_color(t.muted).child(about)),
            )
            .child(list)
            .into_any_element()
    }

    fn render_review(&self, review: &Review, t: Theme, cx: &mut Context<Self>) -> gpui::AnyElement {
        let pr = &review.graph.pr;
        let place = if pr.number > 0 { format!("{}/{} #{}", pr.owner, pr.repo, pr.number) } else { pr.repo.clone() };
        let (graph, rows, scroll) = (review.graph.clone(), review.rows.clone(), review.scroll.clone());
        let files = uniform_list("files", review.graph.files.len(), move |range, _, _| {
            range
                .map(|i| {
                    let file = &graph.files[i];
                    let (dir, name) = match file.path.rfind('/') {
                        Some(at) => (&file.path[..=at], &file.path[at + 1..]),
                        None => ("", file.path.as_str()),
                    };
                    let (row, scroll) = (rows.file_rows[i], scroll.clone());
                    div()
                        .id(i)
                        .h(px(26.))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .on_click(move |_, _, cx| {
                            scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
                            cx.refresh_windows();
                        })
                        .whitespace_nowrap()
                        .child(div().flex_none().max_w(px(170.)).truncate().child(name.to_string()))
                        .child(div().flex_1().min_w_0().truncate().text_xs().text_color(t.muted).child(dir.trim_end_matches('/').to_string()))
                        .child(div().flex_none().text_xs().text_color(t.add_text).child(format!("+{}", file.additions)))
                        .child(div().flex_none().text_xs().text_color(t.del_text).child(format!("−{}", file.deletions)))
                })
                .collect()
        })
        .flex_1();

        let (graph, rows, spans) = (review.graph.clone(), review.rows.clone(), review.spans.clone());
        let lines = uniform_list("diff", review.rows.rows.len(), move |range, _, _| {
            range.map(|i| render_row(i, &graph, &rows, spans.get(i).map(Vec::as_slice).unwrap_or(&[]), t)).collect()
        })
        .track_scroll(review.scroll.clone())
        .flex_1()
        .font_family(MONO)
        .text_size(px(12.));

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(52.))
                    .pl(px(84.)) // clear of the window's buttons
                    .pr_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("back")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .text_color(t.muted)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .on_click(cx.listener(|this, _, _, cx| this.load_home(cx)))
                            .child("← Reviews"),
                    )
                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(pr.title.clone()))
                    .child(div().text_xs().text_color(t.muted).child(place)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(div().w(px(280.)).flex().flex_col().bg(t.panel).border_r_1().border_color(t.border).child(files))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(lines)),
            )
            .into_any_element()
    }
}

fn render_row(i: usize, graph: &Graph, rows: &Rows, spans: &[Span], t: Theme) -> gpui::Div {
    let row = div().h(px(ROW)).w_full().flex().items_center().whitespace_nowrap().overflow_hidden();
    match &rows.rows[i] {
        Row::Gap => row,
        Row::File(f) => {
            let file = &graph.files[*f];
            row.px_3()
                .gap_3()
                .bg(t.panel)
                .border_t_1()
                .border_color(t.border)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(file.path.clone()))
                .child(div().text_color(t.muted).child(file.status.clone()))
                .child(div().text_color(t.add_text).child(format!("+{}", file.additions)))
                .child(div().text_color(t.del_text).child(format!("−{}", file.deletions)))
        }
        Row::Hunk(header) => row.px_3().bg(t.hunk).text_color(t.muted).child(header.clone()),
        Row::Line { kind, old, new, text } => {
            let (bg, gutter, sign) = match kind {
                Kind::Added => (Some(t.add), Some(t.add_gutter), "+"),
                Kind::Removed => (Some(t.del), Some(t.del_gutter), "-"),
                Kind::Context => (None, None, " "),
            };
            let number = |n: &Option<u32>| {
                let cell = div().w(px(52.)).h_full().flex().items_center().justify_end().pr_2().text_color(t.muted);
                let cell = match gutter {
                    Some(colour) => cell.bg(colour),
                    None => cell,
                };
                cell.child(n.map(|n| n.to_string()).unwrap_or_default())
            };
            let code = StyledText::new(text.clone()).with_highlights(spans.iter().map(|(range, colour)| {
                (range.clone(), HighlightStyle { color: Some(t.syntax[*colour as usize]), ..Default::default() })
            }));
            let row = match bg {
                Some(colour) => row.bg(colour),
                None => row,
            };
            row.child(number(old)).child(number(new)).child(div().w(px(20.)).flex().justify_center().child(sign)).child(code)
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(window.appearance());
        let body = match &self.screen {
            Screen::Home { home, error } => self.render_home(home, error, t, cx),
            Screen::Opening { title, error } => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                .child(match error {
                    Some(error) => div().text_color(t.del_text).child(error.clone()),
                    None => div().text_color(t.muted).child("Opening…"),
                })
                .child(
                    div()
                        .id("back")
                        .text_sm()
                        .text_color(t.accent)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.load_home(cx)))
                        .child("Back to reviews"),
                )
                .into_any_element(),
            Screen::Review(review) => {
                static FIRST: std::sync::Once = std::sync::Once::new();
                FIRST.call_once(|| timing("review first drawn"));
                self.render_review(review, t, cx)
            }
        };
        div()
            .size_full()
            .bg(t.bg)
            .text_color(t.text)
            .on_action(cx.listener(|this, _: &Back, _, cx| this.load_home(cx)))
            .child(body)
    }
}

fn main() {
    timing("launched");
    let mut args = std::env::args().skip(1);
    let (mut server, mut review) = (std::env::var("BOBBY_URL").ok(), None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next(),
            _ => review = Some(arg),
        }
    }
    let client = Client::new(server.as_deref().unwrap_or(DEFAULT_SERVER));

    Application::new().run(move |cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-[", Back, None)]);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some(SharedString::from("Bobby")), appears_transparent: true, ..Default::default() }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| Shell::new(client, review, cx)),
        )
        .unwrap();
        cx.activate(true);
    });
}
