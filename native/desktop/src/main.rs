//! Bobby's desktop app: a native view of a Bobby server, local or on another machine.
//!
//!   bobby-desktop [--server URL] [REVIEW]
//!
//! REVIEW is a review's id (owner/repo/number), opened at launch. Without --server, $BOBBY_URL, then Bobby's own
//! default address; the released app starts the server it carries when nothing answers there (local.rs). For checking the UI without a screen: --shot FILE.png draws the window to an image and quits
//! (--size WxH, --theme dark|light, --view ID, --level N, --do DIALOG, --wait MS choose what it shows).
mod api;
mod app;
mod claude;
mod frames;
mod gh;
mod home;
mod local;
mod model;
mod palettes;
mod review;
mod theme;
mod ui;

use gpui_kit::*;

const DEFAULT_SERVER: &str = "http://127.0.0.1:4173";

actions!(bobby, [Quit]);

/// What the command line asked for.
#[derive(Clone, Default)]
pub struct Launch {
    pub server: String,
    /// Whether --server or $BOBBY_URL named the server: then the app never starts one of its own.
    pub named: bool,
    pub review: Option<String>,
    pub shot: Option<String>,
    pub size: (f32, f32),
    pub theme: Option<String>,
    pub view: Option<String>,
    pub level: Option<u8>,
    pub wait: u64,
    /// A dialog to open once the review is up (submit, notes, park, settings, help): for --shot.
    pub act: Option<String>,
    /// A placement to start on: for --shot.
    pub focus: Option<String>,
    /// Keys to press once the review is up, space-separated (`j j a`): for --shot.
    pub keys: Option<String>,
}

fn launch() -> Launch {
    let mut args = std::env::args().skip(1);
    let named = std::env::var("BOBBY_URL").ok();
    let mut launch = Launch { named: named.is_some(), server: named.unwrap_or_else(|| DEFAULT_SERVER.into()), size: (1360., 860.), wait: 1500, ..Default::default() };
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_default();
        match arg.as_str() {
            "--server" => (launch.server, launch.named) = (value(), true),
            "--shot" => launch.shot = Some(value()),
            "--theme" => launch.theme = Some(value()),
            "--view" => launch.view = Some(value()),
            "--level" => launch.level = value().parse().ok(),
            "--do" => launch.act = Some(value()),
            "--focus" => launch.focus = Some(value()),
            "--keys" => launch.keys = Some(value()),
            "--wait" => launch.wait = value().parse().unwrap_or(1500),
            "--size" => {
                let v = value();
                if let Some((w, h)) = v.split_once('x') {
                    launch.size = (w.parse().unwrap_or(1360.), h.parse().unwrap_or(860.));
                }
            }
            _ => launch.review = Some(arg),
        }
    }
    launch
}

