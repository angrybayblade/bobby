//! Bobby's desktop app: a native view of a Bobby server, local or on another machine.
//!
//!   bobby-desktop [--server URL] [REVIEW]
//!
//! REVIEW is a review's id (owner/repo/number), opened at launch. Without --server, $BOBBY_URL, then Bobby's own
//! default address. For checking the UI without a screen: --shot FILE.png draws the window to an image and quits
//! (--size WxH, --theme dark|light, --view ID, --level N, --do DIALOG, --wait MS choose what it shows).
mod api;
mod app;
mod home;
mod model;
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
    let mut launch = Launch { server: std::env::var("BOBBY_URL").unwrap_or_else(|_| DEFAULT_SERVER.into()), size: (1360., 860.), wait: 1500, ..Default::default() };
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_default();
        match arg.as_str() {
            "--server" => launch.server = value(),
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
    let launch = launch();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        theme::install(cx);
        // Avatars come over HTTP, from the Bobby server's cache of them.
        if let Ok(http) = reqwest_client::ReqwestClient::user_agent("bobby-desktop") {
            cx.set_http_client(std::sync::Arc::new(http));
        }
        theme::apply(launch.theme.as_deref().unwrap_or("system"), None, cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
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
        let (window, _) = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| app::Bobby::new(launch, window, cx))).expect("Bobby couldn't open its window");
        match shot {
            Some(path) => shoot(window, path, wait, keys, cx),
            None => cx.activate(true),
        }
    });
}

/// Draws the window to `path` off-screen once the app has had `wait` ms to load, then quits.
#[cfg(feature = "shots")]
fn shoot(window: AnyWindowHandle, path: String, wait: u64, keys: String, cx: &mut App) {
    let keys: &'static str = Box::leak(keys.into_boxed_str()); // parse wants text that outlives it; this runs once
    let keystrokes: Vec<Keystroke> = keys.split_whitespace().filter_map(|key| Keystroke::parse(key).map_err(|error| eprintln!("bobby: {key} isn't a key: {error}")).ok()).collect();
    cx.spawn(async move |cx| {
        // A hidden window draws no frames of its own, and views start their work on a draw: draw as a shown one would.
        for _ in 0..wait / 100 {
            cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx)).ok();
        }
        for keystroke in keystrokes {
            cx.update_window(window, move |_, window, cx| window.dispatch_keystroke(keystroke, cx)).ok();
            for _ in 0..4 {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx)).ok();
            }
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
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[cfg(not(feature = "shots"))]
fn shoot(_: AnyWindowHandle, _: String, _: u64, _: String, cx: &mut App) {
    eprintln!("bobby: this build has no --shot (the shots feature is off)");
    cx.quit();
}
