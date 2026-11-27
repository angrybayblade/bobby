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
- **Checking the UI:** `bobby-desktop --shot <png> [--view <id>] [--level n] <review>` renders the window
  off-screen (GPUI `render_to_image`, `test-support` feature) and quits. Never capture the user's screen.
- **Test server:** dev server on :4200 (`BOBBY_HOME=~/.bobby-dev`); test review `ComposioHQ/platform/15197`
  opened with `noLlm: true`. GitHub writes only on the sandbox PR `angrybayblade/bobby-sandbox#1`.
- **Diff view on a canvas** (pan/zoom of file viewers with edges) has no GPUI equivalent of CSS scale; the POC
  adapts it (see Diff below).

## Milestones

1. [ ] Foundation on gpui-kit: app, theme (GitHub light/dark), API client + types, screenshot harness.
2. [ ] Home: recents, GitHub lists, filters, open by link, build screen.
3. [ ] Review model: index, marks, progress, focus/level, walk navigation, status poll.
4. [ ] Shell: top bar, crumbs, file tree, key hints, view switcher, toggles.
5. [ ] Code page: file viewer from hunks/snippets, sections, viewed, layout inline/split.
6. [ ] Comments: threads, drafts, composer, replies, resolve, reactions, notes; submit dialog.
7. [ ] Views: Diff, Conversation, Outline, Lens, Flow.
8. [ ] Keys, command palette, settings, help, park, notes dialog.
9. [ ] Commits picker, since-last-review, stack, inspector, toasts.

## Log

- rc26 + 8 commits: first prototype on plain gpui 0.2.2 (home + one diff list). Being replaced by the Kit build.
