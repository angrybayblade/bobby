# Changelog

What changed in each release, newest first. Each release's full notes, with install commands, are on [GitHub releases](https://github.com/angrybayblade/bobby/releases).

## 0.1.0 (2026-12-30)

Bobby's first stable release, with a desktop app for macOS.

- **A desktop app for macOS:** `Bobby.app`, a native window onto Bobby with everything the web app has, ships with each release (Apple Silicon and Intel in one). It carries its own server: opened with no Bobby running, it starts one and stops it when you quit; with one running, it uses that. It isn't signed with an Apple Developer ID yet, so macOS asks once before opening it ([how](docs/getting-started.md#install)).

## 0.1.0-rc26 (2026-11-19)

Reviews open a third faster on your machine, and in half the time on a remote Bobby.

- **Reviews open faster:** a review's page starts a third sooner on your machine (about 310 ms, from 455, on a 30-file PR), and in half the time on a remote Bobby, as on a VM (about 0.7 s, from 1.3 s over a 40 ms link).
  - The page no longer waits for Google Fonts before it starts. Fonts are asked for only by a style or reading font that uses one; GitHub's style in the system font, the default, asks for none.
  - The review's data is asked for while the page's scripts load, and the scripts are all asked for at once.
  - Diff doesn't lay out the code of files that are certainly taller than their frame until they're on screen.
  - Opened from another machine, answers are compressed (a review's data: 137 KB, from 841 KB) and not sent again while the browser's copy is right: a reload transfers 23 KB, from 1.6 MB.

## 0.1.0-rc25 (2026-11-17)

The first launch opens in GitHub's colours, and the exe.dev prompt has a page of its own.

- **The first launch opens in GitHub's colours:** the setup page, and any page before you've picked a style, used Bobby's warm palette, which is for the website. They now open as the app does by default, in GitHub's colours, light or dark as your system is.
- **The exe.dev prompt has a page of its own:** [Bobby on exe.dev](docs/exe_dev.md), with what it does and what to do when it doesn't work.

## 0.1.0-rc24 (2026-11-16)

Bobby on an exe.dev VM at the machine's own address, with a prompt that sets it up.

- **Bobby on an exe.dev VM, at the machine's address:** getting-started has a prompt to give your agent, which sets Bobby up at `https://<vm>.exe.xyz/`, behind exe.dev's login. It replaces the exe.dev skill.
- **`bobby start` takes `--port`, `--host` and `--allow-host`,** so a Bobby started in the background can listen on a VM's address.
- **Fix: behind a proxy that changes the Host it passes on, Bobby's buttons did nothing.** A change is now taken from Bobby's page at any name you allowed with `--allow-host`, whatever Host the proxy sends.

## 0.1.0-rc23 (2026-11-16)

A setup page on the first launch installs and signs in to GitHub's CLI and Claude Code, `bobby uninstall` and `bobby clean --stale` free the disk, and the home page shows GitHub's lists straight away.

- **A setup page on the first launch:** the first time you run Bobby, its page opens on **Welcome to Bobby**, which installs GitHub's CLI and Claude Code and signs you in to each (or lets you skip either), then opens the PR, branch or home page you asked for. Until then, every page leads there. It replaces the dialogs that offered each setup over the home page or a review, where the tour's own key, `enter`, could start the Claude Code install by mistake.
- **Fix: the "what leaves your machine" link in Claude's setup went nowhere.** It pointed at the site's old address; it's now usebobby.app.
- **The home page shows GitHub's lists straight away:** Review requested, My PRs and All waited 3–4 seconds on GitHub every time Bobby started. They now open on the lists from last time, and GitHub's fresh answer replaces them a few seconds later. A refresh keeps them on screen too, instead of going back to "Asking GitHub…".
- **`bobby uninstall`:** removes Bobby: `~/.bobby` and the binary, after showing what and how much, and asking. `--keep-data` keeps your reviews' progress and settings. GitHub's CLI and Claude Code stay, with how to remove them too.
- **`bobby clean --stale`:** removes what Bobby keeps for reviews you're done with: PRs merged or closed, or not opened in 30 days (`--days`), with their progress, cache, exported trees and clones no review uses any more. Reviews with unsent drafts or notes are kept. It lists everything first and asks.
- **Exported trees no longer pile up:** the daily tidy-up removes copies of commits not used in a month.

## 0.1.0-rc22 (2026-11-11)

Diff stays smooth on large PRs, and two fixes: back from a page opened elsewhere frames the file, and shift-click no longer selects the code as text.

- **Fix: back from a page opened elsewhere, Diff lost the file.** Open code in Diff from the Map or the code viewer (**Show in diff**), press `esc`, and the canvas came back where it last was, with the file off to the side. It now frames the file.
- **Fix: shift-click painted the code blue.** Selecting lines by shift-clicking also stretched the browser's text selection over everything in between. Only the lines are selected now.
- **Diff moves smoothly on large PRs:** on a PR with a hundred-odd files, moving between files and pages dropped a quarter of its frames, and zooming between the overview and a core froze for nearly half a second. Both now run without stalls. Files you're not reading no longer show a scrollbar; click into one to scroll it.

## 0.1.0-rc21 (2026-11-06)

Switch between PRs from the palette, and a fix for files that showed only some of their changes.

- **Fix: parts of a file went missing.** A hunk with a phrase like "auto-generated" or "DO NOT EDIT" anywhere in it was taken for generated code and hidden, so a file could show only some of its changes (+1 −0 where GitHub had +33 −22). Only a generator's comment in a file's first lines counts now, and it hides the whole file.
- **Switch PRs from the palette:** ⌘K lists the other reviews open in this Bobby first, and searches the ones you've opened and GitHub's lists. Paste a PR link, or type `#123`, to open any other; ⌘↵ opens it in a new tab.

## 0.1.0-rc20 (2026-11-05)

The last check before 0.1.0: GitHub failures say what to do, `bobby doctor` shows what's set up, and in Diff the arrows follow the dependency graph, with Shift + arrows for your history. Writing a draft no longer moves things around, and selecting lines scrolls when you reach the edge.

- **GitHub failures say what to do:** a private repo you can't see, an organization's single sign-on, an expired sign-in or a typo'd PR now get one sentence naming the account in use and the command that fixes it.
- **`bobby doctor`:** what Bobby relies on and how each stands, with what to do about each problem, ready to paste into a bug report.
- **In Diff, the arrows follow the graph again:** ← and → move along the dependencies between files, and Shift + ← / → go back and forth through where you've been. A key you'd bound to the old Shift + arrow actions needs binding again.
- **Writing a draft no longer moves things around:** saving or deleting one kept sending a long file back to its top, typing near the canvas's edge left the canvas off by a little until you reloaded, with zoom missing the point under the pointer, and a redraw put the caret at the start of what you were writing. A new comment box now opens fully in view, right under its line, with its file growing to fit it and nothing else moving unless it has to.
- **Select lines beyond what you can see:** drag along the line numbers to the edge of the code and the lines scroll under the pointer, faster the further past the edge you go. A drag down the old side of a split view also no longer stops at lines only the new side has.

## 0.1.0-rc19 (2026-11-03)

Review just some of a PR's commits, picked from the breadcrumbs. Motion: Off now stops everything that moves, and local reviews of a branch with a slash in its name open again.

- **Motion: Off now stops everything that moves:** scrolls Bobby makes for you, as when moving between files in Diff, kept gliding. It also holds from the first paint and on the home page, and is in the command palette.
- **Local reviews of a branch with a slash in its name open again:** `srijan/some-feature`, or anything deeper, ended in "No review … is open".
- **Choose which of a PR's commits to review:** the bar under the top now shows the commits under review, as `4a16...c2dd`. Click it to pick one commit, or a range, from the PR's list.

## 0.1.0-rc18 (2026-11-02)

Rust, C and C++ join the inspector: types on hover, jumps across files and every use of a name, through rust-analyzer and clangd, started locked down so a PR's code never runs.

- **Rust, C and C++ language servers:** the inspector now answers for them through rust-analyzer and clangd, which you install (`bobby lsp` says how): types on hover, jumps across files, and every use of a name.
  - Bobby starts both locked down for a PR: a PR's build scripts, proc macros and compile flags are never run or trusted. Some names are out of reach because of it: what a build script generates, a crate you haven't downloaded, a header the build generates.
- C and C++ files are read through their syntax trees, as other languages are, so a review knows their functions and the uses of them, and the inspector can answer through `#include`s without a language server.
## 0.1.0-rc17 (2026-11-02)

Stacked PRs: each PR in a stack stays its own review, and now knows the layers around it.

- **Stacked PRs (preview):** each PR in a stack is still its own review, and now knows its neighbours.
  - The where-bar shows its place, **‹ Stack 2/3 ›**, with the PRs below and above a click away, and a list of every layer: its state, your progress in its review, its verdict, unresolved threads and checks, whether it needs a restack, and which PR merges next.
  - Bobby takes the stack from GitHub's own stacked PRs, follows it through branches when there's none, or lets you define one in Bobby for PRs that belong together.
  - In a stack you define, each PR is compared with the head of the PR below it, though on GitHub it still targets `main`: you review only its own layer. **Retarget on GitHub…** sets each PR's base to the branch below it, after asking.
  - Each page says what the rest of the stack does with its code: unchanged code a PR below wrote (**From #101**, still under review there), and where PRs above change this one's changes further or use what it adds.
  - Claude's tree, Review with Claude, Ask and the Map know the stack: they say what comes from a PR below, and name the PR above that finishes something rather than report it missing.
  - A restack that leaves the PR's own changes as they were is told apart from new work: **Restacked · same changes**, and refreshing keeps every mark.
- Long text in a notification (a URL in an error, a long file name) stays inside it: it wraps and stops after a few lines, with the rest in its tooltip.

## 0.1.0-rc16 (2026-10-31)

Security and performance ahead of a public release: another site can't drive Bobby, Claude's runs keep your own setup out and have a spending ceiling, reviews reopen in under a second, and closed ones free their memory.

- **Security:** another website can no longer make Bobby open a PR (clone its repo, hand it to Claude) by pointing at a review's address. A PR you've never opened in Bobby, reached from outside it, asks before it opens.
- **Security:** the Claude run that organises a review into its tree no longer loads your own Claude Code setup: your MCP servers, claude.ai connectors, settings and permissions stay out of it, as they already did for Review with Claude, Ask and Map.
- **Security:** no other site can show Bobby inside a frame, where it could dress a click on Approve up as something else.
- **Security:** Bobby's pages carry a Content-Security-Policy: only Bobby's own scripts run, and the page talks only to Bobby.
- **Security:** a symlink in a PR that points outside the repository (say, at `~/.aws/credentials`) is removed from the copies of its code that Claude and the language servers read.
- **Security:** with your connected tools on, "Read" no longer lets through tools that reach any address (`fetch_url`, `http_request`, `browse`), and Claude can't read where secrets usually live (`~/.ssh`, `~/.aws`, `.env` files…) whatever your own permission rules allow.
- **Security:** `bobby update` and the install script refuse a download they can't check against the release's SHA256SUMS, rather than install it unchecked.
- **Security:** `~/.bobby`, which holds clones of private repos and your drafts, is readable only by you.
- **Security:** releases come with signed build provenance (`gh attestation verify <archive> --repo angrybayblade/bobby`), and the release workflow's actions are pinned to commits, with only the release job allowed to write.
- A review Bobby closes (no page open on it for 15 minutes) no longer stays in memory, and ending Bobby with ctrl-c stops every review's language servers. The copies of a PR's code they read are cleared once their review is closed, rather than kept while Bobby runs.
- A tab you've left in the background stops checking in with Bobby (unless Claude is at work or you've left words unsent in a comment box), so Bobby closes the review after 15 minutes and frees its language servers, often a GB each. Back on the tab, it reopens by itself. A tab opened before this update needs one reload.
- The first open of a repo clones only the PR's base branch, not every branch: a quarter less on disk for a busy repo, and a little faster.
- Building a review reads the files it follows imports into through one running git, not one git each: about 4 s instead of 5.6 s on a 30-file PR.
- Reopening a review whose PR hasn't moved on no longer waits for GitHub's comments: it opens with last time's in under a second (was about 3), and the current ones replace them as they arrive.
- Claude's runs have a spending ceiling each, well above what one usually costs ($5 for a review or a map, $2 for a question, $3 for the change tree), and at most three run at once across your reviews; the rest wait their turn.

## 0.1.0-rc15 (2026-10-30)

- The views run Conversation, Map, Lens, Outline, Flow, Diff, and each has a key, `ctrl`+`1` to `ctrl`+`6` in that order. `ctrl`+`,` and `ctrl`+`.` move a view left or right. Keys can now use ctrl, when you rebind them too.
- The top bar's Tests, Generated, Unchanged (was Untouched), Notes and Review with Claude are icons now, with tooltips that say what each does, its state and its key. A switch that's off is struck through. Claude's button turns back into a pill while it reviews or has findings. The comments pill comes first, and new keys match the icons: `T` tests, `G` generated, `U` unchanged, `C` all comments, `Q` Review with Claude.
- **Map**, a new view: how the PR changes what the system does, drawn by Claude before and after: it scopes the change and what it affects, then draws it in layers it defines for the PR, from an overview in plain words down to the code. See it **Before** and **After**, inline on a slider or split side by side.
- **Open reviews from your agent.** `bobby mcp` is an MCP server for Claude Code (or any MCP client): `claude mcp add --scope user bobby -- bobby mcp`, then ask it to open a PR, or your branch, with Bobby. It opens in the Bobby already running, or one it starts in the background.
- **`bobby start`** runs Bobby in the background (if it isn't running), for agents and scripts: `bobby <pr>` then hands its review to it and returns at once. **`bobby stop`** stops it.
- **A skill for agents**, `skills/bobby/SKILL.md`: how to open PRs and branches in Bobby, with the tool or the CLI, and what to do when it can't.
- `bobby <pr> --ssh` passes `--ssh` on to the Bobby already running.
- `bobby update` finds releases tagged with a leading `v`, like 0.1.0-rc14, which it used to say didn't exist.

## 0.1.0-rc14 (2026-10-29)

GitHub, more fully: submitting into a review you started on github.com, comments on whole files, suggested changes, reactions, viewed files in step with GitHub, and the changes since your last review. Clones over HTTPS with gh's sign-in, and a log for bug reports.

- **Submitting works with a review you started on github.com.** GitHub allows one unsubmitted review per person, so Bobby's submit used to fail when you had one. Its comments now show on their lines, tagged **pending**, and submitting from Bobby adds your drafts to it and submits it, starting from its summary.
- **Comments on whole files.** A draft on a line the diff doesn't show (in a file the PR changes) posts as a comment on that file, starting with a link to its lines, instead of going into the summary. GitHub's comments on whole files show at the top of their file.
- **Suggest a change.** On new lines, **± Suggest change** in the comment box puts the selected lines in a GitHub suggestion, to edit; GitHub offers the author a button to commit it. Suggestions show as the lines as they are and as suggested, inline and in the Conversation view.
- **Reactions.** React to comments, reviews and the description, or take your reaction back, as on GitHub.
- **Viewed files follow GitHub's Viewed boxes**, both ways: files ticked on GitHub open as viewed, and a file you finish (or unmark) in Bobby ticks (or clears) its box there.
- **Since your last review.** Back on a PR you've reviewed, with new commits, the top bar offers **Since your review · N commits**: a review of just what they changed.
- The home page labels approved PRs, and a long title no longer clips the tags after it.
- A file moved and largely rewritten shows as one moved file, not a deletion and an addition.
- **Claude answered** notices, in the bottom-right corner, when an answer arrives while it isn't on screen.
- In Outline, the wheel scrolls the page over a step's code too.
- **Clones go over HTTPS with gh's sign-in**, not through your SSH setup: several SSH identities or agents no longer get in the way. If HTTPS fails, Bobby asks before trying SSH (or `--ssh` allows it; **always** remembers it).
- **Your clone is found when its remote uses an SSH host alias** (`git@github-work:owner/repo`), as long as `~/.ssh/config` points the alias at github.com.
- **A log for bug reports.** Everything Bobby says, failed git and gh commands with their output, API errors and the page's errors go to `~/.bobby/logs/bobby.log` too, with times and levels and tokens blanked out; `bobby logs` shows its end and where it is.
- No focus outlines on buttons; the selection's buttons appear when you release the mouse, not while you drag.

## 0.1.0-rc13 (2026-10-25)

Claude as a reviewing partner: a review you steer, questions about any lines, references that open the code, and your own tools if you let it. `bobby update`, and Bun 1.4.4's security fixes.

- **Claude's review (preview).** **✦ Review with Claude** asks Claude Code to review the PR, about what you tell it to focus on (or anything): it reads the diff and checks the code around it (callers, definitions, tests) in a read-only copy of the head commit, and the pill shows it's at work, then how many findings it has. Go through its findings one at a time, worst first, each with the code it's about: **Add to review** (`a`) makes one your draft, as it is or edited first (`e`); **Dismiss** (`d`) drops it. They also sit on their lines in the diff as suggestions. Nothing is posted unless you add it and submit.
- **Ask Claude about code (preview).** Select some lines and press **✦** (or `q`): ask what they do, what could break, whether they're tested, or anything. Claude checks the code around them and answers on those lines as it writes; ask follow-ups, start a comment from the answer, or keep it as a private note.
- **Claude sees what you see.** Bobby gives Claude its own read-only tools: each file's diff, files before and after the PR, definitions and uses from the language servers, the review threads and git history. A review now reads the PR file by file and reports each finding once it's checked.
- **Claude cites code you can open.** Every reference in an answer, a finding or a summary is checked against the commit and becomes a link; a click opens that code in the viewer, the cited lines marked and the PR's changes highlighted, with **Show in diff**. Posted, they're GitHub links.
- **Claude can use your own tools.** Turn on your MCP servers and claude.ai connectors (Linear, Notion, Slack, Datadog…) for Claude, for every PR with `--agent-tools linear,notion` or for one PR in the Review with Claude dialog: each **Read** (only its tools that read) or **All**. Off unless you choose; your hooks, skills and commands stay off either way.
- **`bobby update`** installs the newest release in place of the one you ran (or `bobby update <version>`, to go back), checked against the release's `SHA256SUMS`. The new-version notice says so instead of giving the install script. From rc12 or earlier, update to this one with the install script once; `bobby update` works from here on.
- Three ways to look at a file in Diff, besides panning and zooming: **`d` fit** (the file you're on, as wide as it goes with its top at the top, as a double-click in the file tree; `d` again goes back), **`f` focus**, and **`g` details** (what was "full screen"). The inline / split switch moves from `d` to `l`.
- Delete a draft from **Submit review**: each draft in its list ends in a delete button, with Undo.
- `bobby <something that isn't a PR>` (a typo, or a command this version doesn't have) says so and stops, instead of starting Bobby and offering to set up GitHub's CLI.
- Built with Bun 1.4.4, for its security fixes: the bundled brotli decoder's out-of-bounds write (CVE-2026-111497), root certificates that still trusted compromised eMudhra intermediates, and HTTP/3 QPACK amplification. Running from source needs Bun 1.4.4 or later.

## 0.1.0-rc12 (2026-10-23)

Fixes to rc11's home page and setup dialogs.

- The home page scrolls as one page again, with its header and search held at the top while the lists scroll under them (rc11 had boxed the page into a window-high scroller).
- The setup dialogs' buttons and boxes are one height, and GitHub's code sits with its button; Claude's sign-in reads as one paragraph, then the link and the box for its code.

## 0.1.0-rc11 (2026-10-23)

GitHub's CLI set up from the page, as Claude Code is: Bobby on a fresh machine needs only itself and git.

- **Set up GitHub's CLI from Bobby.** The first time Bobby runs without `gh` (installed and signed in), the page offers to install it (from GitHub's releases, into `~/.local/bin`) and sign you in: copy the one-time code, enter it on github.com, and Bobby notices. `bobby <pr-url>` without it opens the page to set it up, then the PR. Works on a remote machine too.
- The install script installs the newest pre-release: it picked rc9 over rc10, in GitHub's order, instead of by version.
- The Claude Code setup on the home page has its own buttons' sizes: Cancel no longer stretches across the dialog, and its title isn't shrunk to a section heading.

## 0.1.0-rc10 (2026-10-23)

GitHub's thread workflow in Bobby, Claude Code set up from the page, and Bobby on a cloud VM.

- **Resolve conversation** and **Unresolve conversation** under each GitHub thread, in the code and in the Conversation view, as on GitHub: resolved, a thread collapses for everyone.
- Reply to a GitHub thread where it sits in the code, not only in the Conversation view: **Reply…** under it, posted at once.
- **3 unresolved** in the top bar counts GitHub's open threads; click it, or press `N`, to go through them. A **Resolved threads** setting hides resolved ones, to see only what's still open.
- **Edit** and **Delete** your own comments already on GitHub, in the code and in the Conversation view.
- Click a thread's or a note's header to collapse it.
- A comment edited on GitHub shows its new text without a reload.
- **Set up Claude Code from Bobby.** The first time Bobby runs without it, the page offers to install it (Anthropic's installer) and sign you in: open the sign-in link Bobby gets from `claude auth login`, sign in, and paste the code back. Works on a remote machine too. Reviews opened without it then ask Claude for their tree.
- Run Bobby on a cloud VM: `--host 0.0.0.0` to listen beyond this machine, and `--allow-host <name>` for the names its page may be opened at (`$BOBBY_HOST`, `$BOBBY_ALLOW_HOSTS`). `localhost` at any port works, so an SSH tunnel needs neither. Bobby warns when it's reachable from elsewhere.

## 0.1.0-rc9 (2026-10-23)

No change to Bobby itself; its site, bobby.viraj.computer, now works on phones.

- On a phone held upright, the walkthrough's mock is drawn twice as big and follows what each step is about; held sideways, the captions sit beside it. Touch screens get ↑ ↓ buttons in place of the `j` / `k` keys.

## 0.1.0-rc8 (2026-10-22)

A Conversation view of the PR, as on GitHub, and links that take you back to the same place.

- A **Conversation** view, first in the switcher: the PR's description, comments, reviews with their threads, and pushes in time order, then its reviewers, CI checks and whether it can merge, as on GitHub. Reply to a thread or comment on the PR from it. PRs only.
- Threads resolved on GitHub are tagged and start collapsed in every view; outdated threads, whose line the diff no longer has, are counted above their file's code and open in the Conversation view.
- The address bar follows you: `…/diff/<file>#L42`, `…/flow/<file>#L42`, `…/conversation`. Reload, bookmark or share a link to land on the same view and step; back and forward move between views.
- **⚙ Generated** gets its own switch, apart from **⚗ Tests**.
- Code cut from the middle of a block comment is highlighted as comment, not as code.
- Home page rows link to their review, so ⌘-click opens it in a new tab, even a PR you haven't opened yet. Right-click a row (or ⇧F10) to open it, open it in a new tab, open it on GitHub (`o`), or copy its link.
- `bobby` in a repo with nothing to review (on main, say) opens the home page instead of exiting.
- Spacing fixes: Lens's edge labels wrap inside the gap between cards instead of running over them, and its edges draw again; the uses window's filters, the submit dialog's drafts (one line each, with an ellipsis), the welcome-back choices and a note's header no longer crowd or break; a Conversation thread's line numbers stay in their column.

## 0.1.0-rc7 (2026-10-16)

A home page to pick PRs from, and one Bobby for all your reviews.

- A home page: paste a PR, or pick one from Recents (with your progress), Review requested, My PRs and All, filtered by repo, author and title. `bobby` outside a repo, or `bobby home`, opens it.
- One Bobby holds every review you open, each at its own address; `bobby <PR>` while one is running opens it there. Reviews no page has looked at for 15 minutes are closed to free memory.
- Review one commit of a PR, or a range of commits: `bobby <pr-url>/changes/<sha>` (or `<from>..<to>`), as GitHub's commit view.
- A third style, **Silverpoint**: graphite and silver neutrals on a toned ground, one muted steel accent, in dark and light (Settings › Style).
- A new logo: Bobby, the curious puppy.
- The loading screen matches the app; focus rings are a quieter steel blue; double-click a file in the tree to zoom right into it.
- Upgrading from an rc: the home page's Recents starts with the PRs you'd already reviewed (from their saved progress), and a Bobby from an earlier rc still running on a review is detected rather than overwritten.

## 0.1.0-rc6 (2026-10-15)

- Bobby says when a newer version is out (at start and every 6 hours), with the command to update. Off in Settings or with `BOBBY_NO_UPDATE_CHECK=1`.
- The Diff view skips drawing off-screen files' code: smoother panning on large PRs.

## 0.1.0-rc5 (2026-10-15)

Bobby is now MIT-licensed. Comments show in place, as GitHub threads; an open review keeps up with the PR; and a long list of fixes from an audit before the stable release.

**Keeping current**
- New comments on the PR appear on their lines while you review.
- New commits on the PR, or new work on a local branch, are offered with a **Refresh** prompt, never swapped in; refreshing keeps your place and your marks on what didn't change.

**Comments in place**
- Threads sit under their line, like GitHub's, with avatars, Markdown and **Show more**; in a split diff, on the side they were made on. Private notes float beside their line.
- Collapse a thread, a file's comments or the whole PR's; markers say how many are above or below.
- The comment box opens where the comment will sit, with a Comment / Private note switch. **Cancel** discards; `esc` keeps it as an unfinished draft.
- A first review opens in the Diff view.

**Flow**
- The arrow keys move at every level; ← always retracts, to the parent and then out a level.

**Keyboard**
- `]` / `[` select the next or previous line and `}` / `{` grow the selection, so `c` and `m` can comment on a line you chose.
- Enter and space work on a button you've tabbed to; Tab stays inside an open dialog, and closing it gives focus back.
- A file's viewed box in the file tree can be reached by keyboard, and focus stays put when the chrome redraws.
- Diff's ← / → history survives a reload.
- Every hint and tooltip shows your own keys.

**Review**
- Undo after deleting a draft or a note.
- Binary files, pure renames, mode changes and empty files appear on the Low-signal page; a renamed file's header shows where it came from.
- GitHub comments on the old side of an unchanged line show, and count in "comments below".
- "More below" only where the file has more; the Low-signal page says when it cuts a long hunk short.
- `bobby clean [--repos]`, and a daily tidy of caches older than a month and old language-server versions.

**Reliability**
- Bobby's server only answers its own page: another website can no longer read your review or post as you.
- Your progress is written atomically, and a state file that can't be read is kept aside instead of being overwritten.
- A second `bobby` on the same review opens the one already running instead of saving over it.
- A draft whose line has left the diff goes into the review's summary instead of making GitHub refuse the whole review.
- Comment text survives re-renders and moving away; a failed save keeps the box open with its text, and says so.
- A failed load, save or status check says what happened instead of failing silently.
- Enter and space work on a button you've tabbed to; enter on **Approve** posts the review instead of closing the dialog, and it can't be posted twice.
- A local review keeps uncommitted changes when `git stash create` refuses (intent-to-add files, a merge in progress).
- A fresh machine with Go installed no longer crashes on start.
- highlight.js ships with Bobby instead of loading from a CDN.
- A retargeted PR is rebuilt (the cache key includes the base branch); a cached PR fetches its commits if the clone lacks them.
- `--no-llm` shows no Claude tree, even a cached one; `--refresh` asks the language servers afresh.
- A language server that keeps timing out is dropped for imports instead of leaving names loading for hours; Check again answers at once.
- Claude gives up after 15 minutes; a review GitHub took is counted as posted even if its reply was lost.
- File names git quotes (or ends with a tab) are read right; GitHub Enterprise URLs and a missing `gh` say so instead of crashing; CLI failures are one line.
- Windows: line endings no longer read as changes in a local review, and monorepo workspaces link without Developer Mode.
- The inspector's window no longer gets stuck after a focus change, and the focus nudges keep working after switching trees.

**Faster**
- Toggling Tests or Untouched builds the views once (about twice as fast); switching views renders once; resizes are handled once a frame.
- Word marks can't freeze the page on big reformatted hunks; Flow no longer leaks a canvas per visit.
- The status poll redraws only when something changed. Finding uses without a language server is remembered and doesn't stall the server.
- Reading a language server's large answers, resolving Go, Java and Python imports, and caches of files read are all bounded or indexed.

**For tools reading the graph**
- `generator.version` is Bobby's version; the extraction's own is `generator.extraction`.
- The schema describes `definitions` and comment ranges (`startLine`, `startSide`); names with no text are no longer emitted.

**Project**
- MIT license, with notices for what the binaries carry (Bun, tree-sitter, highlight.js).
- Tests (diff parsing, key bindings, an extracted graph validated against the schema) and CI on every push, with a binary smoke test on macOS, Linux and Windows.
- [What leaves your machine](docs/privacy.md): what Bobby sends to Claude, GitHub and others.

## 0.1.0-rc4 (2026-10-14)

Inspect a name (⌘-click) and list where it's used (⌘⇧-click), with language servers for TypeScript, JavaScript, Python and Go; rebindable keys; back and forth through files in the Diff view.

## 0.1.0-rc3 (2026-10-13)

Dependencies are traced through the syntax tree and imports instead of text search: fewer, right links, and minutes faster on a large repo. Comments on a range of lines, a command palette, a first-run tour, and a Diff canvas that zooms like a map.

## 0.1.0-rc2 (2026-10-12)

Every view shares the Diff view's look, keys and file viewer. Flow is rebuilt as one tree that starts from the changes. Tests, generated files and untouched code are hidden by default.

## 0.1.0-rc1 (2026-10-11)

A GitHub-style Diff view with split diffs and a focus mode, and a one-command install.

## 0.1.0-rc0 (2026-10-10)

The first release candidate.
