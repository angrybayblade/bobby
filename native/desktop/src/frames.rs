//! A log of what the window costs, for chasing a stall you can see but a screenshot run can't: `BOBBY_FRAMES=<file>`
//! writes every slow frame by phase, every time the main thread was held up (whatever held it, the GPU included),
//! and the keys, clicks and moves around them.
use gpui_kit::*;
use std::io::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A frame slower than this is written down.
const SLOW_MS: f64 = 12.;
/// A main thread late by more than this was held up.
const STALL_MS: f64 = 30.;

static LOG: OnceLock<Option<(Mutex<std::fs::File>, Instant)>> = OnceLock::new();

fn log() -> &'static Option<(Mutex<std::fs::File>, Instant)> {
    LOG.get_or_init(|| {
        let path = std::env::var_os("BOBBY_FRAMES")?;
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
        Some((Mutex::new(file), Instant::now()))
    })
}

pub fn on() -> bool {
    log().is_some()
}

/// Writes a line, stamped with the seconds since launch.
pub fn note(text: impl AsRef<str>) {
    if let Some((file, start)) = log() {
        if let Ok(mut file) = file.lock() {
            let _ = writeln!(file, "{:9.3}  {}", start.elapsed().as_secs_f64(), text.as_ref());
        }
    }
}

/// Watches the main thread: a tick every 5 ms that comes late means something held the thread that long. Only while
/// a window has focus: behind other windows macOS slows an app's timers on purpose (to 100 or 200 ms), which isn't a stall.
pub fn watch(cx: &mut App) {
    if !on() {
        return;
    }
    note("— frames log started");
    cx.spawn(async move |cx| {
        let mut last = Instant::now();
        loop {
            cx.background_executor().timer(Duration::from_millis(5)).await;
            let late = last.elapsed().as_secs_f64() * 1000. - 5.;
            if late > STALL_MS && cx.update(|cx| cx.active_window().is_some()) {
                note(format!("STALL  main thread held {late:.0} ms"));
            }
            settle();
            last = Instant::now();
        }
    })
    .detach();
    cx.observe_keystrokes(|event, _, _| {
        // A held modifier draws nothing: only a key that does something starts a burst.
        if !matches!(event.keystroke.key.as_str(), "platform" | "shift" | "control" | "alt" | "function") {
            burst("key");
        }
        note(format!("key    {}", event.keystroke.key));
        if let Ok(mut key) = KEY.lock() {
            *key = Some(Instant::now());
        }
    })
    .detach();
}

/// When the last key came, until the frame that answers it is painted: the wait you see, whatever it was spent on.
static KEY: Mutex<Option<Instant>> = Mutex::new(None);

