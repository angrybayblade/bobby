# Native app POC: plan and state

Goal (user, 2026-11-26): the closest POC to current Bobby as a native app, without the LLM integrations
(agent review, asks, map view, Claude setup). Server stays the Bun one; the app is a client of its HTTP API.

## Decisions

- **Stack:** `gpui-kit` 0.11 (crates.io; Longbridge's component library, pins `gpui-pre` 0.3.14, a snapshot of
  Zed's GPUI). It supplies Diff (unified/split, word emphasis, annotations, context folding), Input/Textarea,
  TextView (Markdown), Dialog, Popover, Menu, Command, virtual lists. Builds with Command Line Tools only.
- **Reference:** `native/WEBAPP.md` is the porting spec of the web app (API, data model, screens, views, comments,
  keys). `native/target/ref/gpui-kit` is a checkout of the library with docs (`website/component/*.md`,
  `skills/gpui-kit/references`). Rule from its docs: never invent an API, grep the source.
- **Checking the UI:** `bobby-desktop --shot <png> [--view id] [--level n] [--focus pid] [--do dialog] [--keys "j a"]
  <review>` renders the window
  off-screen (GPUI `render_to_image`, `test-support` feature) and quits. Never capture the user's screen.
- **Test server:** dev server on :4200 (`BOBBY_HOME=~/.bobby-dev`); test review `ComposioHQ/platform/15197`
  opened with `noLlm: true` (`target/shot.sh NAME [args]` does both). GitHub writes only on the sandbox PR
  `angrybayblade/bobby-sandbox#1`.
- **Diff's canvas zooms through the rem.** GPUI has no CSS-style scale, but a subtree can be drawn with another
  rem size (`Window::with_rem_size`), and the diff viewer sizes its code from the rem. `Scaled` (review/canvas.rs)
  wraps each file viewer so; positions and sizes are multiplied by the zoom in the layout.

## Built

- **Home:** recents, the three GitHub lists, repo and author filters, search, opening by link, the build screen.
- **Review shell:** top bar (progress, views, drafts/submit, the three switches, notes, settings, the refresh pill),
  crumbs with the layout switch and level meter, file tree with viewed boxes, key hints, toasts.
- **Views:** Diff (a canvas of file viewers placed as a graph; a file's details at level 2), Conversation, Lens,
  Outline, Flow. All but Conversation share `CodePane` (review/code.rs).
- **Code:** sections under what-and-why headers, inline or split, syntax colours, word-level emphasis, mark
  reviewed, open a section to its whole file (folded context).
- **Comments:** GitHub threads (reply, resolve, reactions, folded when resolved), drafts, private notes, the
  composer on a line or a range; submit with where each draft lands.
- **Dialogs:** submit, notes, park a thought, settings, keys; the command palette on ⌘K.
- **Claude:** setting up Claude Code; its tree (organising, then offered, R switches); asking about lines (q, ✦ Ask,
  answers streaming onto their lines, follow-ups, notices when one lands); reviewing the PR (the ✦ pill and Q, a
  prompt with your tools, progress, a walk through the findings, findings on their lines); the Map view (layers laid
  out by `map_layout.rs`, before and after on a slider or split); Claude's `ref://` links open a reference window.
  Checked on the sandbox PR against real Claude runs (the only PR tests may run Claude on).
- **Keys:** the web app's whole default map (WEBAPP.md §7.2): the walk, the arrows as each view
  reads them, the trail (shift-← →), zoom, fill / fit / details, expand, views (v, ctrl-1…6), layout, switches,
  marks, line selection (] [ } {), comment and note (c m), dialogs. The help sheet (?) lists them.
- **Look:** Bobby's GitHub palette by its stylesheet's names (ui.rs), its segmented controls, key caps, pills,
  glyphs and check boxes; the bars, tree and viewer headers follow the web app's sizes.

## Checked, and not

`PARITY.md` is the list: each line built and checked by a real run, built but not fully checked, or missing;
`sh native/parity.sh` scores it. Runs are off-screen (`--shot` with `--keys` scripts of keys, clicks, drags and
typing), and GitHub writes are made on the sandbox PR and undone.

## Not built, or not all there

- **Look settings:** the three styles, light and dark, the reading fonts and the text size apply; word spacing
  doesn't (GPUI has no word spacing).
- **Not checked for want of a case:** a refresh that succeeds (`--do update` fakes new commits; the dev server
  then answers that there's nothing to refresh to); pressing the SSH retry card's or gh setup's buttons, which would
  really clone or install (`--do ssh`, `gh-install`, `gh-login` and `gh-code` draw them); the home lists' 3-minute
  reload and recents on focus (a shot's window is hidden, and never comes to the front).
- **Claude, not checked:** the setup offered when Claude isn't set up (the dev machine's is); the toast as Claude's
  tree comes ready; an answer filling in as it's written, Stop and Delete on an ask, the notice's Show answer;
  stopping a review (the sandbox's finish in about a minute) and the tools' reset and refresh; the Map's failed and
  stale banners. `--do claude-install|-login|-code|-ready`, `static` and `organising` draw what can't be reached.
- **Checked by unit tests:** Flow's +N more and its concerns (no PR at hand has a page with more than six children
  or more than six cores); the new-comment toast's wording (the sandbox has only your comments, which it skips).
  `--do release` fakes a release.
- **Diff's faint lines** don't name what they tie when hovered.
- **Performance** is untouched: every pan and zoom step redraws and re-lays out text.
- LLM features (out of scope): agent review, asks, map, Claude setup, Claude's tree switch.

- **Zoom moves in steps.** Text at a size it wasn't at last frame is shaped again line by line, and at a size it
  has never been at its letters are drawn from nothing: a zoom that gave every frame a new size cost three times a
  pan. So Diff's canvas zooms 32 steps to a doubling under 1.1× (`text_step`, review/canvas.rs) and the Map 48
  (`snap`, review/map.rs), frame and text together. Text in steps under a frame scaled freely was tried: it
  jumped about inside its frame.
- **Kept between frames.** GPUI draws a view again only when it or what it read changed, if it's placed with
  `AnyView::cached`, and only at the same place: code panes (`code::kept`), the file tree, the bar on top and the
  key hints are (`ui::Island` for the parts of a view). A pane the diff viewer must draw twice after a resize
  asks for it itself (CodePane's render).
- **Measuring:** `target/hc.sh [runs]` times every view's pan, zoom, key step, hover and idle frame off-screen
  (`--keys "bench:pan bench:zoom bench:sip bench:key:j bench:hover idle"`). `BOBBY_FRAMES=<file>` in a real window
  writes a line per gesture: its view, every frame's median and worst by phase, how far apart they came. Off-screen
  medians match the window's. The first frame after a pause costs two to four times the rest, in either: the
  processor waking, not the app.
- **Deliberate differences from the web app:** the bar's right side reads level, meter, Inline / Split; zoom in
  steps (above).

## Running it

    cd native && cargo run --release -- --server http://127.0.0.1:4200

Opening a review the server isn't holding builds it as the web app would, Claude included. For tests, open it
first with `noLlm` (target/shot.sh does).

## Log

- rc26 + 8 commits: first prototype on plain gpui 0.2.2 (home + one diff list). Replaced by the Kit build.
- Then the Kit build, a commit per piece: foundation and home, model, shell and Diff, comments, dialogs, Outline,
  Lens, Conversation, Flow, palette, whole-file sections.