fn main() {
    let mut launch = launch();
    // The released app with no server named: the Bobby running here, or the one it carries, started now.
    let mut started = None;
    if !launch.named && launch.shot.is_none() {
        if let Some((url, ours)) = local::ensure(DEFAULT_SERVER) {
            (launch.server, started) = (url, ours);
        }
    }
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        theme::install(cx);
        // Avatars come over HTTP, from the Bobby server's cache of them.
        if let Ok(http) = reqwest_client::ReqwestClient::user_agent("bobby-desktop") {
            cx.set_http_client(std::sync::Arc::new(http));
        }
        theme::look(&serde_json::Value::Null, launch.theme.as_deref(), None, cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        // A server this app started goes with it.
        if let Some(started) = started.take() {
            cx.on_app_quit(move |_| {
                started.stop();
                async {}
            })
            .detach();
        }
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        review::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let shot = launch.shot.clone();
        let bounds = Bounds::centered(None, size(px(launch.size.0), px(launch.size.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Bobby".into()), appears_transparent: true, traffic_light_position: Some(point(px(14.), px(16.))) }),
            window_min_size: Some(size(px(720.), px(480.))),
            show: shot.is_none(),
            focus: shot.is_none(),
            ..Default::default()
        };
        let (wait, keys) = (launch.wait, launch.keys.clone().unwrap_or_default());
        frames::watch(cx);
        let (window, _) = gpui_kit::open_window(options, cx, move |window, cx| {
            let bobby = cx.new(|cx| app::Bobby::new(launch, window, cx));
            #[cfg(feature = "shots")]
            BOBBY.with(|slot| *slot.borrow_mut() = Some(bobby.downgrade()));
            bobby
        })
        .expect("Bobby couldn't open its window");
        match shot {
            Some(path) => shoot(window, path, wait, keys, cx),
            None => cx.activate(true),
        }
    });
}

// The app, for a screenshot run's checks to find the review in.
#[cfg(feature = "shots")]
thread_local! {
    static BOBBY: std::cell::RefCell<Option<WeakEntity<app::Bobby>>> = const { std::cell::RefCell::new(None) };
}

/// Whether an `expect:` step of a screenshot run failed: the run then ends with exit code 1, a test's failure.
#[cfg(feature = "shots")]
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Runs a screenshot run's check (`expect:keys`, `expect:level=1`, `expect:dialog`, `expect:nodialog`) or move
/// (`focus:code`) against the review on screen, and says on stderr what failed.
#[cfg(feature = "shots")]
fn probe(what: &str, window: &mut Window, cx: &mut App) {
    let view = BOBBY.with(|slot| slot.borrow().as_ref().and_then(|b| b.upgrade())).and_then(|b| b.read(cx).review_view());
    let Some(view) = view else {
        eprintln!("bobby: {what}: no review is on screen");
        return FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
    };
    if what == "focus:code" {
        if !view.update(cx, |view, cx| view.focus_code(window, cx)) {
            eprintln!("bobby: {what}: no code is showing");
            FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        return;
    }
    let p = view.update(cx, |view, cx| view.probe(window, cx));
    let ok = match what.strip_prefix("expect:").unwrap_or(what) {
        "keys" => p.keys,
        "dialog" => p.dialog,
        "nodialog" => !p.dialog,
        other => match other.split_once('=') {
            Some(("level", n)) => n.parse() == Ok(p.level),
            Some(("view", v)) => v == p.view,
            _ => {
                eprintln!("bobby: {what} isn't a check");
                false
            }
        },
    };
    if !ok {
        eprintln!("bobby: {what} failed: {} at level {}, keys {}, dialog {}", p.view, p.level, if p.keys { "heard" } else { "lost" }, p.dialog);
        FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// One thing a screenshot run does to the window before the picture.
#[cfg(feature = "shots")]
enum Step {
    /// A check of how the review stands, or a move only a test makes: see `probe`.
    Probe(&'static str),
    /// The pointer moves somewhere and rests there.
    Move(Point<Pixels>),
    Key(Keystroke),
    /// A click at a point of the window; with ⌘ held, and shift too.
    Click(Point<Pixels>, bool, bool),
    /// Times frames while the canvas pans, zooms, or glides after a key: `bench:pan`, `bench:zoom`, `bench:sip`, `bench:key:j`.
    Bench(&'static str),
    /// Nothing, for a while: for what's saved a moment after the last thing done.
    Wait,
    /// Nothing at all for two seconds, not even a frame.
    Idle,
    /// A click with the right button, and a double click.
    RightClick(Point<Pixels>),
    DoubleClick(Point<Pixels>),
    /// Text, typed a key at a time.
    Type(&'static str),
    /// The pointer pressed at one point, moved to another, and let go.
    Drag(Point<Pixels>, Point<Pixels>),
    /// The wheel turned by so many pixels at a point; with ⌘ held when `zoom`.
    Wheel(Point<Pixels>, f32, bool),
}

/// `j click:400,300 type:looks_good cmd-enter wheel:500,400,-200`: keys, clicks, text (_ for a space) and wheel.
#[cfg(feature = "shots")]
fn steps(script: &'static str) -> Vec<Step> {
    let at = |text: &str| {
        let mut n = text.split(',').filter_map(|x| x.parse::<f32>().ok());
        (point(px(n.next().unwrap_or(0.)), px(n.next().unwrap_or(0.))), n.next().unwrap_or(0.))
    };
    script
        .split_whitespace()
        .filter_map(|word| {
            if word.starts_with("expect:") || word.starts_with("focus:") {
                Some(Step::Probe(word))
            } else if let Some(xy) = word.strip_prefix("move:") {
                Some(Step::Move(at(xy).0))
            } else if let Some(xy) = word.strip_prefix("click:") {
                Some(Step::Click(at(xy).0, false, false))
            } else if let Some(what) = word.strip_prefix("bench:") {
                Some(Step::Bench(what))
            } else if word == "wait" {
                Some(Step::Wait)
            } else if word == "idle" {
                Some(Step::Idle)
            } else if let Some(xy) = word.strip_prefix("rclick:") {
                Some(Step::RightClick(at(xy).0))
            } else if let Some(xy) = word.strip_prefix("dblclick:") {
                Some(Step::DoubleClick(at(xy).0))
            } else if let Some(xy) = word.strip_prefix("shiftclick:") {
                Some(Step::Click(at(xy).0, false, true))
            } else if let Some(xy) = word.strip_prefix("cmdclick:") {
                Some(Step::Click(at(xy).0, true, false))
            } else if let Some(xy) = word.strip_prefix("cmdshiftclick:") {
                Some(Step::Click(at(xy).0, true, true))
            } else if let Some(path) = word.strip_prefix("drag:") {
                let n: Vec<f32> = path.split(',').filter_map(|x| x.parse().ok()).collect();
                (n.len() == 4).then(|| Step::Drag(point(px(n[0]), px(n[1])), point(px(n[2]), px(n[3]))))
            } else if let Some(text) = word.strip_prefix("type:") {
                Some(Step::Type(text))
            } else if let Some(xyd) = word.strip_prefix("wheel:") {
                Some(Step::Wheel(at(xyd).0, at(xyd).1, false))
            } else if let Some(xyd) = word.strip_prefix("zoom:") {
                Some(Step::Wheel(at(xyd).0, at(xyd).1, true))
            } else {
                Keystroke::parse(word).map(Step::Key).map_err(|error| eprintln!("bobby: {word} isn't a key: {error}")).ok()
            }
        })
        .collect()
}

/// Draws the window to `path` off-screen once the app has had `wait` ms to load and `script` has been played, then
/// quits.
#[cfg(feature = "shots")]
fn shoot(window: AnyWindowHandle, path: String, wait: u64, script: String, cx: &mut App) {
    let steps = steps(Box::leak(script.into_boxed_str())); // parsing wants text that outlives it; this runs once
    cx.spawn(async move |cx| {
        // A hidden window draws no frames of its own, and views start their work on a draw: draw as a shown one would.
        let frames = async |cx: &mut AsyncApp, n: u64| {
            for _ in 0..n {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx)).ok();
            }
        };
        frames(cx, wait / 100).await;
        for step in steps {
            if let Step::Bench(what) = step {
                bench(window, what, cx).await;
                continue;
            }
            if let Step::Idle = step {
                // Two seconds with nothing drawn, as a window left alone: what the next frame costs after it.
                cx.background_executor().timer(std::time::Duration::from_millis(2000)).await;
                continue;
            }
            cx.update_window(window, move |_, window, cx| match step {
                Step::Bench(_) => {}
                Step::Key(keystroke) => {
                    window.dispatch_keystroke(keystroke, cx);
                }
                Step::Click(position, platform, shift) => {
                    let modifiers = Modifiers { platform, shift, ..Default::default() };
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
                    window.draw(cx).clear(cx);
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, modifiers, click_count: 1, first_mouse: false }), cx);
                    // A frame goes by while a real button is down: some elements only hear the release after one.
                    window.draw(cx).clear(cx);
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 }), cx);
                }
                Step::RightClick(position) | Step::DoubleClick(position) => {
                    let modifiers = Modifiers::default();
                    let (button, clicks) = if matches!(step, Step::RightClick(_)) { (MouseButton::Right, 1) } else { (MouseButton::Left, 2) };
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
                    window.draw(cx).clear(cx);
                    for click_count in 1..=clicks {
                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count, first_mouse: false }), cx);
                        window.draw(cx).clear(cx);
                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count }), cx);
                        window.draw(cx).clear(cx);
                    }
                }
                Step::Wait | Step::Idle => {}
                Step::Probe(what) => probe(what, window, cx),
                Step::Move(position) => {
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() }), cx);
                }
                Step::Drag(from, to) => {
                    let modifiers = Modifiers::default();
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: from, pressed_button: None, modifiers }), cx);
                    window.draw(cx).clear(cx);
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: from, modifiers, click_count: 1, first_mouse: false }), cx);
                    for i in 1..=4 {
                        let t = i as f32 / 4.;
                        let position = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), modifiers }), cx);
                        window.draw(cx).clear(cx);
                    }
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: to, modifiers, click_count: 1 }), cx);
                }
                Step::Type(text) => {
                    for c in text.chars() {
                        let c = if c == '_' { ' ' } else { c };
                        let key = if c == ' ' { "space".to_string() } else { c.to_lowercase().to_string() };
                        window.dispatch_keystroke(Keystroke { modifiers: Modifiers { shift: c.is_uppercase(), ..Default::default() }, key, key_char: Some(c.to_string()) }, cx);
                    }
                }
                Step::Wheel(position, dy, zoom) => {
                    let modifiers = Modifiers { platform: zoom, ..Default::default() };
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
                    window.draw(cx).clear(cx);
                    window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), modifiers, touch_phase: TouchPhase::Moved, source: Default::default() }), cx);
                }
            })
            .ok();
            frames(cx, 4).await;
        }
        let image = cx.update_window(window, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image()
        });
        match image {
            Ok(Ok(image)) => {
                if let Err(error) = image.save(&path) {
                    eprintln!("bobby: couldn't save {path}: {error}");
                }
            }
            Ok(Err(error)) => eprintln!("bobby: couldn't draw the window: {error}"),
            Err(error) => eprintln!("bobby: the window is gone: {error}"),
        }
        if FAILED.load(std::sync::atomic::Ordering::Relaxed) {
            std::process::exit(1);
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Sixty frames of one kind of movement, each drawn and timed: what a frame costs to lay out and paint. It leaves
/// out the GPU's own work, which a hidden window doesn't do.
#[cfg(feature = "shots")]
async fn bench(window: AnyWindowHandle, what: &'static str, cx: &mut AsyncApp) {
    let at = point(px(700.), px(400.));
    let mut times: Vec<f64> = Vec::new();
    let mut handled: Option<f64> = None;
    if let Some(key) = what.strip_prefix("key:") {
        // A key that moves the camera: frames are drawn as fast as they come until it has been still a while.
        // `bench:key:none` presses nothing: what a frame costs when nothing has changed.
        // What the key itself costs to handle, before any frame: printed apart, as `handled`.
        let start = std::time::Instant::now();
        if let Some(xy) = key.strip_prefix("click:") {
            let n: Vec<f32> = xy.split(',').filter_map(|x| x.parse().ok()).collect();
            let position = point(px(n[0]), px(n[1]));
            cx.update_window(window, |_, window, cx| {
                let modifiers = Modifiers::default();
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }), cx);
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, modifiers, click_count: 1, first_mouse: false }), cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count: 1 }), cx);
            })
            .ok();
        } else if let Ok(keystroke) = Keystroke::parse(key).map_err(|_| ()).and_then(|k| if key == "none" { Err(()) } else { Ok(k) }) {
            cx.update_window(window, |_, window, cx| window.dispatch_keystroke(keystroke, cx)).ok();
        }
        handled = Some(start.elapsed().as_secs_f64() * 1000.);
        for _ in 0..40 {
            cx.background_executor().timer(std::time::Duration::from_millis(8)).await;
            let start = std::time::Instant::now();
            cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx)).ok();
            times.push(start.elapsed().as_secs_f64() * 1000.);
        }
    } else {
        for i in 0..60 {
            if what == "hover" {
                // The pointer drawn across the stage, a little each frame, as a hand moves it over the code.
                let position = point(px(300. + i as f32 * 14.), px(300. + (i % 20) as f32 * 18.));
                cx.background_executor().timer(std::time::Duration::from_millis(8)).await;
                let start = std::time::Instant::now();
                cx.update_window(window, |_, window, cx| {
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() }), cx);
                    window.draw(cx).clear(cx);
                })
                .ok();
                times.push(start.elapsed().as_secs_f64() * 1000.);
                continue;
            }
            // `bench:sip` zooms a quarter as far: code that's on stage stays on it, to time the zoom of code alone.
            let (zoom, by) = (what == "zoom" || what == "sip", if what == "sip" { 1. } else { 4. });
            let dy = if zoom { if i < 30 { -by } else { by } } else if i < 30 { -14. } else { 14. };
            let modifiers = Modifiers { platform: zoom, ..Default::default() };
            // Paced as a 120 Hz display paces them. Frames drawn back to back ($BOBBY_BENCH_HOT) run on a warm
            // processor: two or three times quicker, and a truer measure of the work alone.
            if std::env::var_os("BOBBY_BENCH_HOT").is_none() {
                cx.background_executor().timer(std::time::Duration::from_millis(8)).await;
            }
            let start = std::time::Instant::now();
            cx.update_window(window, |_, window, cx| {
                window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(px(if zoom { 0. } else { dy }), px(dy))), modifiers, touch_phase: TouchPhase::Moved, source: Default::default() }), cx);
                window.draw(cx).clear(cx);
            })
            .ok();
            times.push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    if std::env::var_os("BOBBY_BENCH_FRAMES").is_some() {
        println!("frames {what}: handled {:.0} · {}", handled.unwrap_or(0.), times.iter().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" "));
    }
    if false {
        println!("frames {what}: {}", times.iter().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" "));
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = times.len();
    let handled = handled.map(|h| format!(" · handled in {h:.1} ms")).unwrap_or_default();
    println!("bench {what}{handled}: median {:.1} ms · p90 {:.1} ms · max {:.1} ms · {n} frames", times[n / 2], times[n * 9 / 10], times[n - 1]);
}

#[cfg(not(feature = "shots"))]
fn shoot(_: AnyWindowHandle, _: String, _: u64, _: String, cx: &mut App) {
    eprintln!("bobby: this build has no --shot (the shots feature is off)");
    cx.quit();
}