/// A run of wheel, pinch or key events and every frame drawn for it, slow or not: what a gesture really cost.
struct Burst {
    what: &'static str,
    /// Where it happened: the view and level, as `scene` last said.
    scene: String,
    last_event: Instant,
    /// Each frame: when it ended, and its layout, prepaint and paint in ms.
    frames: Vec<(Instant, [f64; 3])>,
    /// Things counted while it ran, by name (`tally`).
    tallies: Vec<(&'static str, usize)>,
}

/// How long after its last event a burst is over.
const BURST_END: Duration = Duration::from_millis(400);

static BURST: Mutex<Option<Burst>> = Mutex::new(None);
static SCENE: Mutex<String> = Mutex::new(String::new());

/// Says where the window is, for the bursts that follow: "diff L1", "map".
pub fn scene(now: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    let now = now();
    if let Ok(mut scene) = SCENE.lock() {
        if *scene != now {
            *scene = now;
        }
    }
}

/// Counts something in the burst under way: a frame that changed the text's size, say.
pub fn tally(what: &'static str) {
    if !on() {
        return;
    }
    if let Some(burst) = BURST.lock().ok().as_mut().and_then(|b| b.as_mut()) {
        match burst.tallies.iter_mut().find(|(name, _)| *name == what) {
            Some((_, n)) => *n += 1,
            None => burst.tallies.push((what, 1)),
        }
    }
}

/// A wheel, pinch or key event: the first of a run starts a burst, and a different kind ends the one before.
fn burst(what: &'static str) {
    let Ok(mut burst) = BURST.lock() else { return };
    let now = Instant::now();
    match burst.as_mut() {
        Some(b) if b.what == what && now.duration_since(b.last_event) < BURST_END => b.last_event = now,
        _ => {
            if let Some(done) = burst.take() {
                summarise(done);
            }
            note(format!("{what:6} …"));
            *burst = Some(Burst { what, scene: SCENE.lock().map(|s| s.clone()).unwrap_or_default(), last_event: now, frames: Vec::new(), tallies: Vec::new() });
        }
    }
}

/// Ends the burst under way once it has been quiet long enough, and writes what it cost.
fn settle() {
    let Ok(mut burst) = BURST.lock() else { return };
    if burst.as_ref().is_some_and(|b| b.last_event.elapsed() > BURST_END) {
        if let Some(done) = burst.take() {
            summarise(done);
        }
    }
}

/// One line for a burst: its frames' median, 90th percentile and worst, by phase, and how far apart they came
/// (8.3 ms apart is every refresh of a 120 Hz display; 16.7 is every other).
fn summarise(burst: Burst) {
    let n = burst.frames.len();
    if n < 2 {
        return;
    }
    let pick = |mut values: Vec<f64>| {
        values.sort_by(|a, b| a.total_cmp(b));
        (values[values.len() / 2], values[values.len() * 9 / 10], values[values.len() - 1])
    };
    let (total, total90, worst) = pick(burst.frames.iter().map(|(_, p)| p.iter().sum()).collect());
    let phase = |i: usize| pick(burst.frames.iter().map(|(_, p)| p[i]).collect()).0;
    let (gap, gap90, _) = pick(burst.frames.windows(2).map(|w| w[1].0.duration_since(w[0].0).as_secs_f64() * 1000.).collect());
    let over = burst.frames.iter().filter(|(_, p)| p.iter().sum::<f64>() > 8.3).count();
    let span = burst.frames[n - 1].0.duration_since(burst.frames[0].0).as_secs_f64();
    let tallies: String = burst.tallies.iter().map(|(name, count)| format!(" · {name} {count}")).collect();
    note(format!(
        "burst  {} in {}: {n} frames in {span:.2} s · median {total:.1} ms, p90 {total90:.1}, worst {worst:.1} (layout {:.1} · prepaint {:.1} · paint {:.1}) · {over} over 8.3 ms · {gap:.1} ms apart, p90 {gap90:.1}{tallies}",
        burst.what,
        if burst.scene.is_empty() { "?" } else { &burst.scene },
        phase(0),
        phase(1),
        phase(2)
    ));
}

/// Its child, timed: layout (the views' render included), prepaint and paint.
pub struct Timed {
    pub child: AnyElement,
    start: Option<Instant>,
    laid: Option<Instant>,
    prepainted: Option<Instant>,
}

impl Timed {
    pub fn new(child: AnyElement) -> Self {
        Self { child, start: None, laid: None, prepainted: None }
    }
}

impl Element for Timed {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        self.start = Some(Instant::now());
        let id = self.child.request_layout(window, cx);
        (id, ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.laid = Some(Instant::now());
        self.child.prepaint(window, cx);
        self.prepainted = Some(Instant::now());
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        // Before the child's own listeners: one of them may keep an event to itself.
        window.on_mouse_event(|e: &MouseDownEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                note(format!("click  {:.0},{:.0}", f32::from(e.position.x), f32::from(e.position.y)));
            }
        });
        window.on_mouse_event(|_: &ScrollEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                burst("wheel");
            }
        });
        window.on_mouse_event(|_: &PinchEvent, phase, _, _| {
            if phase == DispatchPhase::Capture {
                burst("pinch");
            }
        });
        self.child.paint(window, cx);
        if let (Some(start), Some(laid), Some(prepainted)) = (self.start, self.laid, self.prepainted) {
            let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.;
            let end = Instant::now();
            let total = ms(start, end);
            if let Some(burst) = BURST.lock().ok().as_mut().and_then(|b| b.as_mut()) {
                burst.frames.push((end, [ms(start, laid), ms(laid, prepainted), ms(prepainted, end)]));
            }
            if let Some(key) = KEY.lock().ok().and_then(|mut key| key.take()) {
                let wait = ms(key, end);
                if wait > SLOW_MS {
                    note(format!("answer {wait:5.1} ms after the key"));
                }
            }
            if total > SLOW_MS {
                note(format!("frame  {total:5.1} ms  (layout {:.1} · prepaint {:.1} · paint {:.1})", ms(start, laid), ms(laid, prepainted), ms(prepainted, end)));
            }
        }
    }
}
