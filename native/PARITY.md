# Parity with the web app

The measure for the hill climb to 1:1 parity (LLM features excluded: agent review, asks, map, Claude setup and
tree). One line per behaviour of the web app, from `WEBAPP.md`. A line is:

- `[x]` built and checked (an off-screen screenshot, a simulated key, or a test);
- `[~]` built, not checked (it needs a click or typing the harness can't make), or built in part;
- `[ ]` not built.

Score = (`[x]` + ½ `[~]`) ÷ lines. `sh native/parity.sh` prints it. Lines are only added when the spec has
something this list missed; a line is never reworded to pass.

## Home (§3.1)
- [x] Recents with progress, drafts, last opened
- [x] GitHub lists: review requested, mine, all, with counts and empty texts
- [x] Search box filters, and opens a pasted PR link or owner/repo#n
- [~] Repo and author filters
- [x] Stale lists first, then fresh; refresh button
- [x] Arrow keys move, enter opens
- [~] `/` focuses the search; `o` opens on GitHub
- [~] Row menu (open, open on GitHub, copy links)
- [x] Tags: approved, open, draft
- [~] Lists refresh every 3 minutes, and recents on window focus
- [ ] gh setup offer and dialog (install, sign in)
- [~] SSH retry card when HTTPS clone fails
- [x] Build screen with steps, elapsed, back home and try again
- [~] "Open this review?" card for a review never opened
- [x] Update pill when a release is out
- [x] Brand logo

## Shell (§3.2–3.9)
- [x] Top bar: brand, PR title by kind (PR, commit, range, local)
- [x] Progress: core and overall counts with minutes left
- [x] Progress bars beside the counts
- [x] View switcher, segmented
- [~] Drafts pill opens submit; unresolved pill goes to the next thread
- [x] Switches for tests, generated, unchanged, with tooltips
- [~] Notes button (with count), file-tree button, settings button
- [~] Refresh pill for new commits, branch switched, restacked
- [~] "Since your review" pill
- [ ] Language-server chips and their card
- [x] Crumbs: PR, commit range, core, page; click sets the level
- [x] Layout switch and level meter
- [~] Parked thought in the crumb bar
- [x] Key-hint footer per level and view
- [~] Hints fade once learned (settings.hints, hintUses)
- [x] File tree: folders merged, glyphs, level tags, counts, current file
- [~] File tree: filter, viewed box, side switch, click to focus
- [~] File tree: folders fold; comment counts; double-click fits the file
- [x] Toast: core intro on entering a core
- [~] Toast: core done recap; new comments; release; undo
- [ ] Attention aids: break reminder, rabbit hole, drift, welcome back
- [~] Welcome-back dialog on load; start-here note
- [x] Status poll keeps the review held and rereads the discussion
- [x] Start position: entry point, else resume, else first unreviewed
- [x] Position saved to the server
- [ ] Tour and what's new

## Dialogs (§3.7, §3.10)
- [x] Submit: counts, summary, drafts with where each lands
- [x] Submit: post comment / approve / request changes; errors; posted
- [~] Submit: delete a draft from the list
- [x] Settings dialog
- [~] Settings: every row of the web dialog (style, font, size, spacing, motion, hints, edges, timebox, rabbit, drift, updates)
- [x] Help sheet with every key
- [ ] Keys editor (rebind, reset)
- [~] Notes dialog: PR notes, add, delete, jump to code notes
- [~] Park a thought
- [x] Command palette: commands, cores, files, pages
- [~] Command palette: other PRs, recent items first, typed PR links

## Keys (§7)
- [x] Walk: j k J K n ! F, space
- [x] Zoom: enter + = esc - _
- [x] Arrows per view; shift-arrows trail
- [x] f fill, d fit, g details, e expand
- [x] Views: v, ctrl-. ctrl-, ctrl-1…6
- [x] l t T G U C
- [x] a u x
- [x] ] [ } { line selection; c comment; m note
- [x] N next unresolved; s M p , ?
- [x] ⌘K palette
- [x] Esc unwinding (closes what's open first; keeps a composer's text as an unfinished draft)

## Code page (§5)
- [x] Sections per page with title, stat, reviewed box
- [x] Inline and split layouts; syntax colours; word-level emphasis
- [ ] Hunk header reads `L<n> · <context>` with its own +a −d
- [ ] Coloured bar beside changed, selected and current rows
- [~] Context expansion (whole file, folded) — the web's is 12 lines per click
- [ ] Folding of long blocks
- [~] Low-signal page collapsed with reasons
- [x] Why a page is here (outside file viewers)
- [~] Line selection by click, shift-click, drag; the + on a line
- [ ] Selection popover (comment, note)
- [ ] Per-file layout override
- [x] Inspector: ⌘-click a name (definition, hover, code)
- [~] References: ⌘⇧-click
- [x] Mark viewed per file, mirrored to GitHub

## Comments (§6)
- [x] GitHub threads under their lines, Markdown, avatars, time
- [x] Reply, resolve / unresolve
- [~] Reactions: chips toggle
- [~] Reactions: picker for all eight
- [x] Drafts under their lines; delete
- [x] Private notes under their lines; delete
- [x] Composer: comment or note, range label, ⌘↵ saves, cancel
- [~] Composer: suggest change
- [x] Unfinished drafts (kept on esc or moving on), Continue
- [~] Edit and delete your posted comments
- [ ] Suggestion blocks rendered before/after
- [x] Resolved threads collapsed; C collapses all
- [ ] Per-file comment toggle; "Show more" on long bodies
- [~] Whole-file threads section; file notes section and composer
- [~] Outdated threads button → Conversation
- [x] Pending-review comments tagged, no footer
- [~] Undo after deleting a draft or note
- [~] New-comment toast

## Diff (§4.1)
- [x] A viewer per file placed as a graph (layered)
- [x] Pan and zoom, text capped at 1.1×
- [x] Levels: overview frame, core frame, details with rails
- [x] Viewer header: path, band chip, stat, mark viewed, details
- [ ] Viewer header: layout toggle, comments toggle, file note
- [x] Active viewer, related viewers, dimming
- [~] Click a viewer to enter it; click the background to leave
- [x] Edges from the active file with labels; faint background edges
- [ ] Edges anchored at sections, pinned when scrolled out, merged
- [ ] Current section bar; reviewed sections dimmed
- [~] Scroll → focus; follow scrolls related viewers
- [x] Arrow keys move along the graph
- [x] Fill and fit
- [ ] Drag a viewer by its header
- [x] Group headings (core names, not linked)
- [ ] History trail persisted per PR
- [~] Camera glides

## Conversation (§4.2)
- [x] Title, state badge, meta
- [x] Description, comments, commits grouped, reviews with threads
- [x] Status: reviews, checks, merge
- [~] Comment, reply, resolve, reactions
- [~] Edit and delete own comments; Review changes button
- [x] Threads fold; code excerpt; View code →
- [ ] j / k step between items
- [x] Refreshes every 30 s

## Flow (§4.3)
- [x] PR card, core cards, low-signal card; edges
- [x] A core's tree with focus and code
- [ ] Concerns (cores grouped by module); folding with +N more
- [ ] Card sizes by nearness; pan and zoom; camera per level

## Outline (§4.4)
- [x] Rail: cores with progress dots; the open core's tree with via and band
- [x] Overview, core story with the focused step's code, page
- [x] Arrow keys; f hides the rail
- [ ] Folding of long child lists; rail scrolls to the current row

## Lens (§4.5)
- [x] Overview cards; ring with neighbours, focus card, orbit
- [ ] Connectors and edge labels; slide on focus change
- [~] Click neighbour, orbit dot, focus card

## Other (§8)
- [~] Commits picker and commit-range reviews
- [~] "Since your last review"
- [ ] Stacks: crumb, dialog, define, retarget, notes on code
- [x] Viewed files sent to GitHub
- [~] Viewed state read from GitHub on load
- [x] Theme: system, dark, light
- [~] Palettes warm and silverpoint; fonts; text size; word spacing; motion
- [ ] Onboarding / welcome
