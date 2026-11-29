# Parity with the web app

The measure for the hill climb to 1:1 parity, Claude's features included (§9, added after the rest). One line per
behaviour of the web app, from `WEBAPP.md`. A line is:

- `[x]` built and checked (an off-screen screenshot, a simulated key, or a test);
- `[~]` built, not checked (it needs a click or typing the harness can't make), or built in part;
- `[ ]` not built.

Score = (`[x]` + ½ `[~]`) ÷ lines. `sh native/parity.sh` prints it. Lines are only added when the spec has
something this list missed; a line is never reworded to pass.

## Home (§3.1)
- [x] Recents with progress, drafts, last opened
- [x] GitHub lists: review requested, mine, all, with counts and empty texts
- [x] Search box filters, and opens a pasted PR link or owner/repo#n
- [x] Repo and author filters
- [x] Stale lists first, then fresh; refresh button
- [x] Arrow keys move, enter opens
- [x] `/` focuses the search; `o` opens on GitHub
- [x] Row menu (open, open on GitHub, copy links)
- [x] Tags: approved, open, draft
- [~] Lists refresh every 3 minutes, and recents on window focus
- [x] gh setup offer and dialog (install, sign in)
- [x] SSH retry card when HTTPS clone fails
- [x] Build screen with steps, elapsed, back home and try again
- [x] "Open this review?" card for a review never opened
- [x] Update pill when a release is out
- [x] Brand logo

## Shell (§3.2–3.9)
- [x] Top bar: brand, PR title by kind (PR, commit, range, local)
- [x] Progress: core and overall counts with minutes left
- [x] Progress bars beside the counts
- [x] View switcher, segmented
- [x] Drafts pill opens submit; unresolved pill goes to the next thread
- [x] Switches for tests, generated, unchanged, with tooltips
- [x] Notes button (with count), file-tree button, settings button
- [x] Refresh pill for new commits, branch switched, restacked
- [x] "Since your review" pill
- [x] Language-server chips and their card
- [x] Crumbs: PR, commit range, core, page; click sets the level
- [x] Layout switch and level meter (native order: the level's name, its meter, then Inline / Split)
- [x] Parked thought in the crumb bar
- [x] Key-hint footer per level and view
- [x] Hints fade once learned (settings.hints, hintUses)
- [x] File tree: folders merged, glyphs, level tags, counts, current file
- [x] File tree: filter, viewed box, side switch, click to focus
- [x] File tree: folders fold; comment counts; double-click fits the file
- [x] Toast: core intro on entering a core
- [x] Toast: core done recap; new comments; release; undo
- [x] Attention aids: break reminder, rabbit hole, drift, welcome back
- [x] Welcome-back dialog on load; start-here note
- [x] Status poll keeps the review held and rereads the discussion
- [x] Start position: entry point, else resume, else first unreviewed
- [x] Position saved to the server
- [x] Tour and what's new

## Dialogs (§3.7, §3.10)
- [x] Submit: counts, summary, drafts with where each lands
- [x] Submit: post comment / approve / request changes; errors; posted
- [x] Submit: delete a draft from the list
- [x] Settings dialog
- [x] Settings: every row of the web dialog (style, font, size, spacing, motion, hints, edges, timebox, rabbit, drift, updates)
- [x] Help sheet with every key
- [x] Keys editor (rebind, reset)
- [x] Notes dialog: PR notes, add, delete, jump to code notes
- [x] Park a thought
- [x] Command palette: commands, cores, files, pages
- [x] Command palette: other PRs, recent items first, typed PR links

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
- [x] Hunk header reads `L<n> · <context>` with its own +a −d
- [x] Coloured bar beside changed, selected and current rows
- [x] Context expansion (whole file, folded) — the web's is 12 lines per click
- [x] Folding of long blocks
- [x] Low-signal page collapsed with reasons
- [x] Why a page is here (outside file viewers)
- [x] Line selection by click, shift-click, drag; the + on a line
- [x] Selection popover (comment, note)
- [x] Per-file layout override
- [x] Inspector: ⌘-click a name (definition, hover, code)
- [x] References: ⌘⇧-click
- [x] Mark viewed per file, mirrored to GitHub

## Comments (§6)
- [x] GitHub threads under their lines, Markdown, avatars, time
- [x] Reply, resolve / unresolve
- [x] Reactions: chips toggle
- [x] Reactions: picker for all eight
- [x] Drafts under their lines; delete
- [x] Private notes under their lines; delete
- [x] Composer: comment or note, range label, ⌘↵ saves, cancel
- [x] Composer: suggest change
- [x] Unfinished drafts (kept on esc or moving on), Continue
- [x] Edit and delete your posted comments
- [x] Suggestion blocks rendered before/after
- [x] Resolved threads collapsed; C collapses all
- [x] Per-file comment toggle; "Show more" on long bodies
- [x] Whole-file threads section; file notes section and composer
- [x] Outdated threads button → Conversation
- [x] Pending-review comments tagged, no footer
- [x] Undo after deleting a draft or note
- [x] New-comment toast

## Diff (§4.1)
- [x] A viewer per file placed as a graph (layered)
- [x] Pan and zoom, text capped at 1.1× (native: under 1.1× the zoom moves in steps of about 2%)
- [x] Levels: overview frame, core frame, details with rails
- [x] Viewer header: path, band chip, stat, mark viewed, details
- [x] Viewer header: layout toggle, comments toggle, file note
- [x] Active viewer, related viewers, dimming
- [x] Click a viewer to enter it; click the background to leave
- [x] Edges from the active file with labels; faint background edges
- [x] Edges anchored at sections, pinned when scrolled out, merged
- [x] Current section bar; reviewed sections dimmed
- [x] Scroll → focus; follow scrolls related viewers
- [x] Arrow keys move along the graph
- [x] Fill and fit
- [x] Drag a viewer by its header
- [x] Group headings (core names, not linked)
- [x] History trail persisted per PR
- [x] Camera glides

## Conversation (§4.2)
- [x] Title, state badge, meta
- [x] Description, comments, commits grouped, reviews with threads
- [x] Status: reviews, checks, merge
- [x] Comment, reply, resolve, reactions
- [x] Edit and delete own comments; Review changes button
- [x] Threads fold; code excerpt; View code →
- [x] j / k step between items
- [x] Refreshes every 30 s

## Flow (§4.3)
- [x] PR card, core cards, low-signal card; edges
- [x] A core's tree with focus and code
- [x] Concerns (cores grouped by module); folding with +N more
- [x] Card sizes by nearness; pan and zoom; camera per level

## Outline (§4.4)
- [x] Rail: cores with progress dots; the open core's tree with via and band
- [x] Overview, core story with the focused step's code, page
- [x] Arrow keys; f hides the rail
- [x] Folding of long child lists; rail scrolls to the current row

## Lens (§4.5)
- [x] Overview cards; ring with neighbours, focus card, orbit
- [x] Connectors and edge labels; slide on focus change
- [x] Click neighbour, orbit dot, focus card

## Other (§8)
- [x] Commits picker and commit-range reviews
- [x] "Since your last review"
- [x] Stacks: crumb, dialog, define, retarget, notes on code
- [x] Viewed files sent to GitHub
- [x] Viewed state read from GitHub on load
- [x] Theme: system, dark, light
- [~] Palettes warm and silverpoint; fonts; text size; word spacing; motion
- [x] Onboarding / welcome

## Claude (§9)
- [x] Claude Code setup dialog: install, sign in with a link and a pasted code, ready
- [~] Setup offered on the home page and a moment into a review when Claude isn't set up; the home header's button
- [x] Settings' GitHub CLI… and Claude Code…; the palette's Set up GitHub CLI and Set up Claude Code
- [x] The welcome page's Claude Code step
- [x] Claude is organising pill; Smarter tree ready pill; R and the palette switch to it on the same code
- [~] Toast when Claude's tree comes ready
- [x] Ask from the composer's ✦ Ask, the selection's button or q; starter chips ask at once
- [x] An ask's thread on its lines: questions and answers, follow-up box, Comment from it, Save as note
- [~] An answer filling in as it's written; Stop; Delete
- [x] A notice in the corner when an answer comes in while you're elsewhere
- [~] The notice's Show answer goes to its thread
- [x] Claude's references open a window: the code, the PR's changes marked, Show in diff, GitHub
- [x] Review with Claude dialog: focus, ideas, your tools (Off / Read / All); its progress, step by step
- [~] Stopping a review; resetting or refreshing the tools
- [x] The top bar's ✦: at rest, Reviewing…, N findings; Q
- [x] Findings walk: summary, severity, location, excerpt, add, dismiss, skip, keys; o shows it in Diff
- [x] The walk's Edit first, Bring it back and done screen
- [x] Findings on their lines
- [x] Add to review and Dismiss (with Undo) on a finding's lines
- [x] Palette: Claude's tools for this PR…, Go through Claude's findings
- [x] Map: Draw the map, then its steps and clock while Claude draws
- [x] Map layers laid out top to bottom; the slider fades before and after; split side by side
- [x] Map zooms (native: in steps of about 1.5%); a part opens its code; crumbs, layer meter, slider; ← → enter esc
- [~] Map's banners (redrawing, failed, stale) and Redraw
- [x] Map in the view switcher, Ctrl+2, the tour and the help sheet

