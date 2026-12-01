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
- [x] Keys: j / k, enter on the selected row, esc leaves the search box, ⇧F10 for the row menu
- [x] No row selected at first; the selection stays while filtering and scrolls into view
- [x] A failed open stays on the home page, with the error under the tools
- [~] GitHub's setup opens when opening a PR needs it, then the PR opens; the header's button goes once it's set up
- [~] The Update pill links to the release, with how to update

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
- [x] Toasts have a ✕, and the ones without a timeout stay until dismissed
- [x] Key hints, pills, tooltips and toasts name your own keys, and drop what you have unbound
- [~] A language server's chip opens its card: install, not now, never, copy the command, check again
- [x] Comments pill in the top bar: the count, and a click opens or collapses them all
- [~] The PR title links to GitHub; a range reads `#N · title`
- [~] The file tree opens the folder you are in and scrolls to the current file; folders close by their whole path
- [x] File rows: the level by distance within the core, faint from another core; files by name; the total count
- [~] Rabbit-hole and drift prompts with their buttons (flag and move on, keep going, park it)
- [~] Welcome back after 8 minutes away by any input, with what came before; the break reminder counts active minutes and stays
- [~] A lost server is said once; a review closed on the server reopens
- [~] Refresh keeps your place: the graph swaps under you
- [x] Opening another review from a review stays put until it is ready, and says so if it fails
- [~] The tour as callouts on the page, with your keys; what's new one chip a launch, with its actions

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
- [x] Help sheet lists every action with your keys, the ⌘-click rows, and Got it / Customize keys / Take the tour
- [x] Palette lists every action with its key
- [~] Palette offers GitHub's PR lists, and recents with their commit
- [x] Palette with nothing typed shows last-run, open reviews, commands and cores; matches are ranked, marked and capped at 80
- [~] A commit link typed into the palette opens that commit
- [~] Notes: delete on a code note. Submit: the posted link opens, drafts listed in full, local says what it has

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
- [x] Shift-← → outside Diff are the view's own ← →
- [x] A view's fill, opened folds and camera start afresh each time you come back to it
- [x] Shift-↑ ↓ as ↑ ↓ (treeUp, treeDown); an unbound shift of a named key falls back to the plain key
- [~] A custom key you remove or reset stops working at once
- [~] Keys editor: an unbindable key keeps recording; Reset all only when something is changed; ⌫ del tab names; the web's action titles
- [~] Keys in the uses list (↑ ↓ j k enter o), the reference window (o) and the commits dialog (↑ ↓, opening on the selected commit)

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
- [x] Hovering a name lights up every use of the same symbol on screen; a hand over code while ⌘ is held
- [~] Comments outside a hunk's shown lines: "N comments above / below", which opens the code down to them
- [~] Inspector is a window with a trail: opens at once, ⌘-click inside goes deeper, esc steps back
- [x] Inspector shows the types / imports badge, GitHub ↗, line numbers, coloured code up to 300 lines, and why a name was not found
- [~] Uses grouped in the diff / in the PR / elsewhere, with filters, call and import, the code in place, and keys
- [x] A click on a line's code selects it; a second opens the composer with the kind last used; shift-click extends
- [x] [ ] { } step through every row on screen, across hunks and sides, from the first in view
- [~] More above / below on each hunk, 12 lines a click; e adds 10 around every hunk; an untouched page shows its line ± 6
- [~] High-risk badge on a page and dot on a section
- [x] The end-of-walk page: all reviewed, what is left, what you flagged
- [~] ⌘-click on a removed line says why it can't be inspected; a failed lookup falls back to the graph's definitions
- [~] Reference window: more lines above and below, coloured, ⌘-click inside, o; Show in diff switches view and selects the line
- [x] Esc clears a line selection before zooming out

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
- [~] N visits each unresolved thread in turn, outdated ones too, opening and flashing it
- [~] The Resolved threads setting (hidden)
- [~] GitHub's Viewed box follows a file becoming fully viewed, however its pages were marked
- [x] Drafts and private notes collapse: one, a file's, the PR's
- [~] Private notes float beside the line, with their range; an unfinished one says so (here: under the line, as a card)
- [~] A save that fails keeps what you typed, and says posting or saving meanwhile
- [~] Editing a posted comment: ⌘↵ saves, esc cancels; a reply box per thread, and esc in it; the file note's ⌘↵ and esc
- [~] A comment's link out to GitHub
- [~] GitHub's own rendering of a comment (images, mentions, task lists); Claude's reference links in drafts and notes
- [~] Suggest change goes in at the caret, and works on lines outside the hunks
- [~] Your pending comments can be edited and deleted; a collapsed thread shows its faces and tags; C clears per-thread choices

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
- [~] Every viewer's header works: Mark viewed, layout, comments, note, details, and dragging it
- [x] A click on a viewer or an arrow at the overview keeps the level, and only pans if the file is off stage
- [x] A click into a viewer engages it whatever the focus was, on the section showing there, without scrolling it
- [x] Double-click a viewer's header for details
- [x] Details has the file's header: path, band, +/−, Mark viewed, layout, comments, note, back to all files
- [x] Details' rails list what every section in view relies on and affects, across cores, and follow your reading
- [x] At the core level the camera centres the file on each move
- [x] While you are in a file, unrelated viewers show only their title bar; related means reached from the sections in view
- [x] The Diff edges setting (focused only)
- [x] Shift-← → step back a file, to the section you were reading; nothing when the trail is empty
- [x] The canvas opens with no file engaged
- [x] A section already in view is not scrolled again; a revisited one opens where you left it
- [~] Hover text on faint edges; a renamed file's old path
- [x] A double-click in the file tree always fits the file
- [~] A viewer grows for a composer and the camera keeps it on stage; viewers re-measure for code size, font and spacing (here: the viewer scrolls its code to keep the composer in sight)
- [~] Arrows pick the nearest linked file by distance both ways; ↑ ↓ keep the layout's column after a drag

