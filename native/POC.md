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
- **Keys:** the web app's whole default map (WEBAPP.md §7.2) bar the LLM ones: the walk, the arrows as each view
  reads them, the trail (shift-← →), zoom, fill / fit / details, expand, views (v, ctrl-1…6), layout, switches,
  marks, line selection (] [ } {), comment and note (c m), dialogs. The help sheet (?) lists them.
- **Look:** Bobby's GitHub palette by its stylesheet's names (ui.rs), its segmented controls, key caps, pills,
  glyphs and check boxes; the bars, tree and viewer headers follow the web app's sizes.

## Checked, and not

- Checked by off-screen screenshots: every screen above in light or dark; keys end to end (`--keys "j j a"`
  moved, marked, and the server saved it).
- Not exercised (no clicks or typing off-screen): the composer, replying, resolving, reactions, submitting,
  the conversation composer, the refresh pill, home's filters and keys. They compile against the same model
  calls the checked paths use.

## Not built

- On Diff's canvas (built: graph placement, pan, wheel and pinch zoom, ⌘= ⌘- ⌘0, fit on `d`, labelled edges from
  the file you're in, dimming, click a file to enter it): dragging a viewer by its header, edges anchored at
  sections rather than file headers, fill mode (`f`), the history trail, group headings, a camera that glides.
- Scroll → focus (the page you scroll to becomes the focus). The keys editor (rebinding).
- The code viewer's own rows: hunk headers read `@@ -1,6 +1,6 @@` (the library's), not Bobby's `L117 · fn`;
  no coloured bar beside changed lines; "more above / below" is the library's "N unchanged lines".
- Unfinished ("wip") drafts on esc, editing and deleting posted
  comments, suggestions, outdated-thread links, comment collapse settings.
- Inspector (⌘-click a name), references, language-server chips.
- Commits picker, "since your last review", stacks.
- Tour, what's new, attention aids (break, rabbit hole, drift), welcome back, core intro toasts, hint fading.
- Home: gh setup, SSH retry, row menu. Onboarding. The keys editor. Palettes other than GitHub, fonts, text size.
- Flow: grouping cores by module, folding, zoom. Lens: connectors. Outline: folding long lists.
- LLM features (out of scope): agent review, asks, map, Claude setup, Claude's tree switch.

## Running it

    cd native && cargo run --release -- --server http://127.0.0.1:4200

Opening a review the server isn't holding builds it as the web app would, Claude included. For tests, open it
first with `noLlm` (target/shot.sh does).

## Log

- rc26 + 8 commits: first prototype on plain gpui 0.2.2 (home + one diff list). Replaced by the Kit build.
- Then the Kit build, a commit per piece: foundation and home, model, shell and Diff, comments, dialogs, Outline,
  Lens, Conversation, Flow, palette, whole-file sections.