## Conversation (§4.2)
- [x] Title, state badge, meta
- [x] Description, comments, commits grouped, reviews with threads
- [x] Status: reviews, checks, merge
- [x] Comment, reply, resolve, reactions
- [x] Edit and delete own comments; Review changes button
- [x] Threads fold; code excerpt; View code →
- [x] j / k step between items
- [x] Refreshes every 30 s
- [~] The comment box clears once posted; a failed reply keeps its text and says why; a draft per thread
- [x] ↑ ↓ and j k step over the description, comments, reviews and the box, from where you have scrolled
- [x] Links out to GitHub: the PR, each comment and review, commits, each check's details
- [x] The other checks, folded, and each check's duration
- [~] Outdated threads' "Open in Conversation" opens and centres that thread
- [x] Thread excerpts with line numbers, signs and colour; suggestions as before and after
- [~] Esc cancels an edit; delete's second click expires; a failed edit stays open; resolving folds; the timeline in time order

## Flow (§4.3)
- [x] PR card, core cards, low-signal card; edges
- [x] A core's tree with focus and code
- [x] Concerns (cores grouped by module); folding with +N more
- [x] Card sizes by nearness; pan and zoom; camera per level
- [x] At a core or a page the canvas keeps the whole map: the PR card, the concerns, the open concern's cores, Low-signal
- [x] Arrows follow the drawn tree (parent, child, same depth, else the nearest card); ← with nothing back zooms out
- [x] At the overview ↑ ↓ move between concerns, → opens one
- [x] A click on the card you are on zooms in a level; a drag that ends on a card is not a click
- [~] At the core level the focused card carries its code on the canvas (here: in a pane under the canvas)
- [x] The overview groups cores into concerns by module, the largest first
- [x] The camera you set comes back after a page
- [x] Folding keeps the path to the focus and its neighbours in sight
- [~] High-risk dot, and a card's band and why on hover

## Outline (§4.4)
- [x] Rail: cores with progress dots; the open core's tree with via and band
- [x] Overview, core story with the focused step's code, page
- [x] Arrow keys; f hides the rail
- [x] Folding of long child lists; rail scrolls to the current row
- [x] Arrows with nowhere to go do nothing
- [x] The story scrolls to the step you are on, and to the top for another core
- [~] Relies-on and affects fold separately, each with its own "+N more"
- [~] High-risk dot and band · why on a row; the End page in the reading pane; your own key in the hint

## Lens (§4.5)
- [x] Overview cards; ring with neighbours, focus card, orbit
- [~] Connectors and edge labels; slide on focus change (the slide is not built)
- [x] Click neighbour, orbit dot, focus card
- [x] Arrows: with no edge that way, the first page a dependency level over; ↑ ↓ among pages at the same level; a dead end does nothing
- [x] At the overview the arrows move between cores' core changes and stop at the ends
- [~] High-risk dot on neighbour cards; titles on the orbit's dots and the planets

## Other (§8)
- [x] Commits picker and commit-range reviews
- [x] "Since your last review"
- [x] Stacks: crumb, dialog, define, retarget, notes on code
- [x] Viewed files sent to GitHub
- [x] Viewed state read from GitHub on load
- [x] Theme: system, dark, light
- [x] Palettes warm and silverpoint; fonts; text size; word spacing; motion
- [x] Onboarding / welcome
- [~] Welcome: shown until both tools are settled or skipped; steps inline, each skippable; Start reviewing waits for both
- [~] Motion follows the system's reduce-motion; the theme follows the system as it changes
- [x] Settings' options in the web's order
- [~] Stack: a link to another repo says a stack lives in one repo; a failed retarget offers Try again

## Claude (§9)
- [x] Claude Code setup dialog: install, sign in with a link and a pasted code, ready
- [~] Setup offered on the home page and a moment into a review when Claude isn't set up; the home header's button
- [x] Settings' GitHub CLI… and Claude Code…; the palette's Set up GitHub CLI and Set up Claude Code
- [x] The welcome page's Claude Code step
- [x] Claude is organising pill; Smarter tree ready pill; R and the palette switch to it on the same code
- [~] Toast when Claude's tree comes ready
- [x] Ask from the composer's ✦ Ask, the selection's button or q; starter chips ask at once
- [x] An ask's thread on its lines: questions and answers, follow-up box, Comment from it, Save as note
- [x] An answer filling in as it's written; Stop; Delete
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
- [x] Map: opening the view reads the map again and starts at layer 1, after, fitted
- [~] Map: a pan that ends on a part does not open it; parts the slider has faded out are not clickable
- [~] Map: the drawing card's clock ticks each second
- [~] In a review, Claude's setup is offered once GitHub's closes; a setup under way can't be dismissed
- [~] The answered notice holds off only when the thread is open and in sight, and counts its time while the app is in front

