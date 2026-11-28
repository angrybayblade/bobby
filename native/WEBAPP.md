# Bobby web UI: porting inventory

What the web UI (`public/`) does, as a spec for the native client. The native app is a client of the same local HTTP server (`src/server.ts`), so section 1 is the contract and the rest is behaviour to rebuild. File references are relative to the repo root (`public/app/…` for client code, `src/…` for the server) as `file:line`. Read from the worktree at the commit current on 2026-11-26.

The LLM features (`agent.js`, `agent-walk.js`, `ask.js`, `claude-setup.js`, `views/map.js`, `views/maplayout.js`, and the routes `/api/claude*`, `/api/agent*`, `/api/map*`, `/api/ask*`, `/api/asks`) are in §9, added after the rest; earlier sections still call them out of scope where other code branches on them. `/mcp/*` is the server's own, for Claude's runs: no client uses it.

Things that differ from what the brief assumed:
- `views/layered.js` is **not a view**: it is the graph-layout function the Diff view uses (§4.6). The registered views are, in switcher order, `conversation, map, lens, outline, flow, diff` (`views/index.js:9`); `map` is the LLM view.
- The comment composer, line selection and draft save/delete live in `code.js`, not `comments.js`; the submit and notes dialogs live in `chrome.js`. They are described in §5.10, §6 and §3.7.
- "Viewed" is not separate state: a file is viewed when every page in it has the `reviewed` mark (§2.6, §5.12).
- Syntax highlighting and word-level diff are computed in the client (highlight.js 11.9.0 and a token LCS); the server sends raw lines only.

Contents: 1 API reference · 2 Data model · 3 Screens and shell · 4 Views · 5 Shared code page · 6 Comments · 7 Keyboard shortcuts · 8 Other features · 9 Claude

## 1. API reference

Source: `src/server.ts` (line numbers below are in it unless another file is named). LLM routes (`/api/claude*`, `/api/agent*`, `/api/map*`, `/api/ask*`, `/api/asks`, `/mcp/*`) exist and are out of scope.

### 1.0 Conventions

- **Two scopes.** *Global* routes live at `/api/…`. *Review* routes live at `/r/<a>/<b>/<c>/api/…`, where the three segments are the review id: `owner/repo/number`, `owner/repo/number@<sha7>`, `owner/repo/number@<from7>..<sha7>` (one commit / a range), or `local/<repo>/<encodeURIComponent(branch)>` (review.ts:50-61; server.ts:224-246). Each segment is URI-decoded by the server; a branch stays encoded inside the id. In the web client `api("/api/x")` (core.js:56-64) prefixes the review base to everything except `/api/avatar`; code that calls `fetch("/api/…")` directly is hitting a global route.
- **Guard** (server.ts:161-170), applies to a native client too:
  - `Host` must be loopback (`127.0.0.1`, `localhost`, `[::1]`, any port) or allow-listed → else `403` text.
  - Non-GET/HEAD: if an `Origin` header is sent it must equal the Host (or an allowed name) → else `403`. A native client should send no `Origin`, or `http://<host:port>`.
  - Every `POST` must have `content-type: application/json` (even with an empty body: send `{}`) → else `415` `Bobby only takes JSON.`. `DELETE` needs no body.
- **Errors.** JSON `{ error: string }` or `{ ok: false, error: string }` with a 4xx/5xx status; anything thrown → `500 { ok: false, error }`. Client rule (core.js:62): a non-2xx answer **without** an `ok` field rejects with `error`; one **with** `ok` is returned for the caller to read. Unknown route → `404 { error: "not found" }`.
- Non-loopback clients get gzip + `ETag`/`304` on GET JSON (server.ts:334-354); loopback gets plain bodies.
- Every review-API request marks the review "seen" (`s.seenAt`); a review nobody has asked about for 3 minutes stops being watched and may be unloaded (watch.ts:37). The status poll is what keeps it alive.

### 1.1 Global routes

| route | request | response | used |
|---|---|---|---|
| `GET /` | — | home page HTML (302 → `/welcome?next=…` while onboarding is needed) | — |
| `GET /api/home` (253) | — | `{ settings: object; me: {login, avatar} \| null; release: Release \| null; version: string; recents: (Recent & { open: boolean; loading: boolean })[]; waiting?: string }` | home load; command palette (other PRs) |
| `GET /api/home/prs` (257) | query `repo?`, `author?`, `q?`, flags `stale`, `fresh` | `PrLists & { stale?: true; at?: number }` | home lists; palette. `?stale` answers the last unfiltered lists from disk at once (and starts a fresh read); `?fresh` bypasses the 60 s cache |
| `POST /api/open` (264) | `{ arg?: string; repo?: string; cwd?: string; base?: string; refresh?: boolean; noLlm?: boolean; noLsp?: boolean; ssh?: boolean; sshAlways?: boolean }` | `200 { id }` (review is building; go to `/r/<id>`) · `400 { error, setup?: "gh", ask?: "ssh" }` | open a PR by URL/number, a commit/range (`<pr url>/changes/<sha>` or `/changes/<from>..<sha>`), a stack neighbour, "since your review"; with no `arg` and a `repo`: a local branch |
| `POST /api/onboarding/done` (284) | `{}` | `{ ok: true }` | welcome page finish/skip |
| `GET /api/gh` (413) | — | `GhStatus & { ask: boolean }` | gh setup card; polled while installing / signing in |
| `POST /api/gh/install` · `/login` · `/cancel` · `/dismiss` (416-423) | `{}`; dismiss: `{ never?: boolean }` | `{ ok: true, ...status }` · `400 { ok: false, error, ...status }` | gh setup buttons |
| `GET /api/avatar?u=<login or GitHub avatar URL>` (251, 104) | — | image bytes, `cache-control: max-age=604800`; `400` not a GitHub avatar; `404` none | every avatar `<img>` |
| `POST /api/log` (290) | `{ level: "error" \| "warn"; message; detail?; where? }` | `{ ok: true }` | client error reporting (report.js); rate-limited to 30/min |

```ts
interface Release { version: string; tag: string; url: string; how?: string }      // updates.ts:10; how = the update command
interface Recent {                                                                 // recents.ts:9
  id: string; kind: "pr" | "commit" | "local"; owner: string; repo: string; number: number;
  title: string; author?: string; url?: string; commit?: { sha; from?; subject }; branch?: string; baseRef?: string;
  arg?: string; repoDir?: string; openedAt: string;
  progress?: { done: number; total: number }; drafts?: number; approved?: boolean }
interface ListedPr { owner; repo; number; title; author; url; updatedAt: string; draft: boolean; comments: number; approved: boolean }
interface PrLists { review: ListedPr[]; mine: ListedPr[]; all: ListedPr[]; error?: string }   // ≤ 50 each, updated-desc; gh failure → empty lists + error
interface GhStatus { installed: boolean; version?: string; loggedIn: boolean; login?: string;
  step: "idle" | "installing" | "login"; code?: string; url?: string; error?: string; log?: string; dismissed?: boolean }
```

`/api/open` details: `setup: "gh"` = the arg is a PR but `gh` isn't installed/signed in; the server remembers it (`waiting` in `/api/home`) and the same `arg` re-posted after setup reuses the original options. `ask: "ssh"` = HTTPS clone failed; re-post with `ssh: true` (once) or `sshAlways: true` (also saves `settings.cloneSsh = "always"`). The answer comes before the build finishes: poll the review's `/api/graph`.

### 1.2 Review lifecycle (under `/r/<id>/`)

| route | request | response |
|---|---|---|
| `GET /r/<id>[/<view>/<path>…]` | — | the review page HTML (anything not under `/api/`) |
| `POST /api/open` (228-246) | `{}` | `{ id }` if open/building/now opening; `404 { error }` if the id is neither in recents nor a parsable PR id; `400 { error }` if opening failed. Only POST opens (a GET never clones) |
| any review route while **building** (242) | — | `202 { loading: true, title, steps: string[], elapsed: number /*ms*/, settings }`; build failed → `500 { loading: false, title, steps, elapsed, settings, error }` |
| any review route when **not open** (245) | — | `404 { closed: true, known: boolean /* in recents */, settings, error: "No review <id> is open. Open it from the home page, or with bobby <PR URL>." }` |

### 1.3 Review: read

| route | response | when |
|---|---|---|
| `GET /api/graph[?tree=static]` (439) | `ReviewGraph` (§2.1); Claude's tree when ready unless `tree=static`. Header `x-bobby-definitions: servers` when `definitions` already hold the language servers' answers | boot (poll every 1 s while 202); after "switch tree"; after refresh |
| `GET /api/session` (447) | `{ state: ReviewState; settings; llm; llmError?; servers: ServerInfo[]; me; caps: { files: boolean; inspect: boolean } }` (§2.3) | boot, once |
| `GET /api/status` (449) | `{ agent: {...}; asking: number; llm: "pending"\|"done"\|"failed"\|"off"; llmError?: string; claudeReady: boolean; servers: ServerInfo[]; discussionAt: number; release: Release \| null; update: Update \| null }` | poll loop (§3.9): 10 s idle · 3 s while llm/servers busy · 60 s hidden |
| `GET /api/discussion` (450) | `{ comments: GDiscussion[]; outdated: GOutdated[] }` | when `status.discussionAt` changes |
| `GET /api/definitions` (799) | `Record<path, Definition[]>` | when a server reaches `done`; once after boot if needed |
| `GET /api/file?path=<p>[&side=base]` (853) | `{ lines: string[] }` (whole file at `headSha`, or `baseSha` with `side=base`); `404 { error: "no local clone" }` | context expansion, inspector, references (cached per path client-side); only when `caps.files` |
| `GET /api/inspect?path=&line=&col=` (823) | `{ name?: string; to?: { path, line, end? }; ext?: string; hover?: string /*markdown*/; via: "lsp"\|"syntax"\|"none"; pending: boolean; server?: ServerInfo; changed?: true }`; `400 { error: "a repo-relative path, a line and a column" }` | ⌘/Ctrl-click a name. `line` 1-based, `col` 0-based UTF-16, head side. `pending` = its language server is still loading; `changed` = local review whose working file has changed since the snapshot |
| `GET /api/references?path=&line=&col=` (803) | `{ name?: string; refs: { path, line, col, text /*≤400 chars*/, scope /*"outer › inner"*/ }[] /* ≤ 500 */; total: number; via; pending; server?; changed? }` | ⌘/Ctrl+Shift-click |
| `GET /api/conversation[?fresh]` (451) | `Conversation` (below); `404 { error }` local review; `502 { error }` GitHub failed. Cached 15 s server-side | Conversation view |
| `GET /api/commits` (570) | `{ commits: PrCommit[] }` oldest first (`[]` for local / no clone); `502 { error }` | commits picker |
| `GET /api/since` (583) | `{ ok: true; since: { sha: string; at: string; commits: number; arg: string } \| null }`; `400 { ok: false, error }` | once after boot (main.js:342). `null` for local / commit reviews, when you never reviewed, when head hasn't moved, or your reviewed commit is no longer an ancestor. `arg` = `<pr.url>/changes/<sha>..<headSha>` |
| `GET /api/stack[?fresh]` (463) | `{ stack: (Stack & { layers: (Layer & { progress: {done,total} \| null; drafts: number })[] }) \| null }`; `404` local; `502 { error }`. Cached 60 s | stack crumb (stack.js) |
| `GET /api/stack/context` (507) | `StackContext` \| `{ pending: true }` (not ready within 8 s: ask again) \| `502 { error }` | stack notes on code |
| `GET /api/viewed` (605) | `{ ok: true; files: Record<path, "VIEWED" \| "UNVIEWED" \| "DISMISSED"> }`; `400 { ok: false, error }` for local / commit reviews or gh failure | once on load (viewed.js) |

```ts
type ServerState = "consent" | "missing" | "installing" | "pending" | "done" | "failed" | "off";     // servers.ts:22
interface ServerInfo { id: string; title: string; state: ServerState; error?: string; hint?: string; command?: string;
  offer?: { size: string; from: string }; placed?: number; names?: number }
interface Update { headSha: string; detail: string; refresh: boolean; same?: boolean; rebuilding?: true }   // watch.ts:10
//   detail: "new commits" | "now based on <branch>" | "restacked" | "stack changed" | "changed files" | "you switched to <b>: run bobby again to review it"
interface PrCommit { sha: string; parent: string; subject: string; author: string; at: string; merge: boolean }   // git.ts:207
interface Layer { number; title; url; author; state: "OPEN"|"CLOSED"|"MERGED"; draft: boolean; head: string; base: string; headSha: string;
  decision: "APPROVED"|"CHANGES_REQUESTED"|"REVIEW_REQUIRED"|null; unresolved: number; checks: "SUCCESS"|"FAILURE"|"PENDING"|null; restack?: boolean }
interface Stack { source: "github" | "yours" | "branches"; trunk: string; layers: Layer[] /* bottom first */; at: number /* this PR's index */ }
interface StackContext { below: Record<contextNodeId, { layer: number; lines: number[] }>;
  above: Record<changeNodeId, { layer: number; kind: "changes"|"uses"; path: string; line: number; text: string; name?: string }[]> }
// conversation.ts:9-41
interface Person { login: string; avatar?: string }
interface Reactable { node?: string; reactions?: Reaction[] }
interface Conversation extends Reactable {            // node/reactions are the PR description's
  author: Person; body: string; html: string; createdAt: string; url: string; base: string; head: string;
  state: "OPEN"|"CLOSED"|"MERGED"; draft: boolean; mergeable: "MERGEABLE"|"CONFLICTING"|"UNKNOWN";
  decision: "APPROVED"|"CHANGES_REQUESTED"|"REVIEW_REQUIRED"|null;
  timeline: TimelineItem[]; threads: Thread[];
  verdicts: { author: Person; state: string }[]; requested: Person[]; checks: Check[]; fetchedAt: number }
type TimelineItem =
  | ({ kind: "comment"; id; author: Person; body; html; createdAt; url } & Reactable)
  | ({ kind: "review"; id; author: Person; state: "APPROVED"|"CHANGES_REQUESTED"|"COMMENTED"|"DISMISSED"|"PENDING"; body; html; createdAt; url } & Reactable)
  | { kind: "commit"; sha; subject; author: Person; createdAt; url };
interface Thread { id: string; path: string; line: number | null; startLine: number | null; side: "LEFT"|"RIGHT"; resolved: boolean; outdated: boolean;
  reviewId: string | null; hunk: string; comments: (Reactable & { id; author: Person; body; html; createdAt; url })[] }
interface Check { name: string; workflow?: string; status: "queued"|"running"|"success"|"failure"|"neutral"|"skipped"|"cancelled"; url?; description?; startedAt?; completedAt? }
```

### 1.4 Review: write (local state; all persist to the state file)

| route | body | response | when |
|---|---|---|---|
| `POST /api/mark` (860) | `{ keys: string[]; mark: "reviewed" \| "flagged" \| null }` | `{ ok: true }` | mark/unmark/flag a page; mark a file viewed |
| `POST /api/position` (866) | `{ nodeId: string; level?: number }` | `{ ok: true }` (also sets `lastSeenAt`) | 500 ms after focus/level changes |
| `POST /api/note` (874) | `{ note: string }` (`""` clears) | `{ ok: true }` | park a thought |
| `POST /api/comment` (879) | `Omit<Comment, "id">`: `{ path, line, side, body, inDiff, startLine?, startSide?, wip?, kind? }` — stored verbatim, **no validation** | the `Comment` with a new 8-char `id` | save a draft / wip draft / undo delete |
| `DELETE /api/comment/<id>` (885) | — | `{ ok: true }` | delete a draft; replace an edited one (delete + post) |
| `POST /api/notes` (893) | `{ body; path?; line?; side?; startLine?; startSide? }` (`side` kept only with `line`; `startLine/startSide` only with both) | `PrivateNote` (`id`, `createdAt` added) | add a private note |
| `DELETE /api/notes/<id>` (900) | — | `{ ok: true }` | delete a note |
| `POST /api/settings` (847) | a patch object | the merged settings object | every settings change (global file, though the route is review-scoped) |
| `POST /api/progress` (669) | `{ done: number; total: number }` (integers) | `{ ok: true }` | 2 s after load; 1.5 s after marks/comments change. Feeds home recents (`progress`, and `drafts` counted server-side) |
| `POST /api/refresh` (675) | `{}` | `{ ok: true; headSha }` · `400 { ok: false, error: "nothing new to refresh to" }` · `409 { ok: false, error: "already refreshing" }` · `500 { ok: false, error }` | "Refresh" pill/toast; blocks until rebuilt, then re-GET the graph |
| `POST /api/servers/install` · `/check` · `/decline` (684) | `{ id: string; never?: boolean }` | `{ servers: ServerInfo[] }`; `404 { error }` unknown server/action. `check` waits up to 2 s | language-server card |

There is no route to edit a draft in place (delete + post) and none to edit a private note.

### 1.5 Review: write to GitHub (immediately, via `gh`)

All answer `400 { ok: false, error }` for a local review and on `gh` failure unless noted.

| route | body | response | when |
|---|---|---|---|
| `POST /api/submit` (907) | `{ event: "COMMENT" \| "APPROVE" \| "REQUEST_CHANGES"; body?: string }` | `200 { ok: true; url; discussion?: GDiscussion[]; outdated?: GOutdated[]; pending?: PendingReview \| null }` · `400 { ok: false; error; comments: Comment[] /* drafts still local */; discussion?; outdated?; pending? }` | submit dialog. Posts every draft with `!wip && kind !== "note"`; posted drafts are removed from state server-side (also on partial failure) |
| `POST /api/conversation/comment` (526) | `{ body: string }` | `{ ok: true; url }` | Conversation: comment on the PR (issue comment) |
| `POST /api/conversation/reply` (526) | `{ body: string; to: string /* numeric id of a review comment */ }` | `{ ok: true; url }`; re-reads the discussion | reply in a thread (inline or in Conversation) |
| `POST /api/posted/edit` (547) | `{ kind: "review" \| "issue"; id: string /*numeric*/; body: string }` | `{ ok: true; comments: GDiscussion[]; outdated: GOutdated[] }`; `403 { ok: false, error: "GitHub won't let you edit it: only its author (or a repo admin) can" }` | edit a posted comment |
| `POST /api/posted/delete` (547) | `{ kind; id }` | same as edit (`…delete it…` on 403) | delete a posted comment |
| `POST /api/thread` (651) | `{ thread: string /* GraphQL thread node id */; resolved: boolean }` | `{ ok: true; comments; outdated }`; `403 { ok: false, error: "only the PR's author or someone with write access to <owner>/<repo> can resolve its threads" }` | resolve / unresolve |
| `POST /api/react` (634) | `{ subject: string /* GraphQL node id */; content: one of REACTION_KINDS; on: boolean }` | `{ ok: true; reactions: Reaction[] }` (that subject's reactions now) | toggle a reaction on a comment, review or the description |
| `POST /api/viewed` (605) | `{ path: string; viewed: boolean }` | `{ ok: true }` | mirror a file's viewed state to GitHub (whole-PR reviews only) |
| `POST /api/stack` (463) | `{ numbers: number[] }` bottom first; one or none removes the stack | same as `GET /api/stack`; `400 { error }` | define a stack (stored in `~/.bobby/stacks.json`, not on GitHub). Other open reviews in the repo may get `update.detail = "stack changed"` |
| `POST /api/stack/retarget` (493) | `{}` | `{ done: { number; to }[]; failed: { number; error }[] }`; `400 { error: "This PR isn't in a stack" }` | set each PR's base on GitHub to the branch below it |

**Submit rules** (907-936; submit.ts): a ready draft is posted **inline** iff `c.inDiff && lines.has(path:side:line) && (!c.startLine || lines.has(path:(startSide ?? side):startLine))`, where `lines` = for a whole-PR review every `RIGHT:<n>` of non-`-` lines and `LEFT:<o>` of non-`+` lines of the current hunks; for a one-commit/range review **only `RIGHT:<n>` of `+` lines**. Otherwise, if its path is one of the PR's changed files it becomes a **whole-file comment** with body `On [<old >L<a>–L<b>](<blob link>):\n\n<body>` (submit.ts:38-44); else it is appended to the review summary under `**Notes on code this PR doesn't touch**` as `` - `path:start-line`: body ``. If you have a pending review on GitHub, drafts are added to it and it is submitted (GraphQL path).

### 1.6 Polling summary

| what | route | interval |
|---|---|---|
| build progress | `GET /r/<id>/api/graph` | 1 s until 200 |
| review status | `GET /api/status` | 10 s · 3 s (llm pending or server pending/installing) · 60 s (hidden) · stop when hidden and idle · 10 s retry on failure |
| discussion | `GET /api/discussion` | on `discussionAt` change (server re-reads GitHub every 60 s; local branch checked every 10 s) |
| conversation | `GET /api/conversation` | on mount, every 30 s while the tab is visible, `?fresh` after each write (§4.2) |
| stack context | `GET /api/stack/context` | again every 3 s while `{ pending: true }`, at most 20 times (§8.3) |
| gh setup | `GET /api/gh` | §8.6: 1200 ms while installing, 2000 ms while signing in |
| home PR lists | `GET /api/home/prs` | on load with `?stale` (then again at once if the answer has `stale: true`), on filter change; see §3.1 |

## 2. Data model

Sources: `SPEC.md`, `src/graph.ts`, `src/types.ts`, `public/app/core.js`.

### 2.1 ReviewGraph (`GET …/api/graph`) — `src/graph.ts:18-123`

```ts
interface ReviewGraph {
  schema: "bobby.review-graph/v1";            // legacy "prfocus.review-graph/v1" is the same format
  generatedAt: string;                         // ISO
  generator: { name: string; version: string; extraction?: string; tree: "static" | "claude" };
  pr: {
    provider: "github" | "local";
    branch?: string; baseRef?: string;         // local only (branch); baseRef = what it is compared with
    owner: string; repo: string; number: number; url: string;   // local: number 0, url ""
    title: string; body: string; author: string;
    baseSha: string; headSha: string;          // local: headSha may be a tree id (uncommitted work)
    commit?: { sha: string; from?: string; subject: string };   // one commit, or range from..sha, of the PR
    onto?: number;                              // PR below it in a user-defined stack; diff is its own layer
  };
  intent: string;
  files: GFile[]; hunks: GHunk[]; nodes: GNode[]; cores: GCore[]; edges: GEdge[];
  walk: string[];                               // placement ids in review order, repeats left out
  lowSignal: string[];                          // hunk ids collapsed into the "@low" pseudo-page
  discussion?: GDiscussion[]; outdated?: GOutdated[]; pending?: PendingReview;
  definitions?: Record<string /*path*/, Definition[]>;
}
interface GFile  { path: string; oldPath: string; status: "added"|"deleted"|"modified"|"renamed"; binary: boolean; additions: number; deletions: number; lowSignal?: string }
interface GHunk  { id: string; file: string; header: string; context: string; oldStart: number; newStart: number; hash: string; lines: DiffLine[]; lowSignal?: string }
interface DiffLine { t: " " | "+" | "-"; o: number | null; n: number | null; s: string }   // o: old line no, n: new line no, s: text
type GNode =
  | { id: string /* chg:<file>#<symbol> */; kind: "change";  name: string; file: string; symbols: string[]; hunkIds: string[] }
  | { id: string /* ctx:<path>:<line>   */; kind: "context"; name: string; symbol: string; location: { path: string; line: number }; snippet: { start: number; lines: string[] } };
type Band = "upUnchanged" | "upChanged" | "core" | "downChanged" | "downUnchanged";
interface GPlacement { id: string /* p12 */; node: string; band: Band; title: string; why: string; risk?: "high"|"med"|"low"; repeatOf?: string }
interface GCore { id: string /* c3 */; title: string; summary: string; hook?: string; bands: Record<Band, GPlacement[]> }
interface GEdge { core: string; from: string; to: string; label?: string }   // placement ids; from is upstream of to; within one core
interface GDiscussion {
  id: string; path: string; line: number; side: "LEFT"|"RIGHT"; author: string; body: string; url: string; createdAt: string;
  replyTo?: string;                 // id of the first comment of its thread
  startLine?: number; startSide?: "LEFT"|"RIGHT";   // a range: its first line (line is its last)
  avatar?: string; html?: string;   // html: GitHub's rendering of body (must be sanitised again before display)
  resolved?: boolean; thread?: string /* GraphQL thread node id */; node?: string /* comment's GraphQL node id */;
  reactions?: Reaction[]; pending?: true /* in your unsubmitted GitHub review */; file?: true /* whole-file comment; line is 0 */;
}
interface Reaction { content: string; count: number; mine: boolean }
// REACTION_KINDS = THUMBS_UP, THUMBS_DOWN, LAUGH, HOORAY, CONFUSED, HEART, ROCKET, EYES   (graph.ts:62)
interface PendingReview { id: string; databaseId: string; body: string; comments: number }
interface GOutdated { id: string; path: string; author: string; url: string; createdAt: string; comments: number; resolved?: boolean; thread?: string }
interface Definition { line: number; col: number /* 0-based UTF-16 */; len: number; name: string; to?: { path: string; line: number; end?: number }; ext?: string; via?: "lsp" | "syntax" }
```

Facts the UI relies on:
- Context snippet = ±10 lines around `location.line` (`SNIPPET_RADIUS`, graph.ts:16): `snippet.start = max(1, line-10)`, up to 21 lines.
- `walk` = cores in order, bands in `BANDS` order, `repeatOf` placements left out (graph.ts:189). A repeat is drawn "already seen" and resolves to its original via `canonical()`.
- Every core has a `hook` (Claude's, or `staticHook`, graph.ts:222-230).
- Edges: every up-band placement has one outgoing edge (to an upChanged/core placement), every down-band placement one incoming edge (from downChanged/core). No edges without a core placement.
- `definitions` in the graph response are replaced by language-server results when the response carries header `x-bobby-definitions: servers`; otherwise the page fetches `/api/definitions` once a server reaches `done`.

### 2.2 ReviewState (`GET …/api/session` → `state`) — `src/types.ts:103-170`

```ts
interface ReviewState {
  version?: number; headSha: string;
  marks: Record<string, "reviewed" | "flagged">;   // key: hunk.hash, or "ref:<path>:<line>"
  comments: Comment[];                              // drafts (incl. wip, and wip notes)
  notes?: PrivateNote[];                            // UI defaults to [] (core.js:117)
  lastNodeId?: string;                              // graph NODE id (not placement id)
  lastLevel?: number;                               // 0 | 1 | 2
  lastSeenAt?: string;                              // ISO
  note?: string;                                    // the "parked thought"
  agent?, map?, asks?, agentTools?                  // LLM features: out of scope
}
interface Comment {
  id: string; path: string; line: number; side: "LEFT"|"RIGHT"; startLine?: number; startSide?: "LEFT"|"RIGHT";
  body: string;
  wip?: boolean;        // unfinished: composer closed with text in it; never posted until finished
  kind?: "note";        // an unfinished private note (finished notes live in notes[])
  inDiff: boolean;      // false → not anchored inline on GitHub (goes on file / in summary)
}
interface PrivateNote { id: string; body: string; createdAt: string; path?: string; line?: number; side?: "LEFT"|"RIGHT"; startLine?: number; startSide?: "LEFT"|"RIGHT" }
// note scope: line (path+line+side) · whole file (path only) · PR (neither)
```

State file: `~/.bobby/state/<slug>.json` (state.ts:30-32,64). The server keeps state in memory and saves on every mutating call; the client mirrors it in `app.state` and mutates optimistically.

### 2.3 Session (`GET …/api/session`) — server.ts:447-448

```ts
{ state: ReviewState; settings: Record<string, unknown>;   // raw saved settings; client merges over DEFAULT_SETTINGS
  llm: "pending" | "done" | "failed" | "off"; llmError?: string;
  servers: ServerInfo[];                                    // language servers, see §1.3
  me: { login: string; avatar: string } | null;             // GitHub identity (cached 24 h)
  caps: { files: boolean; inspect: boolean } }              // both = "there is a local clone"; false when viewing a bare graph file
```

### 2.4 The client index — `indexGraph(g, hide)` core.js:88-113

```
ix.placement : Map<pid, { pl: GPlacement, core: GCore, ci: number /* core index, 0-based */ }>
ix.node      : Map<nodeId, GNode>
ix.hunk      : Map<hunkId, GHunk>
ix.core      : Map<coreId, { core, ci }>
ix.edgesByCore : Map<coreId, GEdge[]>      // only edges whose both ends are shown
ix.walk      : string[] = [...g.walk.filter(shown), ...(g.lowSignal.length ? ["@low"] : []), "@done"]
ix.walkPos   : Map<pid, index in ix.walk>
ix.hide      : { untouched, tests, generated }   // booleans
ix.shown(pid): boolean
```

Constants (core.js:2-12): `BANDS` (order above); `BAND_TEXT = { upUnchanged: "Relies on · untouched", upChanged: "Relies on · changed", core: "Core change", downChanged: "Affects · changed", downUnchanged: "Affects · untouched" }`; `LEVELS = ["Overview", "Core", "Page"]`; pseudo-placements `LOW = "@low"` (all `lowSignal` hunks as one page, present only when `lowSignal.length > 0`) and `DONE = "@done"` (end of walk; always last).

**Hiding (the three top-bar switches).** `hideOpts(settings)` core.js:87: `untouched: settings.untouched === "hide"`, `tests: (settings.tests ?? "hide") === "hide"`, `generated: (settings.generated ?? "hide") === "hide"`. A placement is not shown when (core.js:99-106):
- `hide.untouched` and its band is `upUnchanged` or `downUnchanged`;
- `hide.tests` and its node's path matches `TEST_PATH` (core.js:68): `/(^|\/)(__tests__|__mocks__|tests?|specs?|e2e|fixtures?|testdata|test-?utils?)\/|[._-](test|spec|e2e)\.[a-z0-9]+$|(^|\/)test_[^/]+\.py$|_test\.(go|py|rb|exs?)$/i`;
- `hide.generated` and its file is generated (core.js:81-86): path matches `GENERATED_PATH` = `/(^|\/)(__generated__|generated|gen)\/|\.(generated|gen|g|pb)\.[a-z0-9]+$|_pb2(_grpc)?\.py$|(^|\/)openapi[^/]*\.(json|ya?ml)$/i`, **or** any diff line / context-snippet line of that file with line number ≤ 10 (`HEADER`) that is a comment (`COMMENT` = `/^\s*(\/\/|#|\/\*|\*|<!--|--|;|"""|''')/`) and matches `GENERATED_MARK` = `/@generated\b|\bDO NOT EDIT\b|\bcode generated by\b|\bauto-?generated\b|\bautomatically generated\b|^\s*(\/\/|#|\/\*+|\*)\s*generated by\b/i`. Decided per whole file.

A node's path is `node.file` (change) or `node.location.path` (context). Hidden placements leave the walk, the edges and every view. Changing a switch calls `reindex()` (core.js:395-404): if the focus is no longer in the walk, focus moves to the other end of an edge of the hidden placement that is in the walk, else the first `core`-band placement of its core, else `entryPoint()`, else `walk[0]`; then one `"graph"` event.

### 2.5 Lookups on `app` (core.js:135-159)

- `get(pid)` → `{pl, core, ci}`; `canonical(pid)` → `pl.repeatOf ?? pid`; `nodeOf(pid)`.
- `hunksOf(pid)`: `@low` → all `graph.lowSignal` hunks; change node → its `hunkIds` resolved; context → `[]`.
- `edgesOf(coreId)`; `neighbours(pid)` → `{ up: edges with to===pid, down: edges with from===pid }`.
- `stat(pid)` → `{ a, d }` = count of `+` / `-` lines over `hunksOf(pid)`.
- `band(core, b)` = shown placements of that band; `coreShown(core)`; `corePlacements(core)` (band order).
- `filePages(path)` = walk entries (non-repeat, real placements) whose node path is `path`.
- `pidAt(path, line)` (core.js:269-282): first walk page in that file; with a line, the first whose context snippet range `[start, start+lines.length)` or any hunk range (`[newStart, newStart+lines.length)` or `[oldStart, oldStart+lines.length)` — note: `lines.length`, an over-approximation) contains it; falls back to the first page in the file.
- Dependency levels (core.js:194-223): `coreLevels(core)`: core band = 0; propagate along edges: from a levelled `from` to an unlevelled `to` that is not an `up*` band → +1; from a levelled `to` to an unlevelled `from` in an `up*` band → −1; anything left takes `{upUnchanged:-2, upChanged:-1, core:0, downChanged:1, downUnchanged:2}`. `pageLevel(pid)`; `fileLevel(path, core?)` = level of the file's page with the smallest |level| (ties: the positive one). Shown in the file tree as `L0`, `L1`, `L-1`.

### 2.6 Marks and progress (core.js:162-250)

- **Mark key** `markKeys(pid)` (pid canonicalised first):
  - `@low` → `hash` of every low-signal hunk;
  - context node → `["ref:<location.path>:<location.line>"]`;
  - change node → `hash` of each of its hunks.
- `isReviewed(pid)` = keys non-empty **and every** key is `"reviewed"`. `isFlagged(pid)` = **any** key is `"flagged"`. (So flagging replaces reviewed: a mark is one value per key.)
- `mark(pid, "reviewed" | "flagged" | null)`: sets/deletes every key locally, `POST /api/mark {keys, mark}`, emits `"marks"`; on failure restores the previous values and toasts `Not saved: <error>` (`app.fail`, main.js:337).
- `isFileRead(path)` = file has pages and all are reviewed. `markFile(path, on = !isFileRead(path))`: union of the mark keys of `filePages(path)`, one `POST /api/mark {keys, mark: on ? "reviewed" : null}`.
- **Progress** `progress()` → `{ done, total, mins }`: `total` = `ix.walk` entries except `@done` (so shown placements + `@low` when present); `done` = those that are reviewed; `mins = round(Σ over unreviewed pages (12 + (a+d)·1.1) / 60)`. Reported to the server as `POST /api/progress {done, total, mins}` 2 s after load and 1.5 s (debounced) after each `"marks"`/`"comments"` event (main.js:332-335).
- Per-core progress (chrome.js:223-229): pages of the walk with that `ci`, reviewed count.

### 2.7 Focus, level, navigation (core.js:285-367)

- `focus` = a placement id (or `@low` / `@done`), always canonical. `level` ∈ 0 Overview · 1 Core · 2 Page.
- `setFocus(pid, {level?})`: canonicalise; keep an open composer as a wip draft (unless it's a whole-file note); reset transient page state (`sel`, `selKeys`, `anchor`, `composing`) but keep `exp` (context expansions), `open` (unfolded blocks), `kind`, `peek`; emit `"level"` if the level changed, then `"focus"` if the focus changed; `savePosition()`.
- `setLevel(l)`: clamp 0..2; keeps an open composer as wip; emits `"level"`; `savePosition()`.
- `savePosition()`: debounced 500 ms → `POST /api/position { nodeId: <node id of focus, or the pseudo id>, level }`.
- `step(±1)`: along `ix.walk`, clamped at both ends. `stepCore(±1)`: first walk page of the next/previous core that has any (skipping emptied cores); past the last core → the pseudo pages in order (`@low`, then `@done`).
- `nextUnreviewed()`: next walk page after focus (wrapping) that is not `@done` and not reviewed; none → `@done`. `nextFlagged()`: next flagged real placement, wrapping; false when none.
- `entryPoint()` (core.js:335-350): for each core with unreviewed pages: `deps` = number of placements in the four non-core bands (unfiltered), `size` = changed lines of its shown placements. Prefer cores with `deps > 0`; sort by `deps` asc, then `size` asc. Page = that core's first unreviewed `core`-band page, else first unreviewed change page, else first unreviewed page. Returns `{ pid, deps }`.
- **Start position on load** (main.js:354-368): `focus = entry?.pid ?? resume ?? first unreviewed ?? walk[0]`, `level = entry ? 1 : resume ? (state.lastLevel ?? 2) : 0`, where `resume` = the non-repeat placement whose `node === state.lastNodeId`. A route in the URL overrides (below). The last position is offered in the "Welcome back" dialog, never jumped to.
- Events emitted on `app` (subscribe with `app.on`): `focus`, `level`, `marks`, `comments`, `graph`, `settings`, `view`, `llm`; views additionally get `resize` and `resume` via `update(reason)`.
- `replaceGraph(g)` (new tree / refresh): keeps focus on the placement with the same node id, else `walk[0]`; emits `"graph"`.
- Scroll memory: `keepScroll(el, pid, level)` stores `scrollTop` per `"<level>:<canonical pid>"` for the session.
- Layout: `layoutOf(path)` = per-file override else `settings.diffLayout`; `toggleLayout(path?)` flips the global setting (no path) or the per-file override; saving `diffLayout` clears all overrides.

### 2.8 URL ↔ focus/level (main.js:188-232)

`/r/<id>/<view>[/<file path>][?zoom=core|page][#L<line>]`, `<id>` = `owner/repo/number`, `owner/repo/number@<sha7>`, `owner/repo/number@<from7>..<sha7>`, or `local/<repo>/<encodeURIComponent(branch)>` (review.ts:50-61).

- Written (`routeUrl`): the file part only when `level > 0` and the view is not `apart`. Place of a pid: `@low` → `~low-signal`, `@done` → `~done`; context → `location.path` + `location.line`; change → `node.file` + first hunk's `newStart || oldStart` (0 → no `#L`). Each path segment `encodeURIComponent`-ed. `?zoom=` only when the level differs from the view's usual level: **Diff → 1, every other view → 2** (`core` for level 1, `page` for level 2).
- Read (`readRoute`): first segment after the id must be an available view id, else no route. No path → `{view}` and level 0 (unless the view is apart). With a path: pid = pseudo match or `app.pidAt(path, line)`; level = `zoom` or the usual level. No such file → `missing` → opens at overview with toast `This review has no step in <path> any more, so it opened at the overview.`
- Focus/level changes `replaceState` after 150 ms; switching views `pushState`. `popstate` re-applies the route.
- Test deep link: `#view=<id>&level=<n>&p=<1-based walk index>` (main.js:359-363).

## 3. Screens and shell

### 3.1 Home page (`/`, `public/home.html` + `public/app/home.js`)

Served at `/` (`server.ts:247`); while onboarding is unfinished the server answers `302 → /welcome?next=<path+search>` instead (`server.ts:304-307`). One column, `max-width: 980px`, padding `22px 24px 80px` (`home.html:16`). The header + tools row is sticky at the top (`home.html:14`); lists scroll under it.

**Boot** (`home.js:18-32`): `GET /api/home` once. On failure the page still renders with `{ error, recents: [], settings: {} }` and shows `Couldn't reach Bobby: <error>` in the error line. Theme is applied from `home.settings` (`theme` default `"system"`, `palette` default `"github"` — only `"warm"`/`"silverpoint"` are other values, `motion` default `"system"`, `size` default `15` → CSS `--size`), and `{theme, palette, motion, font}` is written to `localStorage["bobby.look"]` (font default `"sans"`).

**Header** (`home.html:77-84`), left to right:
- brand: `bobby.svg` 22×22 + text `bobby`
- version: `v<home.version>` (empty if none) (`home.js:30`)
- spacer
- update pill, only if `home.release`: link to `release.url`, text `Update · <release.version>`, tooltip `Update with: <release.how>` (`home.js:31`)
- button `Set up GitHub` / `Sign in to GitHub` — hidden unless `GET /api/gh` says not (`installed && loggedIn`); text is `Sign in to GitHub` when `installed`, else `Set up GitHub` (`home.js:293`). Click → gh setup dialog, forced.
- button `Set up Claude` / `Sign in to Claude` (LLM, out of scope; same rule against `GET /api/claude`).

**Tools row** (`home.html:85-94`), one form:
- text box, placeholder `Search titles, or paste a PR link to review it`, autofocus. Trailing submit button `↵ open` (tooltip `Review this PR`), shown only while the box holds something `asLink` accepts.
- select `repo`: first option `All repos`, then every distinct `owner/repo` in recents (non-local) + the three lists, sorted with `localeCompare`; the chosen value is kept even if no longer present (`home.js:83-91`).
- select `author`: `Anyone`, then `Me` (value = `home.me.login`, only when known), then every other distinct author, sorted (`home.js:92-93`). A select with a value gets class `on`.
- refresh button (tooltip `Ask GitHub again`) → `loadLists(true)`; spins (`.spin`) while lists load.

**What the box accepts** (`asLink`, `home.js:36-41`):
1. `^https?://github.com/<owner>/<repo>/pull/<n>…` (case-insensitive; anything after is kept, so `/pull/12/changes/<sha>` or `/commits/<sha>` opens that commit) with `?query` and `#fragment` stripped.
2. `owner/repo#123` (`^([\w.-]+)/([\w.-]+)#(\d+)$`) → `https://github.com/owner/repo/pull/123`.
Anything else is a search string. Note: a bare `#123` or number is *not* accepted here (it is in the review's command palette, `prs.js:10`).

**Submit (Enter in the box)** (`home.js:68-74`): link → `open({ arg: link })`; else if any row is listed → open the selected row (or the first); else error `Nothing matches. To review a PR, paste its link (…/pull/123, or a commit of it) or type owner/repo#123.` (empty box: no error).

**Filters** (`home.js:81`, `95-97`): `{ repo, author, q }` where `q` is the box text trimmed, or `""` when the box holds a link. They are applied twice: client-side to Recents (`repo`: case-insensitive substring of `owner/repo`; `author`: case-insensitive equality; `q`: case-insensitive substring of `title + commit.subject + branch`), and server-side to the GitHub lists (sent as query params). Changing the box or a select (`refilter`, `home.js:264-273`): clears the error, toggles the `↵ open` button, re-renders at once, and, if the filter JSON changed, debounces `loadLists()` by **400 ms**.

**Sections** (`home.js:122-137`), in order; each is an uppercase heading with a count:
| Heading | Source | Empty text |
|---|---|---|
| `Recents` | `home.recents` (filtered client-side) | `Reviews you open show here, with how far you got.` (no recents at all) / `None match the filters.` |
| `Review requested` | `lists.review` | `Nothing waiting on your review.` |
| `My PRs` | `lists.mine` | `No open PRs of yours.` |
| `All` | `lists.all` | `No open PRs involve you.` |

GitHub sections show `Asking GitHub…` while loading for filters other than the ones currently shown (`loadingLists && listsFor !== JSON.stringify(f)`), or `Couldn't list PRs: <error>` when the response had `error`; in both cases the count is omitted. Recents' count is omitted when 0.

**Recent row** (`recentRow`, `home.js:101-112`); the row is a link to `/r/<id>`:
- line 1: local → `⎇ <branch>` (mono) then `vs <baseRef>`; PR → **`#<number>`**, optional `@ <sha7>` (mono, when `r.commit`), title. Tags: `approved` (tooltip `Approved on GitHub`; shown when `kind === "pr"` and the GitHub lists' entry for the same `owner/repo/number` says `approved`, falling back to `r.approved`), `open` (tooltip `Open in this Bobby`, when `r.open`).
- right side: progress bar 64×4px + `done/total` (tooltip `<done> of <total> pages reviewed`, percent = `round(done/total*100)`), `N draft(s)` when `r.drafts`, and `ago(openedAt)` (tooltip `Last opened`).
- line 2: local → `local · <repo>`; else `owner/repo · <author>`.

**GitHub row** (`prRow`, `home.js:113-121`); link to `/r/<owner>/<repo>/<number>`, carrying `data-pr=<url>`:
- **`#<number>`** title; tags `draft` (dashed), `approved`, `open` (when a recent with id `owner/repo/number` is open).
- right: `done/total` from the matching recent (tooltip `Your progress: <done> of <total> pages reviewed`), `◂ <comments>` (tooltip `Comments`) when non-zero, `ago(updatedAt)` (tooltip `Updated`).
- line 2: `owner/repo · ` avatar (16px round, `GET /api/avatar?u=<login>`; removed from the DOM if it fails to load) `<author>`.

`ago` (`home.js:7-10`): `<60s` → `just now`; `<1h` → `Nm ago`; `<1d` → `Nh ago`; else `Nd ago`.

**Loading the lists** (`loadLists(fresh, stale)`, `home.js:139-151`): `GET /api/home/prs?repo=&author=&q=[&fresh=1][&stale=1]` (empty filters omitted). If the filters changed while waiting the answer is dropped. If the answer has `stale: true` (last run's cached unfiltered lists) it is rendered and `loadLists()` is called again at once, with the spinner still on. Called: on load with `stale=1` (`home.js:281`); 400 ms after a filter change; on the refresh button with `fresh=1`; every **180 000 ms** (`home.js:277`); after gh becomes ready (`fresh`). On window `focus`, `GET /api/home` is re-read and only `recents` replaced (`home.js:276`).

**Opening** (`open(body, el)`, `home.js:42-52`): `POST /api/open` (global) with the body; the row/form gets class `busy` (55% opacity, no pointer events); on `{ id }` navigate to `/r/<id>`. Bodies:
- pasted link: `{ arg: <link> }`
- GitHub row: `{ arg: <pr url> }`, unless a recent with the same id is `open` → navigate straight to `/r/<id>` with no request (`home.js:167-169`)
- recent row: `open` → navigate straight; local → `{ repo: r.repoDir, base: r.baseRef }`; else `{ arg: r.arg, repo: r.repoDir }` (`home.js:162-166`)
Errors (HTTP 400, `{ error, setup?, ask? }`):
- `setup === "gh"` (and the body had `arg`) → gh setup dialog forced, with `then: arg` so it opens once gh is ready.
- `ask === "ssh"` → a card in the error area with the error text (newlines kept) and buttons `Try SSH` (re-POST with `ssh: true`), `Always try SSH` (tooltip `From now on, try SSH without asking when HTTPS fails`; re-POST with `sshAlways: true`, which also saves setting `cloneSsh: "always"`), `Not now` (clears it) (`home.js:54-66`).
- otherwise the error text in red under the tools.
Plain click on a row is intercepted (`openRow`); ⌘/ctrl/shift/middle click falls through to the link (new tab), whose address `/r/<id>` opens the review by itself (see the loading screen).

**Row menu** (right-click, or `⇧F10` / the ContextMenu key on the selected row) (`home.js:186-223`): `Open review` (`enter`), `Open in new tab` (`⌘ click` / `ctrl click`), then for anything with a GitHub URL a rule and `Open on GitHub` (`o`), `Copy GitHub link`, and always `Copy review link` (absolute URL of `/r/<id>`). Copy failure: `Couldn't copy: <text>`. Closed by Esc/Tab, a click outside, scroll, resize, window blur; ↑/↓ cycle its items.

**Keys** — footer text (`home.html:98`): `/ search or paste a link · ↑ ↓ move · enter open · o on GitHub · ⇧F10 or right-click: more`. Exact bindings are in §7.

**After load: setup offers** (`home.js:285-301`): `GET /api/gh` and `GET /api/claude` decide the header buttons; then `offerGh({ force: !!asked, then: asked ?? home.waiting })` where `asked` is `?open=<arg>` from the URL (set by the CLI; removed with `history.replaceState(null, "", "/")`) and `home.waiting` is a PR asked for before gh was ready. If gh is already ready and there is a `then`, it is opened immediately via `POST /api/open { arg }`. When gh becomes ready here: the header button hides, lists reload fresh, recents re-read.

### 3.2 Review page: boot (`public/index.html`, `main.js:20-110`)

DOM skeleton (index.html:13-19): `header#top` (top bar), `nav#where` (crumb bar), `main#view` (the view; one `div.vslot` per mounted view), `aside#files` (file tree), `footer#keys` (key hints), `div#overlay` (modal backdrop, one `.modal` inside), `.corner > #notices + #toast`.

Boot loop (main.js:23-57), repeated until a graph arrives:
1. `GET /r/<id>/api/graph`.
   - `{closed: true, known, settings, error}` (404): apply `settings` look. If `!known` and the referrer isn't Bobby's own origin → **"Open this review?"** card: `<id>`, buttons `Open` / `Back home`, foot `Bobby hasn't opened it before. Opening it clones its repository and reads its code.` Then `POST /r/<id>/api/open` with body `{}`; failure → error card with `error ?? "Bobby couldn't open this review."`; success → loop.
   - `{loading, title, steps, elapsed, settings, error?}` (202, or 500 with `error`): apply look, draw the build card, wait **1000 ms**, loop (stop forever on `error`).
   - 200 → the graph. Then `GET /api/session`.
2. Build card (`bootCard`, main.js:86-110): title `Building the review` (or `Couldn't build this review` when there is a title, `Couldn't load the review` otherwise); `.what` = `title`; steps parsed from `steps[]`: a line starting with `▸` starts a step (strip `▸ ` and trailing `…`, capitalise first letter); following non-empty lines (minus a leading `✓ `, and skipping a line equal to the title) are that step's small details; last step is "now" (spinner), earlier ones `✓`. No steps yet → single step `Starting`. Foot: `<N>s · It opens by itself when it's ready. The terminal Bobby runs in has the details.` On error: the error text, buttons `Back home` (→ `/`) and `Try again` (reload). Document title `<title> · bobby`.
3. Network failure anywhere: `Bobby isn't answering. Is it still running in your terminal?`

After boot (main.js:111-378): create app, apply settings to the document, mount the initial view (`route.view ?? settings.view`, default `"diff"`), write the route, `tour.init`, `chrome.init`, then `tour.welcome(cb)` where `cb` shows one of: the missing-route toast; the **Welcome back** dialog when `resume && resume !== focus && !linked && (progress.done > 0 || state.note)`; else the **start-here** core intro toast when there is an entry point and the page wasn't deep-linked. 1.5 s later (retrying every 2 s, up to 150 times, while a dialog/tour is open) it runs `offerGh()` then `offerClaude()`.

Settings → document (`applySettings`, main.js:132-144): `data-theme` = `dark|light` (`system` follows `prefers-color-scheme`, live), `data-palette` = `github|warm|silverpoint`, `data-motion` = `on|off` (`system` follows `prefers-reduced-motion`), `data-files` = `left|right`; CSS vars `--font-prose` (sans → `var(--font-ui)`, hyper → `"Atkinson Hyperlegible", "Inter", sans-serif`, serif → `"Literata", Georgia, serif`, mono → `"JetBrains Mono", ui-monospace, monospace`), `--size: <size>px`, `--code-size: round(size × 0.87)px`, `--word-spacing` (`0` / `.08em` / `.16em`). The look is mirrored to `localStorage["bobby.look"] = {theme, palette, motion, font}` for the next first paint.

View mounting (main.js:150-186): views filtered by `available(graph)`. Only **diff** is kept alive when switched away (`KEEP`): its slot gets class `parked`, it gets `hide()`, and `update("resume")` on return; every other view is destroyed and re-mounted. `switchView(id)` saves `POST /api/settings {view: id}` (no `settings` event), emits `"view"`, pushes history. View `update(reason)` receives every app event except `view` (and `settings` separately), plus `resize` (once per animation frame).

### 3.3 Top bar (`renderTop`, chrome.js:184-211), left to right

1. Brand link `bobby` (22 px logo) → `/`, title `Home: your PRs and recent reviews`.
2. PR title (`.prtitle`):
   - GitHub PR: link to `pr.url`: `#<number> <title>`.
   - one commit: link to `<pr.url>/changes/<sha>`: `#<number> · <sha7> <commit.subject>`; a range (`commit.from`): link to `<pr.url>/changes/<from>..<sha>`: `#<number> · <title>`.
   - local: plain text `⎇ <branch> → <baseRef> · <title>`, tooltip `Local review: <branch> compared with <baseRef>`.
3. Pills (`updatePill`, chrome.js:170-183):
   - `Update · <version>` → link to `release.url`, tooltip `Bobby <v> is out. Update with: <how>`.
   - review-update pill from `app.update`: `!refresh` → static `Branch switched` (tooltip = `detail`); `same` → button `Restacked · same changes`; else button (signal colour) `<what> · Refresh` with `what` = `New commits` (`detail === "new commits"`), `Files changed` (`"changed files"`), `Stack changed` (`"stack changed"`), else `Base changed`. While rebuilding: disabled, `Refreshing…`. Click → `refreshReview()`.
   - `Since your review · <n> commit(s)` (when `/api/since` returned one) → opens the range review.
4. Claude pill (branch on `app.llm`; out of scope beyond): `Claude is organising…` while `llm === "pending"`; `Smarter tree ready · <key>` button when a Claude tree exists and the shown tree is static (click/`switchTree` → `GET /api/graph`, `replaceGraph`, toast `Switched to Claude's tree. You're on the same code.`).
5. Language-server chips (`serverChip`, chrome.js:624-632), one per `servers[]` entry by `state`: `consent` → `<Title> types · set up?` (signal); `missing` → `<Title> types · needs setup`; `installing` → `Installing <Title> types…` (pulsing); `pending` → `<Title> types loading…` (pulsing); `failed` → `<Title> types off`; `done`/`off` → nothing. Click opens the server card (chrome.js:634-647): titles `Set up <T> types?` / `<T> types need setup` / `<T> types are off`; facts list `Installs` (`offer.from`), `Size` (`offer.size`), `Into` `~/.bobby/servers`, `Runs` `Only while Bobby does. It reads the PR's code and never runs it.`; buttons `Install`, `Not now`, `Never for <T>`, `Copy command`, `Check again`, `Try again` → `POST /api/servers/{install|check|decline}`.
6. Core progress (`.prog.core`): `core <ci+1>` · bar · `<d>/<n>`; tooltip `Core <n>: <d> of <n> pages reviewed`. Hidden on pseudo pages.
7. Overall progress (`.prog`): bar at `round(done/total×100)%` (100 % when total is 0) · `<done>/<total>` + ` · ~<mins>m` when `mins > 0 && done < total`; tooltip `<done> of <total> pages reviewed`.
8. View switcher: segmented buttons, one per available view, label = `view.name`, pressed = current; tooltip = name + hint + its key.
9. Drafts pill (only when ready drafts > 0; ready = `!wip && kind !== "note"`): `<n> draft(s) · <submit key>` → submit dialog.
10. Comments pill (`prCount(app) > 0`): speech-bubble icon + count; toggles `settings.comments` open/collapsed for the whole PR; tooltip `<n> comment(s)` / `Collapse|Show every comment in the PR`.
11. Unresolved pill: `<n> unresolved` → next unresolved thread.
12. Icon toggles (struck-through and faint when off): `Tests` (`settings.tests === "show"`), `Generated` (`settings.generated === "show"`), `Unchanged` (`settings.untouched !== "hide"`). Tooltips `Test files, in every view: shown. Click to hide` etc.; Generated's "what" is `Generated files (openapi specs, __generated__/, @generated, DO NOT EDIT…)`, Unchanged's `Unchanged code the changes rely on or affect`.
13. Notes icon button with count badge; tooltip `Notes` / `Your private notes. Never posted to GitHub.`
14. Agent pill (LLM; out of scope).
15. File-tree icon button (pressed when shown); tooltip `Shown. Click to hide` / `Hidden. Click to show`.
16. Settings gear.

### 3.4 Crumb bar (`renderWhere`, chrome.js:253-278)

Crumbs separated by `›`; the current level's crumb has class `here`; clicking a crumb sets that level:
- [stack crumb, from stack.js] + level 0: `<repo> #<number>` (local: `<repo> ⎇ <branch>`);
- [commit crumb, from commits.js] when reviewing a commit/range;
- level 1: `<ci+1> · <core.title>`;
- level 2: glyph (`core` for core-band, else node kind `change`/`context`) + `<placement.title>`;
- pseudo pages: `Low-signal changes` (`@low`), `End` (`@done`).

Then: parked-thought button `📌 <first 48 chars>…` (opens Park dialog); the **layout switch** `Inline | Split` (segmented, sets `settings.diffLayout`; tooltip `Diff layout for every file (<key>)`); the **level meter**: three bars lit up to the current level followed by the level name (`Overview`/`Core`/`Page`), tooltip `Zoom: <name> (enter / esc)`.

An `apart` view (Conversation) supplies its own tail via `view.where()` → `{ crumbs: html[], controls?: html, layout?: tooltip, levels?: { names, about?, at, label } }`: PR crumbs › its crumbs, the parked note, `.wctl` controls, the layout switch only if `layout` is set, and its own level buttons (`data-wlevel`).

### 3.5 Key-hint footer (`renderKeys`, chrome.js:280-297)

Per level (action ids → label; drawn with the user's current keys):
- 0: `next prev` step · `zoomIn` open core · `nextView` switch view
- 1: `next prev` step · `focus` focus · `fit` fit · `fullScreen` details · `flag` flag for later · `reviewed` looks good → · `comment` comment · `expand` open / more · `zoomOut` overview
- 2: `next prev` next / back · `fullScreen` back · `reviewed` looks good → · `flag` flag · `comment` comment · `expand` open / more · `park` park a thought · `zoomOut` zoom out
- In Diff at level < 2, `back forth` back / forth is inserted second.
Always appended: `<help key> all keys`, `⌘K` (mac) / `ctrl k` `commands`, and the tour's news chip. Filtering by `settings.hints`: `always` all; `fade` only hints whose action(s) have been used fewer than 5 times (`settings.hintUses[actionId]`, counted by `app.useKey`, saved when a count reaches 5); `never` → only `<help key> keys`. Hints for unbound actions are dropped.

### 3.6 File tree (`#files`, chrome.js:63-157)

Hidden when `settings.fileTree === "hide"`; side from `settings.fileTreeSide`. Header: search input (placeholder `Filter files…`, case-insensitive substring on the path), `<n> file(s)`, `⇄` button (title `Move the file tree to the other side`).
- Files listed = files of the **walk's** non-repeat placements (so it follows the three switches), not `graph.files`. Per file: `pids`, `a`/`d` (summed once per change node), `changed` (has a change node), `core` (has a core-band placement).
- Folder tree, dirs first (sorted by `localeCompare`), then files; single-child folder chains merged (`a/b/c`); a closed folder shows `▸` and its file count, open `▾`; the folder containing the current file is always open.
- File row: glyph (`core` ◆ / `change` ● / `context` ○), name, level tag `L<n>` (class `l0`/`dn`/`up`, faint `other` when the level is from another core; tooltip `Level <l> in core <n> · a core change | <k> step(s) downstream: affected by the change | <k> step(s) upstream: relied on by the change`), `◂ <n>` when there are comments (drafts + notes + discussion on that path), `+<a> −<d>` for changed files. Current file highlighted (`cur`) and scrolled into view; `done` style when all its pages are reviewed.
- Beside each row a viewed checkbox button (`✓` when done; title `Mark the whole file viewed` / `Unmark the whole file`) → `app.markFile(path)`.
- Click a file → `setFocus(first unreviewed page of the file ?? first page, { level: max(1, level) })`. Double-click → after 60 ms `app.zoomToFile?.(path)` (Diff provides it) else `setLevel(2)`.
- Empty: `No files match`.

### 3.7 Dialogs (all in `#overlay`; Esc or backdrop click closes; Enter outside a text field closes; Tab is trapped; focus returns to the opener)

**Submit review** (`submit`, chrome.js:429-474). Counts: ready drafts `cs` = comments with `!wip && kind !== "note"`; `wip` = the rest.
- Local review → `Nothing to post to`: `This is a local review of ⎇ <branch>, with no PR behind it, so your <n> draft(s) and notes stay here. Open a PR and review it with bobby <number> to post a review on GitHub.` + list `· <path>:<line> <first 70 chars>`; button `Close`.
- Otherwise `Submit review`:
  - if `graph.pending`: `You started this review on GitHub[, with <n> comment(s)]: they're|it's submitted with it[, and its summary is below].`; the textarea is prefilled with `pending.body` on first open.
  - `<n> draft comment(s) will be posted together.` | `No draft comments.` + ` Your <n> private note(s) stay here and aren't posted.` + ` <n> unfinished draft(s) stay(s) behind: finish them|it with Continue to include them|it.`
  - textarea `#rbody`, placeholder `Summary (optional for Approve)`.
  - one row per ready draft: `<path>:<line>`, body, a placement tag, and a trash button (`Delete this draft` → `DELETE /api/comment/<id>`, toast `Draft deleted.` + `Undo` which re-POSTs it). Placement tag, computed exactly as the server does (chrome.js:437-441): build the set of commentable lines from `graph.hunks` — whole PR: `<file>:RIGHT:<n>` for every line with `n != null && t !== "-"`, `<file>:LEFT:<o>` for every line with `o != null && t !== "+"`; **one-commit/range review: only `<file>:RIGHT:<n>` of `+` lines**. A draft is inline when `c.inDiff` and its `path:side:line` is in the set and (no `startLine` or `path:(startSide ?? side):startLine` is in the set). Not inline: `goes on its file` when `c.path` is one of `graph.files` (tooltip `Its lines aren't in the diff, so it's a comment on the whole file, saying which lines`), else `goes in summary`.
  - buttons `Comment` (primary), `Approve`, `Request changes`, `Cancel` → `POST /api/submit { event: "COMMENT" | "APPROVE" | "REQUEST_CHANGES", body }`. All three disabled while posting (single-flight).
  - failure: dialog redrawn with the error under the buttons and the summary kept; if the answer carries `comments`, `state.comments` is replaced by them (drafts that already landed are gone) and `discussion`/`outdated`/`pending` are applied.
  - success: `state.comments` keeps only wip drafts and wip notes; apply `discussion`/`outdated`/`pending`; emit `comments`; dialog `Review posted ✓` with the review URL and `Close`.

**Settings** (`settings`, chrome.js:384-411): `Settings` / `Changes apply immediately and are remembered.`; one segmented row per entry of the §8.8 settings table; buttons `Keyboard shortcuts…`, `GitHub CLI…`, `Claude Code…`, `Done`. Each click → `saveSettings({[key]: value})` (numbers for all-digit values) and redraw.

**Keyboard shortcuts editor** (`keysEditor`, chrome.js:336-382): `Keyboard shortcuts` / `Click + and press a key to bind it; a key bound elsewhere moves here. Esc still closes what's open first. Saved for every review.` Grouped table of every action: key chips each with `✕` (unbind), `+` (records the next key: `press a key… esc to cancel`), `reset` per changed action (tooltip `Back to <defaults>`), `Reset all to defaults`, `Done`. Rebinding a key already used shows `<key> was bound to <Action>; it's here now.[ That action has no key left.]`. Saved as `settings.keys` (`POST /api/settings {keys}`).

**Help** (`help`, chrome.js:324-334): `How the walk works` + paragraph `Each core change comes with its surroundings, in this order: untouched code it relies on → changed code it relies on → the core → changed code it affects → untouched code it affects. Solid dots ● are changed code, hollow ○ are untouched, and ◆ is the core.`; a table of all actions by group with their keys (`unbound` when none; alternatives joined by `or`); extra rows `⌘K`/`ctrl k` `Command palette: search every command, core, file and page`, `⌘-click` `Inspect a name: where it's declared, its type and its code`, `⌘⇧-click` `Where a name is used: in the diff first, then the PR's files, then the rest of the codebase`; buttons `Got it`, `Customize keys`, `Take the tour`.

**Notes** (`notes`, chrome.js:476-495): `Your notes` / `Private: only you see these. They're never posted to GitHub.`; section `On this PR` (notes without `path`: time-ago, `✕` delete, body) + textarea `#gnote` placeholder `A note about the whole PR.  ⌘/Ctrl+Enter to add` + buttons `Add note`, `Done`; section `On code` (notes with a path, sorted by path then line): `<file name>[:<line>]`, ` · whole file` when no line; click → close and `setFocus(pidAt(path, line), {level: 2})`. Add → `POST /api/notes {body}`; delete → `DELETE /api/notes/<id>` + toast `Note deleted.` `Undo`.

**Park a thought** (`park`, chrome.js:497-513): `Park a thought` / `What's in your head right now? It'll be waiting for you when you come back.`; textarea placeholder `e.g. check whether normalizeRetryOptions copies the array before mutating`; `Park it`, `Clear` (when one exists), `Cancel` → `POST /api/note {note}` (empty string clears). Shown as `📌 …` in the crumb bar.

**Welcome back** (`reentry`, chrome.js:515-528; the keep-place/resume note): `Welcome back`; `<done> of <total> reviewed · <n> flagged · <n> draft comment(s) · last here <ago>`; `You were in core <n>, <core title>, on <band text lower-cased>:` **`<placement title>`**; `📌 <note>`; buttons `Start at the entry point [enter]` (close; you're already there), `Back to where you were` (→ `setFocus(resume, {level: state.lastLevel ?? 2})`), `See the overview first` (→ level 0). Time-ago format: `just now` (<2 min), `<m> min ago`, `<h> h ago`, `<d> d ago`.

### 3.8 Toasts (`#toast`, one at a time; `toast(html, ms)`; `✕` dismisses; ms = 0 stays)

- Core intro on entering a different core (focus event; suppressed for 1.5 s after a core-done recap): `Core <n> of <N> · <title>` + the hook; 9 s. On first load with lead `Start here: the core with the least around it (<n> thing(s) it relies on or affects). <zoomOut key> for the overview.`
- Core done (exactly one core newly fully reviewed after a `marks` event; chrome.js:233-251): `✓ Core <n> of <N> done · <title>`; `<p> page(s) · <f> flagged · <k> note(s) · <d> of <N> cores done`; up to 3 notes `✎ <first 80 chars>`; `Next: core <m> · <title>` + its hook, or `That was the last core. <submit key> to submit.`; 12 s.
- New comments (poll): `<n> new comment(s) from <authors>.` 6 s (authors other than you).
- New work: `This PR has new commits` | `Your branch has changed` + `. Refresh to review them; what you've reviewed that they didn't change stays reviewed.` + button `Refresh` (once per new head). After refresh: `Up to date at <sha7>. What the new work changed is unreviewed; the rest keeps its marks.` 6 s; failure `Couldn't refresh: <error>` 8 s.
- Release: `Bobby <v> is out` / `Update with <how>, then start Bobby again. What's new` 15 s, once per version (`localStorage["bobby.release.told"]`).
- Undo: `<what>.` + `Undo` 8 s. Save failures: `Not saved: <error>` 8 s. Server lost: the error message 6 s, once.
- Attention aids (chrome.js:550-608), driven by a 10 s interval; "active" = tab visible and input within the last 120 s:
  - break reminder every `settings.timebox` active minutes: `<n> min in, <done> pages reviewed. A good moment for a break; your place is saved.`
  - rabbit hole after `settings.rabbit` active minutes on one page (level ≥ 1): `<n> minutes on <title>` / `Still the right place to be? You can flag it and come back.` buttons `Flag & move on` (flag + next unreviewed), `Keep going`.
  - drift (`settings.drift !== "off"`): idle > 90 s and < 8 min on a page, once per page: `Spotted a ball?` / `Jot where your head is; it'll be waiting when you're back.` + input (placeholder `e.g. checking whether retries stop at the limit`, prefilled with the parked note) + `Park it` (Enter parks, Esc dismisses).
  - back after > 8 min away (input or tab visible again): `Welcome back` / `You were on <title> · core <n>, <core title>` / `Before that: <up to 2 previous pages joined by →>` / `📌 <note>` / hook; 15 s.

### 3.9 Status poll and keeping current (main.js:245-335)

`GET /api/status` loop. Next delay: **60 s** when the tab is hidden; else **700 ms** while an ask is being answered, **1500 ms** while an agent review runs, **3000 ms** while `llm === "pending"` or any server is `pending`/`installing`, else **10 s**. A hidden tab with nothing in flight and no unsent textarea text stops polling entirely (so the server can unload the review after 3 min unseen) and resumes on `visibilitychange`. On failure: retry every 10 s, toast once; if the error is `closed` (review no longer open on the server) and no text is unsent → reload the page (which reopens it).

What each field drives:
- `llm`, `claudeReady` → Claude pills; `claudeReady` turning true toasts `Claude's tree is ready. <key> switches; you keep your place.`
- `servers` → chips; a server newly `done` → `GET /api/definitions` replaces `graph.definitions`. Any change emits `"llm"` (views re-render).
- `release` → Update pill + toast.
- `discussionAt` (ms timestamp): when it differs from the last seen value → `GET /api/discussion`, replace `graph.discussion`/`graph.outdated`, emit `"comments"`, toast new comments.
- `update` (`{headSha, detail, refresh, same?, rebuilding?}` | null) → the review-update pill + the refresh toast. `refreshReview()` → `POST /api/refresh {}` → `GET /api/graph` → `replaceGraph`.
- `agent`, `asking` → LLM features.

### 3.10 Command palette (`public/app/palette.js`, items from `main.js:434-467` and `prs.js`)

**Open/close**: `⌘K` or `Ctrl+K` (no alt/shift) anywhere in a review (`main.js:470-475`). Pressing it again closes it. It does not open while another dialog is open or while focus is in a `textarea`/contenteditable (it does open from an `<input>`). Rendered in `#overlay` as `.modal.palette` (680px wide max, 72vh max): a search input (placeholder `Search commands, cores, files, pages, PRs…`), a list, and a footer `↑ ↓ choose · enter run · ⌘ enter PR in a new tab · esc close` (`MOD` is `⌘` on Mac/iOS platforms, else `Ctrl`, `palette.js:6`).

**Keys in the input** (`palette.js:34-39`): `ArrowDown` / `Ctrl+n` next, `ArrowUp` / `Ctrl+p` previous (wraps), `Enter` run, `⌘/Ctrl+Enter` open the item's `href` in a new tab if it has one (palette stays open) else run, `Esc` close. Mouse move selects the hovered row; click runs (⌘/ctrl-click = new tab).

**Item shape**: `{ id, group: "command"|"core"|"file"|"page"|"pr", title, sub?, glyph?, tag?, keys?: string[], pin?, href?, run() }`. Row layout: glyph (core ◆ / change ● / context ○, or blank) · title · subtitle (faint) · tag · then either the key caps (`keys`) or the group name in small caps.

**Sources**, in this order in `items`:
1. Commands (`main.js:434-454`):
   - every `ACTIONS` entry (keys.js) as `key:<id>` with its title and first bound key; runs the action without counting toward hint learning. Omitted: `switchTree` unless Claude's tree is ready and not already shown; `view:<id>` for the current view or views this review lacks.
   - `Home` — `your PRs and recent reviews` → `/`
   - `Customize keyboard shortcuts` — `bind any action to the keys you like`
   - `Take the tour` — `how the walk, the views and the keys fit together`
   - `Set up GitHub CLI` — `install gh and sign in to GitHub, for PRs and posting reviews`
   - `Review changes since your last review` — `<n> commit(s) since <local date>: just what they changed` (only when `app.since`)
   - `Choose commits to review…` — `one of this PR's commits, or a range of them` (not local)
   - `Stack…` (`<n> PRs on <trunk>: each one's state and your progress in it`) or `Define this PR's stack…` (`the PRs it sits on and the ones built on it, kept in Bobby`) (not local); plus `Open the PR below in the stack` / `Open the PR above in the stack` with sub `#<n> <title>` when that neighbour exists
   - LLM (out of scope, listed only so ids are known): `Claude's tools for this PR…`, `Go through Claude's findings`, `Set up Claude Code`
   - `Motion: System|On|Off` (the two not current; sub `transitions, animations and gliding scrolls, everywhere`) → `saveSettings({ motion })`
   - `Theme: System|Dark|Light` (the two not current) → `saveSettings({ theme })`
2. Cores (`palette.js:77-84`): one per core that has walk pages: `Core <i+1> · <title>`, sub `<done>/<n> reviewed`; runs `setFocus(first unreviewed page of the core, or its first, { level: 1 })`.
3. Files (`palette.js:86-98`): one per distinct path among non-repeat walk placements (a change node's `file`, a context node's `location.path`), sorted by path: title = basename, sub = directory with trailing `/`, tag `✓` if `app.isFileRead(path)`; runs `setFocus(first unreviewed placement in it, { level: max(1, level) })`.
4. Pages (`palette.js:100-110`): each walk entry except the DONE sentinel and repeats: title = placement title, sub `<walk position> · core <n> · <band text lowercased> · <path>`, tag `⚑ ` if flagged + `✓` if reviewed; the LOW sentinel is `Low-signal changes` / `<n> hunks`. Runs `setFocus(pid, { level: max(1, level) })`.
5. Other PRs, added asynchronously (`main.js:458-467`, `prs.js:23-44`): first from `GET /api/home` (recents), then again once `GET /api/home/prs` (no params) is in; items already present (by id) are not added twice, and the selected row is kept. The current review is left out.
   - recent: id `pr:<recent.id>`, `pin: recent.open`, `href: /r/<id>`; title `⎇ <branch>` or `#<n>[ @ <sha7>] <title>`; sub `owner/repo · author · <done>/<total> reviewed` (local: `local · <repo> vs <baseRef>`); tag `open` when open.
   - listed PR: id `pr:<owner>/<repo>/<n>`; title `#<n> <title>`; sub `owner/repo · author · review requested|yours|involves you`; tag `draft`.
   - typed (`typedItem`, computed per keystroke): if the query is a PR link, `owner/repo#123`, or `#123` (this review's repo; not for local reviews), and it is not this review, and no existing item has the same `pr:` id → a first row `Open <owner>/<repo>#<n>` / `review this PR in Bobby`.
   Running a PR item (`openReview`, `prs.js:60-71`): open ones navigate to `/r/<id>`; others toast `Opening <what>…`, `POST /api/open` (global) with `{ arg, repo? }` or `{ repo, base }`, then navigate; `setup: "gh"` → gh setup forced with `then`; other errors toast for 10 s `Couldn't open <what>: <error>` (+ ` Open it from the home page to try SSH.` when `ask === "ssh"`).

**Empty query** (`palette.js:148-153`): the last run items of this tab (max 8, most recent first), then pinned items (reviews open in this Bobby), then every command and core, in source order. Files, pages and non-pinned PRs appear only once something is typed.

**Matching** (`palette.js:117-142`): the query is lower-cased and split on whitespace; every word must match the title or the subtitle.
- per word vs text: if it is a substring at index `at`: score `100 + 4·len − min(at, 40) + 40 if at a boundary` (start of text or after one of `whitespace / . _ - : · ( )`). Otherwise a subsequence match: each matched char scores `1`, `+4` if adjacent to the previous hit, `+6` if at a boundary; no full subsequence → no match.
- per word the title's score is used if it matched and (`no sub match` or `title ≥ 0.6 × sub`), else `0.6 × sub score`.
- item score = sum + group weight `{ command: 12, core: 8, pr: 6, file: 4, page: 0 }`; sort by score desc, ties by source order. Matched characters are highlighted (signal colour, bold).
- At most **80** rows are drawn; beyond that a line `<n> more. Keep typing to narrow it down`. No rows: `Nothing matches “<q>”`.

### 3.11 Tour and "what's new" (`public/app/tour.js`)

Callouts: a card (`.tour`, 340px) next to a target element plus a ring around it that dims the rest; they never block input. Target missing/invisible → that step is skipped; no target → centred.

**When**: a first launch is `fresh` (nothing saved yet — decided by main.js) with `settings.tour !== "seen"`; then the tour runs once at start, before the welcome-back / start-here card (`tour.welcome`, `main.js:371`). `init` immediately saves `tour: "seen"` and, on a first run, `news: [all news ids]`. Later it is started from the help sheet's `Take the tour` button and the palette. State lives in settings (`tour`, `news`), not localStorage.

**Tour steps** (`tour.js:13-19`; `<key>` = the user's current first binding for that action):
1. (centred) **Welcome** — `I'll take you through this PR one page at a time, in dependency order: the code a change relies on, then the change, then what it affects. Four quick tips, or esc to skip.`
2. `#where` **Where you are** — `The PR, the core change you're in, and the page you're on. <zoomIn> zooms in and <zoomOut> zooms out: overview, core, page.`
3. `#view` **The walk** — `<next> <prev> step through it. ◆ is a core change, ● changed code, ○ untouched code around it. <reviewed> marks a page reviewed and moves on, <flag> flags it for later, <comment> comments on a line.`
4. the view switcher (`#top .seg[aria-label="View"]`) **Ways to see it** — `Lens, Outline, Flow and Diff show the same walk; Conversation is the PR's thread and Map how its behaviour changes. <nextView> switches, <prevView> goes back, and you keep your place.`
5. `#keys` **Keys when you need them** — `These hints fade once you've used them. <help> lists every key, ⌘K searches every command, and <submit> submits your review.` Button label: `Start reviewing`.

**Card chrome** (`draw`, `tour.js:117-127`): with more than one live step a header `<k> of <n>` and `enter next` (`enter done` on the last); title; body; buttons: `Skip tour` (left, not on the last step), `Back` (from step 2), primary `Next` (or the step's own label; `Got it` on the last/only step). A step with an action shows `Not now` + primary `<action label>` instead.

**Keys** (`tour.key`, `tour.js:89-96`; only consumed while a callout is open, all other keys still reach the app): `Enter` → next (or run the step's action), `Esc` → end, and with several steps `→` next, `←` back.

**What's new** (`NEWS`, `tour.js:23-31`): on a non-first launch the oldest item whose id is not in `settings.news` is offered as a chip at the right end of the key-hint footer: `New · <title>` (tooltip `What's new`). Clicking it shows that one callout anchored to the chip; closing it appends the id to `settings.news`. One per launch. Items, oldest first:
| id | title | body (keys substituted) | action |
|---|---|---|---|
| `palette` | Command palette | `⌘K searches every command, core, file and page, and runs what you pick.` | — |
| `tour` | A quick tour | `Let me show you how the walk, the views and the keys fit together, in four quick tips. You'll find it on <help> whenever you want it again.` | `Take the tour` |
| `inspect` | Inspect a name | `⌘-click a function, class or variable in the code to see where it's declared, its type and its code, in a window over the review. ⌘-click inside to go deeper, esc to come back.` | — |
| `uses` | Where it's used | `⌘⇧-click a name to list everywhere it's used: in the diff first, then elsewhere in the PR's files, then the rest of the codebase. Click a use to go there, or to read it right in the window.` | — |
| `keys` | Your own keys | `Bind any action to the keys you like: <help>, then Customize keys, or search "keyboard shortcuts" with ⌘K.` | `Customize keys` |
| `commits` | Review some of a PR's commits | `The commits under review sit in the bar under the top, as 4a16...c2dd. Click them to pick one commit, or everything between two, as a review of its own.` | `Choose commits` (not local) |
| `motion` | Motion: Off, all of it | `Prefer nothing moving? Set Motion to Off in Settings, or search "motion" with ⌘K. It now stops scrolls gliding too, so moving between files is instant.` | `Turn motion off` (unless already off) → `saveSettings({ motion: "off" })` |
(On non-Mac the modifier reads `ctrl`, `ctrl shift`, `ctrl k`.)

### 3.12 Small helpers

**`keepplace.js`** — two pure helpers for re-renders. `replying(el)`: if the focused element is a `textarea` with `data-composer`, `data-rbox` or `data-gedit` inside `el`, returns a function that, after the re-render, refocuses the textarea with the same attribute value and restores caret range and scrollTop; else `null`. A native port needs the equivalent guarantee: a poll or a mark must never steal focus/caret from an open composer, reply box or edit box. `stacked(col, gap)`: given viewers `{ y0, h }` in one column, returns `[viewer, y]` sorted by `y0` where each `y = max(y0, previous y + previous h + gap)` — a file that grows pushes only what it would cover (used by the Diff canvas).

**`onstage.js`** — camera maths for canvases. `nudge(box, stage, pad = 12)` → `{ dx, dy }`: the minimum camera move so `box` is inside `stage` with padding; if the box is larger than the stage its start (left/top) wins. `edgeSpeed(y, lo, hi, zone = 40, slow = 120, max = 1600)`: auto-scroll speed in px/s while a pointer is held within `zone` px of (or past) an edge: `sign · min(max, slow + |past|/zone · 400)`, 0 elsewhere.

**`report.js`** — `report(level, message, detail)` fire-and-forget `POST /api/log` (global) `{ level, message, detail, where: location.pathname }` with `keepalive`; `reportErrors()` hooks uncaught errors and unhandled rejections to it. Server keeps at most ~30 a minute, truncating message to 500, where to 200, detail to 4000 chars; always answers `{ ok: true }` (`server.ts:290-296`).

**`tip.js`** — tooltips for any element with `data-tip` (bold title), `data-tip-more` (second line), `data-tip-key` (key cap): shown below the target (above if no room), centred, max 280px, after **350 ms** hover or keyboard focus — or immediately if another tip was showing within the last **400 ms**; hidden on pointerdown, keydown, scroll, blur.

**`look.js`** — runs before first paint on every page: reads `localStorage["bobby.look"]` `{ theme, palette, motion, font }` and sets `data-palette` / `data-theme` / `data-motion` on `<html>`; loads Google web fonts only when the look needs them; on a review URL fires `GET <review>/api/graph` and `/api/session` early (`window.bobbyBoot`); hides (or removes, `data-av="remove"`) avatar images that fail to load.

## 4. Views

### 4.0 View registry (`public/app/views/index.js:2-9`)

Registry order (this is the switcher order, left to right, and the order `nextView`/`prevView` cycle through):
`[conversation, map, lens, outline, flow, diff]`. `map` is the LLM view (out of scope). Default per-view keys are `Ctrl+1`..`Ctrl+6` in that order (`keys.js:32-37`).

| id | name | hint | available | apart | source |
|---|---|---|---|---|---|
| `conversation` | `Conversation` | `The PR's description, comments, reviews and checks, as on GitHub` | `graph.pr.provider !== "local"` | `true` | `views/conversation.js:131-135` |
| `map` | `Map` | (LLM view, out of scope) | | `true` | `views/map.js` |
| `lens` | `Lens` | `Focus-centred: neighbours only` | always | no | `views/lens.js:74-76` |
| `outline` | `Outline` | `Document outline + reading pane` | always | no | `views/outline.js:63-65` |
| `flow` | `Flow` | `Node-link canvas: relies on ← core → affects` | always | no | `views/flow.js:71-73` |
| `diff` | `Diff` | `A diff viewer per file; edges follow what you're reading` | always | no | `views/diff.js:166-169` |

Only Diff is kept mounted when you switch away (`KEEP`, main.js:157); the others are destroyed and rebuilt.

**`views/layered.js` is not a view.** It is not registered and exports no `{id, name, mount}`; it is the graph-layout function Diff uses to place file viewers. See 4.6.

A view's `mount()` may return, beyond `update`/`destroy`/`hide`: `keys` (action id → handler, consulted before the shell's own handler), `keepOnStage(box)` and `fitViewer(body)` (called by `code.js:306,310`). Diff returns all of them (`diff.js:1037`).

---

### 4.1 Diff (`public/app/views/diff.js`)

One diff viewer per **file**, placed on a pannable/zoomable canvas as a left-to-right graph: each file sits one column right of the files that lead into it. The file you are reading draws labelled edges to related sections in other files; everything else is a faint background line.

#### 4.1.1 Model (`model()`, `diff.js:190-222`)

Built from the index on every `build()`:

- `first`: node id → **first placement in `app.index.walk` order** that shows that node. Only these canonical placements become sections, so a node placed in several cores appears once. `canon(pid) = first.get(app.get(pid)?.pl.node)` maps any placement (including a repeat) to its canonical one (`:206`).
- A file per path: `path = node.kind === "change" ? node.file : node.location.path` (`:196`). File record: `{ path, band, order, sections: [{pid, line}], changed }`.
  - `order` = walk position of the first section seen (`app.index.walkPos.get(pid)`).
  - `changed` = true if any section's node is `kind === "change"`; otherwise the file is "untouched" (dashed border, class `context`).
  - `band` = the band of its **most central** section: the one minimising `|BANDS.indexOf(band) - 2|` (`:200`). It is only a label on the header, not a column.
  - Section `line` = `min(hunk.newStart)` over `app.hunksOf(pid)` for a change node, `node.location.line` for a context node (`:201`). Sections are sorted ascending by `line` (`:205`).
- `rel`: canonical pid → `[{ pid, dir: "up"|"down", label }]`, from `app.graph.edges`: each edge `{from,to,label}` (after `canon` on both ends, dropped if either is missing or both are the same) adds `(from → to, "down")` and `(to → from, "up")`, deduped on `(pid, dir)` (`:208-218`).
- `pairs`: every `down` relation once, `{a, b, label}`, for background edges (`:219-220`).
- `activeFile()` = `fileOf.get(canon(app.focus))` (`:223`); undefined when focus is the end-of-walk / low-signal pseudo-page.

Because the model is built from `app.index.walk`, the global filters (settings `untouched`, `tests`, `generated`) change which files exist; they are part of `buildSig` (below).

#### 4.1.2 Constants

| name | value | meaning | line |
|---|---|---|---|
| `W` | `840` inline, `1280` when `settings.diffLayout === "split"` | viewer width in world px | `:134`, `:246` |
| `GX` | `200` | horizontal gap between columns; column x = `rank * (W + GX)` | `:135`, `:329` |
| `GY` | `64` | vertical gap between viewers in a column; component gap = `GY*2 + TOP` = 162 | `:135`, `:324` |
| `TOP` | `34` | margin above each viewer (group heading sits there); viewer y = `layout.y + TOP` | `:135`, `:329` |
| `FRAME_PAD` | `40` | stage padding when framing | `:270` |
| `MAX_TEXT` | `1.1` | max scale at which code text is drawn; beyond it contents are zoomed back | `:273` |
| `FILL_ZOOM` | `1.1` | code scale in "filled" (focus-mode) viewer | `:698` |
| `BG_CAP` | `300` | above this many `pairs`, background edges collapse to one per file pair | `:473` |
| min viewer cap height | `240` | `capH` floor | `:275` |
| zoom range | min `0.15`; max `max(fitScale(), cam.s)` | `zoomAt` | `:779` |
| overview scale | clamp `[0.2, 1]` | `frame()` at level 0 | `:668` |
| trail length | `100` | history entries kept | `:996`, `:1005` |
| scroll debounce | `90` ms | reading focus after a scroll | `:645`, `:858` |
| quiet window | `700` ms smooth / `200` ms instant | own scrolls not read back as focus | `:411` |
| drag threshold | `4` px (world px for a viewer, screen px for pan) | `:899`, `:911` |
| visible-section threshold | `28` px of a section inside the scroll window | `:445` |
| edge fade-out | `260` ms | `:571` |
| wheel zoom | `k = exp(-deltaY * 0.01)` | `:936` |

Derived: `fitScale() = max(0.3, (stageWidth - 80) / W)` (the scale at which a viewer spans the stage less padding; falls back to stage width 1440); `capH() = round(max(240, (stageHeight - 80) / fitScale()))` (fallback stage height 900) — a viewer is never taller than this, so a full-height viewer framed at `fitScale` has the stage's aspect ratio (`:274-275`).

`BAND_LABEL` (`:133`): `upUnchanged: "relies on · untouched"`, `upChanged: "relies on · changed"`, `core: "core"`, `downChanged: "affects · changed"`, `downUnchanged: "affects · untouched"`.

#### 4.1.3 DOM / layout skeleton (`:172-173`)

```
.dv
  .stage                      (clips; pointer/wheel target)
    .world                    (transform: translate(tx+pan.x, ty+pan.y) scale(s); origin 0 0)
      svg.edges  (g.bg, g.fg, marker #dv-arrow)     z-index 1, under viewers
      .over      (group headings .bhead, edge labels .elbl)
      .fv[data-file=path] ×N  (absolute, translate(x,y), width W, height = measured h)
        .fvh[data-handle=path]   header (drag handle)
        .fvb                     scrolling body; app.renderFile(body, sectionPids)
  .dfocus[hidden]             level 2 only: grid  minmax(180px,260px) | minmax(0,1fr) | minmax(180px,260px), gap 22px, padding 18px 22px
    nav.rail.up | .fv.big | nav.rail.down
```

Empty model → `.world` holds `<div class="empty">Nothing to show</div>` (`:248`).

Viewer chrome: 1px border, radius 4px, shadow; untouched files dashed (`.fv.context`). Header padding `5px 6px 5px 10px`, 12px code font, background `--raised`. Section heading `.sech` is sticky at the top of the body. Code inside viewers is `--code-size - 2px` (line numbers `- 3px`), line-height 1.55, gutter grid `3px 34px 34px 14px 1fr` (inline) / `3px 34px 14px minmax(0,1fr)` per side (split) (`:75-76`, `:125-128`).

**Header contents** (`header(f, exit)`, `:230-239`), left to right:
1. glyph (`change` or `context`)
2. path: directory in normal weight, basename bold; for a renamed file (`files[].status === "renamed"` and `oldPath !== path`) a suffix `← <oldPath>` with title `Renamed from <oldPath>` (`movedFrom`, `:138-141`)
3. band chip: `BAND_LABEL[f.band]` (uppercase via CSS; `core` chip is emphasised)
4. stat: `+A −D` (sum of `app.stat(pid)` over sections; green/red) or the text `untouched`
5. button `Mark viewed` (`data-fviewed`), aria-label `Mark the whole file viewed`, title `Every page of this file, at once · local only`. Shows a ✓ box and turns `--ok` when every section is reviewed.
6. layout toggle (`data-flayout`): glyph `▤` when this file is split (tip `Show this file inline · <layout key> for every file`), `◫` when inline (tip `Show this file split · …`). Handled by the shell (`app.toggleLayout(path)`, `core.js:371-377`): a per-file override held in memory in `app.fileLayout`, dropped when it equals the global setting.
7. only if `fileCount(app, path) > 0`: comments toggle (`data-fcomments`) with a bubble icon and the count; `aria-pressed` = `fileState(app, path) === "open"`; tip `Collapse the comments in this file` / `Show the comments in this file`. Click → `toggleFile(app, path)` (comments.js).
8. `✎` (`data-fnote`): aria `Note on this file`, tip `Private note on this file · only you see it`. Click → `app.noteOnFile(body, path)` (and engages the viewer).
9. canvas: `⤢` (`data-max`), aria `Details`, tip `Details: this file on its own · or double-click the header`. Level 2: `⤡` (`data-exit`), aria `Back to all files`, tip `Back to all files · esc`.

Header tooltips (`data-tip`) appear below the button after a 0.25s hover delay.

#### 4.1.4 Build, measure, lazy rendering

`build()` (`:242-263`): keeps each viewer's `scrollTop` by path, clears the world, rebuilds the model, creates one `.fv` per file and calls **`app.renderFile(body, sectionPids)`** for every file eagerly (DOM is built for all files up front), then `layout()`, then restores scroll positions.

Laziness is CSS-only, not virtualised lists:
- `.fvb { content-visibility: auto; contain-intrinsic-size: auto 300px }` — an off-screen viewer's code is not laid out/painted until near the viewport (`:36`).
- When engaged, viewers that are neither active nor related get `content-visibility: hidden` and a flat `--bg` body (`:37`).
- Only the active viewer and the ones it reaches (`.w-focus`, `.active`) have `overflow: auto`; all others `overflow: hidden` (they still scroll programmatically) (`:41`).
- A native port should virtualise equivalently: fixed viewer height, draw rows only for viewers intersecting the viewport.

`measure(vs)` (`:354-367`): height `v.h = min(capH, natural height)`. To avoid laying out huge files, it first measures one line's height `rowH` from the viewer with the fewest rows (rows = `.ln` count inline, `.srow` count split), then any viewer with `rows * rowH >= capH * 1.2` is assumed "tall" and gets `h = capH` without being measured. Heights are then fixed on the elements.

**Rebuild rules** (`:281-300`, `:800-842`):
- `buildSig` = JSON of settings `["diffLayout","size","font","spacing","palette","untouched","tests","generated"]`. If a `settings` update leaves `buildSig` and the graph object unchanged, only `refresh()` runs.
- `fileSig(path)` = JSON of `[layoutOf(path), drafts on path [id,line,body], notes on path [id,line,body], discussion on path [id,body,resolved], outdated on path (id + "r" if resolved), fileStamp(app,path)]`. `refresh()` re-renders header + body only for files whose sig changed, re-measures only those (`remeasure` → `layout(only)` → `settle()`), and restores their scroll.
- `settle()` (`:371-377`, `keepplace.js:16-23`): a viewer whose height changed stays put; within its column (same `x`), viewers are sorted by `y0` (their laid-out y) and each is placed at `max(y0, bottom of the one above + GY)`. So a file that grows pushes only what is directly below, and they return when it shrinks.
- Stage resize: if `|capH() - builtCap| > 4` all viewers are re-measured, laid out again and re-framed; otherwise just re-framed (`:837-840`). Resize handling is throttled to once per frame.

#### 4.1.5 Graph layout (`layout()`, `:312-347`)

1. File-level edges: for each pair `{a,b}` whose sections are in different files, `fa → fb`. `fileLinks = { prev: Map<file, Set<file>>, next: … }` (used by arrow keys).
2. Files sorted by `BANDS.indexOf(band)` then `order` — the "preferred order" passed to `layered()`.
3. `layered(paths, edges, { h, gap: GY, compGap: GY*2 + TOP })` (4.6) returns `rank` (column) and `y` per path and the list of connected components.
4. Position: `x = rank * (W + GX)`, `y = L.y + TOP`, unless the user dragged the viewer (`placedBy` map, in-memory only, survives rebuilds within the mount). `columns[rank]` = files in that column.
5. One heading (`.bhead`, 11px uppercase, `--faint`) per component at `translate(4px, comp.top)`:
   - unlinked grid component: `not linked to other files`
   - linked: the cores that have a `bands.core` placement in one of its files, up to 3, formatted `core <n> · <title>` joined by `"   ·   "`, plus `"   +<k>"` when more than 3. No heading if none.

#### 4.1.6 Levels

`app.level`: 0 overview, 1 core, 2 page. Diff reinterprets them:

| level | what Diff shows | camera |
|---|---|---|
| 0 | whole canvas. Not engaged (`engage(false)` on entering level 0). | `frame()`: fit bounds of all viewers, scale clamped to `[0.2, 1]`, centred (top-aligned with 40px pad if taller than stage). On a focus change the camera moves only if the focused viewer is not entirely on stage (`track()`, `:688`). |
| 1 | canvas, framed on the active file's viewer. Changed files that have no section in the focused core are dimmed like untouched ones (`:533-539`). | `frame()`: `s = min(fitScale(), (stageH - 80) / v.h)`, viewer centred horizontally; vertically centred, or top at 40px when it doesn't fit. On focus change `track()` keeps the zoom and re-centres on the new viewer. |
| 2 | "Details": `.dfocus` overlay covers the canvas (`dfocus.hidden = app.level !== 2`). Centre: the active file as one big viewer (`header(act, true)` + `renderFile`), full height; left rail `relies on`, right rail `affects`. No edges drawn (`links()` returns `[]`). | none; canvas camera is saved in `beforePage` when entering from <2 and restored on return to level 1 if the active file's viewer centre is still on stage, else `frame()` (`:803-805`, `:833-836`). |

Level 2 with no active file (focus is end-of-walk or the low-signal page): rails are emptied, `.big` gets class `page-only` and the shared **`app.renderPage(big, app.focus)`** is used instead (`:596-601`).

Level 2 rails (`rails()`, `:615-629`): for every section currently visible in the big body, its relations, split by `dir`, deduped by target pid. Card (`button.rc[data-rel=pid]`): glyph (`core` if target band is core, else node kind), target placement title, `✓` if reviewed; second line the target's file path or `in this file`; third line the edge label if any. Empty-state texts: `nothing in view relies on other code` / `nothing in view affects other code`. Rail headings: `relies on`, `affects`. Clicking a card → `app.setFocus(pid)` (same file: scrolls to it; other file: swaps the big viewer). Rails recompute 90 ms after the body scrolls.

Level 2 re-render rule (`:603-612`): the big viewer is rebuilt when the active file changes or the update reason is `comments`, `graph` or `settings`; on a new file it reveals the focused section, otherwise it keeps `scrollTop`.

#### 4.1.7 Focus ↔ scroll

- **Current section**: `.sec[data-pid = canon(app.focus)]` gets class `cur` (3px inset left bar, `--muted`); reviewed sections get `done`; the viewer of the active file gets `active`; a viewer whose sections are all reviewed gets `viewed` (`restyle()`, `:380-393`). `restyle` also sets `app.pageEl` to the reading body so shell actions (`c` comment, `e` expand) act on the file you're in.
- **Scroll → focus** (`readFocus`, `:415-422`): 90 ms after the active viewer's body scrolls (and not inside the quiet window), the focus becomes the **last section whose top is at or above one third of the body's height** (first section if none). It calls `app.setFocus(pid)` with `selfFocus = true` so the view does not scroll or move the camera in response. Only the active file's viewer is read; clicking into another viewer's code or clicking its header (pointerdown, not a button) first reads that viewer's focus (making it active) and engages.
- **Focus → scroll** (`reveal(wanted)`, `:403-413`): scroll key = `"diff1:<canonPid>"` on the canvas, `"diff2:<canonPid>"` at level 2, stored in `app.scrolls` (a shared in-memory Map; written 90 ms after scrolls via `remember`). If a saved scrollTop exists for the key, scroll to it; otherwise, if the section's top is already within the body's visible window less 40px, do nothing; else scroll to `sec.offsetTop - 6`. Smooth only when `wanted` and motion is on (`glide()`: `"smooth"` unless `html[data-motion="off"]`).
- **Follow** (`follow()`, `:577-589`): after focus settles (350 ms if smooth, else 0; also 90 ms after a scroll), every *other* viewer that an edge reaches is scrolled so the related section is in view (`offsetTop - 6`), unless it already is. Never scrolls the active file. Memoised on the list of related pids.
- On external focus change at level <2: `engage(true)`, `reveal(true)`, `track()`, then `follow()` (`:829-832`).

#### 4.1.8 Engagement and weights

`engaged` (`:186-187`) = "you are in a file": set by clicking into a viewer's code, clicking a header, any non-self focus change, `f` fill, `d` fit, file-tree zoom; cleared by a click (not a drag) on the canvas background and by going to level 0. Root gets class `engaged`.

Each viewer has a weight class (`:531-539`):
- `w-focus`: engaged, and it is the active viewer or the far end of a drawn edge. Extra shadow, z-index 3, hand-scrollable.
- `w-semi`: a changed file (and, at level 1, with a section in the focused core). Engaged: opacity .85, no shadow, code hidden (`content-visibility: hidden`).
- `w-none`: untouched files, or changed files outside the focused core at level 1. Opacity .5 (engaged: .6), no shadow; hover → .9.

Wheel routing (`:932-943`): `ctrl`+wheel (trackpad pinch) zooms about the cursor anywhere. When *filled*, wheel scrolls the filled file's body (`delta / cam.s`). When engaged and the cursor is over the active viewer's body, the body scrolls natively. Otherwise the wheel pans the canvas (`pan -= delta`). Safari `gesturechange` and two-finger touch also pan/zoom (`:945-968`).

#### 4.1.9 Edges (`links`, `curve`, `background`, `draw`; `:424-574`)

- **Focused edges** (group `g.fg`, 2px `--muted`, arrowhead, HTML label `.elbl` at the curve midpoint): only at level <2, from each section *visible* in the active viewer (≥28px showing) to each of its relations. When both ends of a relation are visible in the active viewer the `up` duplicate is dropped. Arrow direction is always downstream: `marker-end` for `dir === "down"`, `marker-start` for `up`. Target sections get class `rel` (3px inset left bar, `--line`).
- **Anchors**: y = middle of the section's heading (`.sech`, capped to 40px height), clamped to the viewer's visible box `[bodyOffset + 10, v.h - 10]`; `pin = -1/1` when clamped to top/bottom (section scrolled out).
- **Curve**: cubic Bézier. Different columns: from the facing side edges, control points at the horizontal midpoint; label at midpoint. Same column (`|Δx| < W/2`): leaves and re-enters on the right edge, bulging 70px right; label at `+52px`.
- **Background edges** (group `g.bg`, 1.5px, opacity .16, no arrow/label, each with a 12px transparent hit path carrying an SVG `<title>`): drawn when level ≠ 2 and `settings.edges !== "focus"`; hidden by CSS while engaged (and not recomputed then). For every pair not drawn as focused:
  - both ends unpinned → own line, title `<title a> → <title b>` plus ` · <label>` (backticks stripped);
  - an end pinned → merged with all pairs sharing the same two end keys (pinned end key = `path + pin`), class `merged` (opacity .24), stroke width `1.5 + ln(n)`, title `<n> relationship(s) scrolled ↑ in <file>[, ↓ in <file>]`; skipped if both ends pin to the same border;
  - more than `BG_CAP` pairs → one line per unordered file pair anchored at `viewer.y + 18`, title `<n> relationship(s) between <fileA> and <fileB>` (same-file pairs skipped).
- Past `MAX_TEXT` zoom, `--k = min(1, MAX_TEXT / cam.s)` scales stroke widths, labels and headings back down so they keep screen size; viewer contents get `zoom: var(--clamp)` with the same value, i.e. text never renders larger than 1.1× (`clampText`, `:754-775`). During a live pinch only on-screen viewers are updated per frame, the rest 4 per frame after 160 ms.

#### 4.1.10 Camera modes

State: `cam = {tx, ty, s}`, `pan = {x, y}`; world transform = `translate(tx+pan.x, ty+pan.y) scale(s)` with a CSS transition (`--dur`, `--ease`) that is suppressed while dragging or for 120 ms after wheel/pinch input (class `still`).

- **Pan**: press-drag on the background (4px threshold); wheel as above.
- **Zoom**: `zoomAt(k, px, py)` keeps the point under the cursor fixed; `s ∈ [0.15, max(fitScale(), current)]`.
- **Move a viewer**: drag its header (4px threshold, not on a button); position stored in `placedBy` (memory only), `y0` updated, edges redrawn live. A header click without drag makes it the active file and engages. Double-click on a header (or `⤢`) → `openFocus(path)`: focus the first visible section of that file (or its first section) unless focus is already in that file, then `app.setLevel(2)`.
- **Fill** (`fill()`, action `focus`, default key `f`; `:700-714`): `s = stageWidth / W`, viewer flush top-left, viewer gets class `pinned` (borderless, height `stageHeight / s`, contents `zoom: min(1, FILL_ZOOM / s)`), so the file fills the stage with code at 1.1×. Pressing again (same file, same scale, not panned) restores the previous camera (or just the previous scale + `track()` if you have moved to another file). Any zoom or pan cancels it. While filled, stepping to another file keeps it filled on the new file (`:689`).
- **Fit** (`fit()`, action `fit`, default key `d`; `zoomTo`, `:717-737`): `s = fitScale()`, viewer centred horizontally, top at `FRAME_PAD`; engages. Again (camera unchanged within 1px) returns to the previous camera. `app.zoomToFile(path)` exposes the same for the file tree's double-click; it returns false unless the current view is `diff` and level < 2 (the shell then falls back to `setLevel(2)` after 60 ms, `chrome.js:110`).
- **keepOnStage(box)** (`:787-794`, `onstage.js:3-11`): when typing in a textarea on the canvas (or code.js asks), pan the minimum needed so the composer's thread box is inside the stage with 12px padding; if it doesn't fit, its start stays in view. Skipped at level 2, when filled, or while a camera transition is running.
- **fitViewer(body)** (`:1033-1036`): re-measures that one viewer (called by code.js when a composer opens) so a short file grows to hold it.

#### 4.1.11 Update reasons (`update(reason)`, `:800-842`)

| reason | effect |
|---|---|
| `mount`, `graph`, or `settings` that changed `buildSig`/graph | full `build()`, restyle, reveal, follow, redraw, then `frame()` next frame |
| `settings` (same `buildSig`) | `refresh()` changed files only; at level 2 re-render the big viewer if its file changed |
| `focus` | (level 2: maybe swap big file, reveal) else engage, reveal, track, follow; also records history |
| `level` | refresh, reset big viewer, reveal, follow; level 0 disengages; restore/frame camera as in 4.1.6 |
| `comments` | `refresh()` |
| `marks` | falls through to `restyle()` + redraw only |
| `resize` | see 4.1.4 |
| `resume` | (view was kept alive while hidden; `hide()` stored `{focus, level}`) runs the `settings` path, then `level` or `focus` if they changed while away — never reframes otherwise |

#### 4.1.12 History trail (`:990-1022`)

Per-PR back/forward over files visited, persisted in `localStorage` under `bobby.trail:<owner>/<repo>#<branch ?? number>` as `{ back: [{path,pid}], at: {path,pid} }` (max 100). On load the saved `at` is pushed onto `back`, so the last place is one "back" away. `visit()` runs (microtask) on `focus`/`mount`/`graph`/`resume`: staying in the same file only updates `at.pid`; moving to a new file pushes `at` to `back` and clears `fwd` unless the move was itself a trace. `trace(from, to)` pops entries until one whose file still exists, focuses its remembered pid (or the file's first section if that pid no longer maps to the file), and pushes the current `at` on the other stack.

#### 4.1.13 Other views' reuse (`:144-164`)

- `fileViewer(app, pid)` returns HTML for a single page wrapped as a viewer (`.fvw`): same header minus the comments toggle, with buttons `data-pfile` (Mark viewed), `data-flayout`, `data-pnote`, and `data-pmax` (aria `Details`, tip `Details · <fullScreen key>`), and an empty `.fvb.nbody` for the caller to `renderFile` into.
- `viewerAction(app, ev)` handles those clicks: `app.markFile(path)`, `app.noteOnFile(nbody, path)`, or `app.setLevel(2)`.
- `useViewerCss()` injects Diff's CSS so `.fvw` renders identically.

Shared renderers used by Diff: `app.renderFile(el, pids)` (every viewer and the level-2 viewer), `app.renderPage(el, pid)` (level 2 without a file); from comments.js `bubble`, `fileCount`, `fileState`, `fileStamp`, `toggleFile`; `app.stat(pid)`, `app.hunksOf(pid)`, `app.markFile(path)`, `app.noteOnFile(el, path)`, `app.layoutOf(path)`, `app.corePlacements(core)`, `app.isReviewed(pid)`, `app.scrolls`.

"Mark viewed" semantics (`core.js:226-238`): the file's pages = walk placements (non-repeat) whose node is in that path; the file is read when all are reviewed; `markFile` toggles all of them with one `POST /api/mark { keys, mark: "reviewed" | null }`, optimistic with rollback.

Diff has no `where()`: it is not an `apart` view, so the crumb bar is the shell's standard one. It has no search or filter of its own; the file tree/sidebar and its filter live in the shell (`chrome.js`), and talk to Diff only through `app.setFocus`, `app.zoomToFile` and `app.markFile`.

### 4.2 Conversation

Source: `public/app/views/conversation.js` (389 lines; its CSS is the `STYLE` string at :12-114), data from `src/conversation.ts`, route at `src/server.ts:451-460`.

**Identity** (:130-135): `id: "conversation"`, `name: "Conversation"`, `hint: "The PR's description, comments, reviews and checks, as on GitHub"`, `available: (graph) => graph.pr.provider !== "local"` (hidden for local reviews), `apart: true` (does not show the walk's focus; its URL names no step). It defines **no** `where()` (so no extra crumbs/controls/levels) and no `hide()`. `update(why)` re-renders only for `"settings"` and `"comments"`; `destroy()` stops the timer.

**Data.** Read live, not from the graph:

- `GET /api/conversation` on mount, then every **30 000 ms** while `document.visibilityState === "visible"`; `GET /api/conversation?fresh` after any write. Server caches the result 15 s per session (unless `?fresh`); `404 { error: "A local review has no PR, so no conversation." }`; `502 { error }` when GitHub can't be read. On a failed load with no earlier data the page shows `Couldn't read the conversation: <error>`; before the first answer `Reading the conversation from GitHub…`; a failed refresh keeps the old data silently.

```ts
interface Person { login: string; avatar?: string }
interface Reactable { node?: string; reactions?: { content: string; count: number; mine: boolean }[] }
interface ThreadComment extends Reactable { id: string; author: Person; body: string; html: string; createdAt: string; url: string }
interface Thread { id: string /* GraphQL node id */; path: string; line: number | null; startLine: number | null; side: "LEFT"|"RIGHT";
  resolved: boolean; outdated: boolean; reviewId: string | null; hunk: string /* diffHunk, "@@ … @@" first */; comments: ThreadComment[] }
type TimelineItem =
  | ({ kind: "comment"; id; author: Person; body; html; createdAt; url } & Reactable)
  | ({ kind: "review"; id; author: Person; state: "APPROVED"|"CHANGES_REQUESTED"|"COMMENTED"|"DISMISSED"|"PENDING"; body; html; createdAt; url } & Reactable)  // PENDING reviews are filtered out server-side
  | { kind: "commit"; sha; subject; author: Person; createdAt; url };
interface Check { name: string; workflow?: string; status: "queued"|"running"|"success"|"failure"|"neutral"|"skipped"|"cancelled"; url?; description?; startedAt?; completedAt? }
interface Conversation extends Reactable {   // node/reactions: the description's
  author: Person; body: string; html: string; createdAt: string; url: string; base: string; head: string;  // branch names
  state: "OPEN"|"CLOSED"|"MERGED"; draft: boolean; mergeable: "MERGEABLE"|"CONFLICTING"|"UNKNOWN";
  decision: "APPROVED"|"CHANGES_REQUESTED"|"REVIEW_REQUIRED"|null;
  timeline: TimelineItem[]; threads: Thread[];
  verdicts: { author: Person; state: string }[];   // each reviewer's latest opinionated review
  requested: Person[];                              // requested reviewers/teams not yet reviewed
  checks: Check[]; fetchedAt: number }
```
Limits baked into the GraphQL query: 100 threads, 100 comments per thread, 50 verdicts, 50 review requests, 100 check contexts on the last commit, timeline paged 100 at a time up to 21 pages.

**Layout.** One scrolling page (`.conv`, absolute, fills the view), a centred column `max-width: 880px`, padding `28px 16px 120px`. Top to bottom:

1. **Title**: `<pr.title> #<number>` (h1, 1.7× base size).
2. **Meta row**: state badge `Open` (green) / `Draft` / `Closed` (grey) / `Merged` (accent); author avatar + login; ` wants to merge <head> into <base> · opened <ago>`; right-aligned link `Open on GitHub ↗` (`pr.url`). Before data arrives only the title, author (from `graph.pr.author`) and link show.
3. **Timeline** (`.tl`, a 2 px vertical rail at x=15 px behind the items), items in `createdAt` order:
   - **Description card** (32 px avatar + box): header `<login> opened this <ago>`; body = GitHub's HTML (`ghHtml`) or Bobby's `md()` of `pr.body` before data; empty → italic `No description provided.`; reactions row.
   - **Commits**: consecutive `commit` items are merged into one push: event line `⎔ <logins, comma-joined> added N commit(s) <ago of the last>`, then a list of links (subject, 7-char sha) to each commit's URL.
   - **Issue comment** (`kind: "comment"`): card, header `<login> commented <ago>`, own-comment buttons, `↗` link; body + reactions.
   - **Review** (`kind: "review"`): event line with icon and verb — `APPROVED` `✓` (green) "approved these changes"; `CHANGES_REQUESTED` `±` (red) "requested changes"; `COMMENTED` `◉` "reviewed"; `DISMISSED` `◌` "reviewed (dismissed)" — avatar, login, `<ago>`, `↗`. Under it (indented 44 px): the review body in a box (with reactions) if non-empty, then every thread whose `reviewId` is this review. **A `COMMENTED` review with an empty body and no threads is skipped** (it's a reply made in an existing thread).
   - **Leftover threads** (their review isn't in the timeline, i.e. your pending review): one block `◌ In a review still pending on GitHub` with those threads.
   - **New comment card** (`.newc`): your avatar, header `Add a comment` with a `Review changes…` button on the right (`data-act="submit"`, title "Your drafts on lines, with approve or request changes" → opens the shell's Submit dialog), composer with placeholder `Leave a comment on this PR`, button `Comment`.
4. **Status** (h2 `Status`, one bordered box with three sections):
   - *Reviews*: title by precedence — any `CHANGES_REQUESTED` verdict → `±` red `Changes requested`; `decision === "APPROVED"` or (any approval and decision ≠ `REVIEW_REQUIRED`) → `✓` green `Approved`; `decision === "REVIEW_REQUIRED"` → `●` accent `Review required`; else `◌` `No reviews yet`. Sub-line joined by ` · `: `N approval(s)`, `N requesting changes`, `N waiting`. People list: each verdict `<login> approved | requested changes | reviewed`, each requested reviewer `<login> awaiting review`.
   - *Checks*: `◌ No checks` / `✕ Some checks failed` (any failure) / `● Checks running` (any running or queued) / `✓ All checks passed`. Sub-line counts in the order `failure, running, queued, cancelled, neutral, success, skipped`, worded `N failing`, `N successful`, else `N <status>`. Rows: status glyph (`✓ ✕ ● ○ ⊘ ⊘ ◌` for success, failure, running, queued, skipped, cancelled, neutral), `<workflow> / <name>` (title = description), duration (`Ns` or `Nm Ns` from startedAt/completedAt), `Details` link. Failure/running/queued/cancelled rows are listed; neutral/success/skipped rows go in a `<details>` labelled `N other check(s)` (open by default only when there are no loud rows).
   - *Merge*: `MERGED` → `✓ Merged`; `CLOSED` → `✕ Closed`; `mergeable === "CONFLICTING"` → `! This branch has conflicts` / "Resolve them on GitHub or locally"; `draft` → `◌ Draft` / "Mark it ready for review on GitHub to merge"; `MERGEABLE` → `✓ No conflicts with the base branch`; else `● Checking whether it can merge`.

**Thread block** (`threadHtml`, :177-192).
- Header (click toggles collapse; tooltip `Show this thread` / `Hide this thread`): `path:lines` (monospace, left-truncated via `direction: rtl`), tags `Resolved`, `Outdated`, when collapsed a tag `N comment(s)`, and `View code →` (title "Open this code in the Diff view") only when `app.pidAt(path, line ?? 0)` finds a page.
- Collapsed by default when `resolved || outdated`; the user's choice per thread is kept in a Map while the view is mounted.
- **Code excerpt** (`codeOf`, :160-175) from `thread.hunk`: parse the `@@ -o +n` header, number the rows, keep the last `max(4, min(marked, 20))` rows where `marked = line - startLine + 1` for a range, else 1; the last `marked` rows are highlighted (`on`). Columns: old no., new no., sign (`+`, `−`, blank), syntax-highlighted code (`hlBlock`/`langOf` from code.js). If rows were cut **and** `marked > 20`: a line `N more lines above`. The header's line label uses the numbers shown in the excerpt (as they were when written); fallback `startLine–line` from the thread.
- Comments: 24 px avatar, `<login> <ago> ↗`, own-comment buttons, body. A body with `` ```suggestion `` on a `RIGHT` thread whose current lines are known from the diff is rendered with Bobby's before/after suggestion block instead of GitHub's HTML. Reactions row under each.
- Footer: `Reply…` (only if the thread has a first comment) and `Resolve conversation` / `Unresolve conversation`. With the reply box open: composer (placeholder `Reply…`, buttons `Cancel`, `Reply`).

**Composers** (:153-156). Textarea + hint `Markdown · ⌘+enter posts` (`ctrl+enter` off macOS; edit boxes say `⌘+enter saves`), replaced by the red error text after a failed post. Draft text per composer key (`"new"`, `"r:<first comment id>"`, `"e:<kind>:<id>"`) is kept in memory while mounted. **A re-render never happens while a textarea in the view has focus**; it is deferred until focus leaves.

**Interactions and requests** (all through `api()`, so prefixed `/r/<owner>/<repo>/<number>`):

| action | request | then |
|---|---|---|
| `Comment` (new) / `⌘↵` | `POST /api/conversation/comment` `{ body }` → `{ ok: true, url }` or `400 { ok:false, error }` (`"Nothing to post"`, local review, gh error). Server posts to `repos/{o}/{r}/issues/{n}/comments`. | button reads `Posting…`; on error the text is kept and the error shown in the composer; on success `load(true)` (`?fresh`) |
| `Reply` / `⌘↵` | `POST /api/conversation/reply` `{ body, to: "<first comment id of the thread>" }` → same shape | same; reply box closes. `Esc` closes a reply box only when it's empty; `Cancel` discards |
| `Resolve conversation` / `Unresolve conversation` | `POST /api/thread` `{ thread: "<thread node id>", resolved: boolean }` → `{ ok: true, comments: GDiscussion[], outdated: GOutdated[] }`; `403`/`400 { ok:false, error }` | sets `app.graph.discussion` / `app.graph.outdated` from the answer, clears the thread's own collapse choice (so a resolved one collapses), `load(true)`. Failure: toast `Couldn't resolve it: …` / `Couldn't unresolve it: …` (8 s) |
| `Edit` → `Save` / `⌘↵` (own comments; `Esc` cancels) | `POST /api/posted/edit` `{ kind: "issue" | "review", id, body }` → `{ ok: true, comments, outdated }` | for `review` kind also updates `graph.discussion`/`outdated` and emits `"comments"`; `load(true)`. Failure shows in the edit box |
| `Delete` → `Delete it? Click again` (confirmation expires after 4000 ms) | `POST /api/posted/delete` `{ kind, id }` → same | same; failure toast `Couldn't delete it: …` (8 s) |
| reaction chip / picker | `POST /api/react` `{ subject: node, content, on }` → `{ ok: true, reactions }` | replaces `reactions` on the matching object (description, timeline item, or thread comment) and re-renders |
| `View code →` | none | `app.setFocus(pid, { level: 1 })` then `app.switchView("diff")` |
| `Review changes…` | none | shell's Submit dialog |

"Own" = `app.me.login === comment.author.login`. Edit keys: issue comments `issue:<id>`, review comments `review:<id>`.

**Arriving at a thread.** Other code sets `app.convTarget = <first comment id of a thread>` before switching here (outdated-thread buttons above files, and `N` on an outdated unresolved thread). After a load, the thread whose first comment has that id is un-collapsed and scrolled to centre; `convTarget` is cleared.

**Keys.** The view exports `keys: { next, prev, down, up }`: `j`/`k` (and down/up) step between `[data-item]` blocks (description, each comment card, each review, the comment box), scrolling the item's top to 8 px below the view's top.

**Shared code used**: `ago`, `ghHtml`, `md`, `newLines` (comments.js); `reactionsHtml`, `reactionClick` (reactions.js); `hlBlock`, `langOf` (code.js); `MOD` (palette.js); `injectCss` (views/flow.js); avatars via `GET /api/avatar?u=<url or login>`. It does not use `renderPage` / `renderNode` / `renderFile`.

### 4.3 Flow

`public/app/views/flow.js`. `id: "flow"`, `name: "Flow"`, `hint: "Node-link canvas: relies on ← core → affects"` (flow.js:71-73). A pannable/zoomable canvas ("stage" → transformed "world") holding absolutely positioned cards and one SVG of edges; at level 2 a code pane appears under it.

**Helpers used from core.js** (same for 4.4, 4.5):
- `app.get(pid)` → `{ pl, core, ci }` (core.js:135); `app.canonical(pid)` = `pl.repeatOf ?? pid` (136); `app.nodeOf(pid)`; `app.band(core, band)` = that band's placements minus those hidden by the hide switches (`hide.untouched` drops `upUnchanged`/`downUnchanged`, `hide.tests`, `hide.generated`, core.js:99-106); `app.coreShown(c)` = any band non-empty; `app.corePlacements(c)` = all bands concatenated in `BANDS` order (157-159).
- `app.edgesOf(coreId)` = edges of that core whose both ends are shown; `app.neighbours(pid)` = `{ up: edges with to === pid, down: edges with from === pid }` (143-149).
- `app.stat(pid)` = `{ a, d }` count of `+` / `-` lines in the placement's hunks (150-154).
- `app.index.walk` = `graph.walk` filtered by shown + `"@low"` (`LOW`, if `graph.lowSignal.length`) + `"@done"` (`DONE`) (core.js:108, 11-12). `app.index.walkPos` = id → index.
- `app.progress()` = `{ done, total, mins }`; pages = walk minus DONE; `mins = round(Σ over unreviewed (12 + (a+d)·1.1) s / 60)` (245-250).
- `app.coreLevels(core)`: Map placement id → dependency level: core band = 0; propagate along edges (`to` gets `from+1` unless `to` is an up band; `from` gets `to−1` if `from` is an up band); unlinked fall back to `{ upUnchanged: -2, upChanged: -1, core: 0, downChanged: 1, downUnchanged: 2 }` (193-213).
- `app.layoutOf(path)` = per-file override or `settings.diffLayout` (`"split"` / `"inline"`) (371).
- `app.keepScroll(el, pid, level)`: restores and tracks `scrollTop` per key `"<level>:<canonical pid>"` (182-190). `app.keepTyping(el)` (main.js:120): call before replacing DOM that holds a composer; returns a function to call after.
- `setFocus(pid, { level })` canonicalises the id, emits `"level"` then `"focus"`; `setLevel` clamps 0..2 (285-308).
- `BAND_TEXT` (core.js:3-9): `"Relies on · untouched"`, `"Relies on · changed"`, `"Core change"`, `"Affects · changed"`, `"Affects · untouched"`.
- Theme: `--dur: 320ms`, `--ease: cubic-bezier(.2,.7,.2,1)`; `[data-motion="off"]` sets `--dur: 0ms` (theme.css:12-13,185). Glyphs (theme.css:301-307): `.glyph` 9×9 circle; `.change` filled `--muted`; `.context` hollow 1.5px `--muted` ring; `.core` 8×8 square rotated 45° filled `--signal` (diamond). `.status` 12px `--faint`; `.status.flag` `--risk`; `.riskdot` 7×7 circle `--risk`.

#### Constants (flow.js:63-68, 144, 459)

| name | value | meaning |
|---|---|---|
| `MAX_GROUPS` | 15 | max concerns (module groups) |
| `GUTTER` | 90 | horizontal gap between columns |
| `PAD` | 40 | stage padding used by the camera |
| `GAP_Y` | 12 | gap after a non-empty row (empty row: `GAP_Y*2` = 24) |
| `CORE_GAP` | 80 | gap before/after the low-signal card |
| `HEAD` | 40 | declared, unused |
| `MAX_COL` | 5 | neighbours sized "near"; children kept before folding |
| `SIZES` | `focus [290,172]`, `near [250,100]`, `far [230,38]`, `agg [230,34]` | card w,h |
| PR card | `PRW 300 × PRH 96` | |
| concern card | `GW 270 × GH 64` | |
| low-signal card | 260 × 38 | |
| body card width | `bodyW` = 1280 if `app.layoutOf(path) === "split"` else 840 (line 67) | focused card with code |
| `bodyH` | initial 420, then measured `offsetHeight` | |
| top margin | 20 | first row y |
| `FILL_ZOOM` | 1.1 | content scale in fill mode |
| `BAND_CHIP` | `"relies on · untouched"`, `"relies on · changed"`, `"core"`, `"affects · changed"`, `"affects · untouched"` | chip + tooltip text |

#### Layout algorithm (`layout()`, flow.js:87-243)

1. `fid` = canonical focus (if it's a real placement). `cores` = cores with `coreShown`.
2. **Concerns** (group cores by module, lines 101-129): a core's file = file of its first `core`-band placement (else first placement); `change` node → `node.file`, `context` → `node.location.path`. Split into directory parts (file name dropped). `common` = length of the directory prefix shared by all cores. Group depth `depthG` = the deepest `d ≥ common+1` for which distinct `parts.slice(0,d).join("/")` keys ≤ `MAX_GROUPS` (stops at the first depth that exceeds; minimum `common+1` even if that exceeds). Key `"."` for empty. A core that is alone in its module and has `repeatOf` links to other cores (count of placements whose `repeatOf` lives in another core, counted both ways) joins the module it shares the most links with. Groups sorted by core count desc, then by first core's order in `graph.cores`. Each group: `{ id, cores, roots: core-band placement ids, ids: canonical ids of all placements }`.
3. `openG` = module of the focus's core when `app.level > 0`, else none (at Overview only PR + concern cards are drawn).
4. **Sizes** (133-136): `near` = first `MAX_COL` up-neighbours' `from` + first `MAX_COL` down-neighbours' `to`. `sizeOf(pl)`: `"far"` if `pl.repeatOf` or `level === 0`; `"focus"` if `pl.id === fid`; `"near"` if in `near`; else `"far"`. The focus card at **level 1 only** carries its code ("body"): dims `[bodyW, bodyH]`.
5. **Cells on rows**: every card has a row index and x; row height = max card height in the row.
   - PR card: row 0, x 0.
   - Concern cards: x = `PRW + GUTTER` (390). One row each for closed ones; edge `pr → grp`.
   - Open concern: lanes left to right: `x2 = gx + GW + GUTTER` (upUnchanged lane, width `w2` = widest card in it), `x1 = x2 + (w2 ? w2+GUTTER : 0)` (upChanged lane, width `w1`), `rootX = x1 + (w1 ? w1+GUTTER : 0)`. Lane cards are right-aligned in their lane (`x = lx + laneW − w`).
   - Per core in the concern (156-212): build tree. For each non-core placement: **up** bands → `feeds[pl] = to` of the first edge with `from === pl` whose `to` is in this core, else first root. **down** bands → `parent[pl] = from` of the first edge with `to === pl` whose `from` is in the core, not an up placement and not itself; else first root (skip if no root). Children sorted by placement order.
   - **Folding** (`shownKids`, 171-180): if a parent has more than `MAX_COL + 1` (6) children and its key `k:<coreId>:<parentId>` isn't in `expanded`: keep children on the path focus→root or in `near`, plus the first `max(0, MAX_COL − must.length)` others; the rest collapse into one agg cell `+N more` placed after the kept children.
   - **Pre-order placement** (`place`, 182-196): root at `(rootX, row)`, depth 0; child x = `parent.x + parent.w + GUTTER`; first child shares the parent's row, each further child starts at `last + 1` where `last` = last row used by previous siblings' subtrees. Already-placed ids are skipped. Edge `parent → child`; edge `grp → root`. Each further root starts at `last + 1`.
   - Lanes (200-210): for `upChanged` (depth −1) then `upUnchanged` (depth −2): each card's row = `max(row of what it feeds, next free row in lane)`; free row starts at the core's top row; edge `pl → feeds`.
   - After each core: `row = last + 2` (one spare row).
6. Rows → y: `y[0] = 20`, each next `+= rowHeight + (rowHeight ? 12 : 24)`. Low-signal card (only if `graph.lowSignal.length`) at `x 0, y = acc + 80`, size `near` when `app.focus === "@low"` else `far` (dims always 260×38).
7. World size: `width = max(400, max(x+w))`, `height = y`.
8. **Edges**: cubic bezier from the source's right-middle to the target's left-middle: `M x1,y1 C mx,y1 mx,y2 x2,y2` with `mx = (x1+x2)/2` (356-358). Classes: `hot` when `level > 0` and either end is the focus (stroke `--muted`, 2px); `dim` for PR→closed concern when `level > 0` (opacity .35); `rep` when the target is a repeat placement (dash `4 4`). Default stroke `--line` 1.5px. No arrowheads, no edge labels (the relationship `label` is not drawn in Flow).

#### Cards (`card()`, flow.js:245-274)

- **PR card** (`.card.pr`): title `graph.intent` (2-line clamp), meta `"${done}/${total} reviewed · ${cores.length} core changes"`. Click → `setLevel(0)`.
- **Concern** (`.card.grp`): core glyph, name = last two segments of group id, `<small>` `"N change"`/`"N changes"`; meta `"<lead root title> +<N-1> · done/pages reviewed"` (the `+N` only when >1 core) where pages = walk entries whose canonical id is in the group. Classes: `open` (it's `openG`), `cur` (level 0 and the focus is in it), `done` (all pages reviewed; opacity .55). `open`/`cur` border `--signal`. Tooltip = root titles joined by `" · "`.
- **Agg**: `"+${n} more"`, dashed; click adds key to `expanded` and re-lays out.
- **Low-signal**: context glyph, `"Low-signal changes"`, `"✓"` when reviewed; `data-go="@low"`.
- **Placement card**: title row = glyph (`core` for core band else node kind) + `pl.title` + status + chip. Status in order: `riskdot` (title `"high risk"`) only when `pl.risk === "high"`; `⚑` when flagged; `✓` when reviewed; `↺` when `pl.repeatOf`. Chip (only `focus`/`near` size and not the body card): `"core ${ci+1}"` for a tree root, else `BAND_CHIP[pl.band]`. `focus`/`near` add `pl.why` (2-line clamp; 4 lines on focus) and meta: context → `"path:line"`, change → `"file · +a −d"`. `far` cards are title only. The body card replaces meta with `fileViewer(app, pl.id)` (diff.js:144; header with path, band label, +/−, "Mark viewed", layout toggle ▤/◫, note ✎, details ⤢, then `.nbody`).
- Classes: node kind (`context` → dashed border); `core` (border `--signal` 45% mix); `focus` (2px border, shadow, padding 12/16, title 15px/600); `done` (opacity .5, except focus); `rep` (opacity .45, dotted border); `other` (not current & level>0; opacity .32 — effectively unused since every placed item is `current: true`); `aside` (size far at level 1; opacity .55); `withbody`; `pinned` (fill mode). Tooltip: `"${BAND_CHIP[band]} · ${why}"`.
- Elements are keyed (placement id, `agg:<key>`, `grp:<id>`, `pr`, `low`) and reused so position/size changes animate via CSS transitions on `transform`, `width`, `height`, `opacity` (`--dur`). The body card doesn't animate width/height (measured).

#### Levels

- **0 Overview**: PR card + concern cards only (+ low-signal). All sizes `far`. Camera: `s = clamp((sw − 80)/L.width, 0.4, 1.5)`, anchored top-left (`tx = PAD − box.x·s`, `ty = PAD − box.y·s`, box = `{x:-20, y:-10, w:L.width, h:L.height}`).
- **1 Core**: focus's concern opened; the focus card shows its code inline: `app.renderFile(nbody, [app.focus])`, `app.pageEl = nbody`, `app.keepScroll(nbody)`. `.nbody` max-height `--viewer-h` = `max(200, round((sh − 80)/s − 150))` with `s = (sw − 80)/bodyW` (`sizeViewer`, 323-326; default 560px). After render, if the card's measured height differs from `bodyH` by >2px, layout runs again in the same frame. Camera: scale `min((sw−80)/card.w, (sh−80)/card.h)`, card centred.
- **2 Page**: root gets class `paged`: grid rows `var(--rail, 220px) 1fr`; the canvas becomes a 220px rail on top, `.pane` below shows `app.renderPage(pane, app.focus)` (+ `keepScroll` when the page changed). No panning/zooming/wheel handling at level 2. The focus card is `focus` size without body. Camera frames focus + its graph predecessors/successors: box padded 20 x / 16 y, scale clamped to [0.3, 0.9], vertically centred, left-aligned (`tx = PAD − box.x·s`).
- Level 1 without a body (focus is `@low`/`@done` or not a placement): same framing as level 2 but scale in [0.6, 1].

#### Camera rules (flow.js:82, 290-337)

- `view = { tx, ty, s }` applied as `translate(tx,ty) scale(s)` with transform-origin 0 0, animated by `--dur` (no transition while `.dragging`).
- `mine` flag: once the user pans/zooms, auto-framing stops until `reason` is `"focus"` or `"graph"`, or the level changes.
- Level change: entering 2 from <2 saves `{view, mine}` in `beforePage`; returning 2→1 restores that view and sets `mine = true`; other level changes reset `mine = false`.
- Camera is applied in `requestAnimationFrame` after each update.

#### `update(reason)` (flow.js:329-372)

Always: `sizeViewer()`, toggle `paged`, `layout()`, `placeAll`, redraw edges, camera.
- `"level"`: camera save/restore as above.
- `"focus"`, `"graph"`: `mine = false` (reframe).
- `"marks"`, `"comments"`: the body card's `.nbody` is re-rendered with its `scrollTop` preserved; at level 2, `"marks"` on the same page re-renders the pane without `keepScroll`.
- `"measure"` (internal, from ResizeObservers on the stage and on the body card, threshold 2px): re-layout without re-rendering code.
- `"expand"` (internal): after an agg click.
- Any other reason (`"settings"`, `"resize"`, `"resume"`, `"mount"`): full pass, body re-rendered.
- Fill mode ends automatically if level ≠ 1 or no body card.

#### Interactions

- **Click** (396-410): viewer header buttons first (`viewerAction`: `data-pfile` → `app.markFile(path)`, `data-pnote` → `app.noteOnFile(nbody, path)`, `data-pmax` → `setLevel(2)`; `data-flayout` is handled globally in chrome.js:663 → `app.toggleLayout(path)`). Clicks inside `.fvw` (code) or after a drag are ignored. Then: agg → expand; PR card → `setLevel(0)`; concern → `setFocus(first unreviewed root ?? first root, { level: 1 })`; placement card: if it's the focus (and not a repeat) → `setLevel(level + 1)`; else `setFocus(id, { level: level === 0 ? 1 : level })` (a repeat card focuses its original via `canonical`).
- **Drag to pan** (411-428): pointerdown on the stage (not at level 2, not inside `.fvw`); starts after 4px movement; sets `mine`, exits fill mode. Cursor `grab`.
- **Wheel** (438-456), not at level 2: with `ctrlKey` (pinch) zoom about the pointer: `k = exp(−deltaY·0.01)`, `s = clamp(view.s·k, 0.15, max(2, view.s))`. Otherwise pan by `−deltaX, −deltaY`, unless the pointer is over `.nbody` (code scrolls natively). In fill mode the wheel scrolls the focus card's `.nbody` by `delta / view.s`. Transition class `dragging` removed 120 ms after the last wheel event.
- **Typing** (`keepOnStage`, 430-437): on textarea input the camera nudges by the minimum to keep the comment thread box inside the stage with 12px padding (onstage.js `nudge`); sets `mine`.
- No double-click or hover behaviour beyond CSS hover border and `title` tooltips.
- **Fill** (`focus` action, 459-483): toggles. If not at level 1 with a body, `setLevel(1)` then retry after 60 ms. Fill: camera `s = sw / card.w`, `tx = −x·s`, `ty = −y·s`; card height `sh / s`; card gets `pinned` (no border/radius/shadow, z-index 6) and CSS var `--fill = min(1, 1.1 / s)` applied as `zoom` on its children; `.nbody` max-height none. Unfill restores the previous `view`/`mine` when toggled by key; pan/zoom exits without restoring.

#### Keys (view `keys` object, dispatched by action id from main.js:394-400)

- `left`/`right`/`up`/`down` → `move(dc, dr)` (492-512):
  - On a concern card at Overview: `right` enters it (`enter(g, 1)` = focus its first unreviewed root at level 1).
  - `up`/`down`: previous/next placement card with the same `depth`, sorted by y then x.
  - `right`: `feeds[f]` (if focus is a relied-on card) else first shown child.
  - `left`: `parent[f]`, else the first up card that feeds `f`. If none: `setLevel(level − 1)` when level > 0 (never sideways).
  - No tree target for right/up/down: nearest card (placement or other concern) in that direction by centre, score `along + 3·across`, requiring `along > 1`; a concern is entered at the current level (at level 0 just focused).
- `focus` → fill toggle. `fullScreen` → `setLevel(level === 2 ? 1 : 2)`. `zoomOut` → unfill (restoring camera) if filled, else `setLevel(level − 1)`.

Returned handle: `{ update, keys, keepOnStage, destroy }` (destroy disconnects observers and window listeners).

---

### 4.4 Outline

`public/app/views/outline.js`. `id: "outline"`, `name: "Outline"`, `hint: "Document outline + reading pane"` (63-65).

**Layout**: two columns, `grid-template-columns: minmax(300px, 380px) 1fr`: left `nav.rail` (aria-label `"Change tree"`, `--surface` background, padding `14px 10px 60px`), right `.doc` reading pane; both scroll independently. Fill mode (`.filled`) hides the rail. `MAX_KIDS = 6` (line 60). `BAND_CHIP` is the same lowercase table as Flow (line 6).

#### Rail (`renderRail`, 98-137) — same at every level

One block per shown core, then a low-signal row.
- **Core header** (`button.ch`, grid `26px 1fr auto`): number `String(ci+1).padStart(2,"0")`, `c.title` (ellipsis), `"${done}/${items.length}"` where items = walk entries in that core. When the core is **not open**: a dot row, one 6px dot per walk item, filled (`--muted`) when reviewed.
- A core is **open** only when it is the focus's core **and `app.level > 0`**. At level 0 every core is closed.
- **Tree of the open core** (`treeOf`, 76-96): each non-core placement gets one parent: up bands → `to` of the first edge with `from === pl`; down bands → `from` of the first edge with `to === pl`; the edge `label` becomes `via`. Parent must be a different placement in this core. Children sorted by placement order; depth-first rows from every parentless placement in `corePlacements` order (so order is upUnchanged, upChanged, core, … roots), then anything left (cycles) at depth 0. Note: relied-on code nests *under* what it feeds, so both "relies on" and "affects" are children of the core change.
- **Folding** (109-122): per parent and per direction (`up` children / `down` children separately), if the list is longer than `MAX_KIDS + 1` (7) and key `${coreId}:${parentId}:${up|down}` isn't expanded, and the focus isn't under any of the items after the first 6: hide those (with their subtrees) and emit one `button.more` `"+${n} more"` at the position of the last hidden row.
- **Row** (`button.row`, 13px code font, left padding `14px + depth·18px`; `.sub` rows draw an elbow connector 9px wide at `left = depth·18px`): glyph, `pl.title`, `via` label (only when non-empty and different from the previous row's), band chip `BAND_CHIP[band]` (only when the band differs from the previous row's), then `riskdot` (high risk), `⚑` (flagged), `✓` (reviewed), `↺` (repeat). Classes `cur` (focus: `--signal-soft` background + 3px inset `--signal` bar), `done` (title `--faint`), `rep` (opacity .5). Tooltip `"${BAND_CHIP[band]} · ${why}"`.
- **Low-signal row** (if `graph.lowSignal.length`): context glyph, `"Low-signal changes"`, `✓` when reviewed.
- After render the current row is scrolled into view (`block: "nearest"`).

#### Reading pane by level

- **Level 0** (also when focus is `@done` or `@low` at level <2) — `overviewDoc` (139-149): eyebrow `"What this PR does"`, `<h1>` `graph.intent`, lede `"${n} core change(s) · ${done}/${total} reviewed · about ${mins} min left. Press <zoomIn key> to open the highlighted one."` (the `· about N min left` part only when `mins` > 0), then one `<section>` card per shown core: `"${ci+1} · ${c.title}"`, right-aligned `"done/items"`, `c.summary`; the focus's core has class `cur` (border `--signal`).
- **Level 1** — `coreDoc` (151-160): eyebrow `"Core ${ci+1} of ${cores.length}"`, `<h1>` `c.title`, lede `c.summary`, optional `<p class="hook">` `c.hook` with backtick spans turned into `<code>` (`inline`, core.js:48). Then per non-empty band in `BANDS` order: heading `BAND_TEXT[b]` (uppercase 11px) and one `.step` per placement: glyph, bold `pl.title` + `" ✓"` if reviewed + `" ↺"` if repeat, `pl.why`. **Only the focused step** embeds `fileViewer(app, pl.id)` and gets `app.renderFile(nbody, [app.focus])`; `app.pageEl = nbody`. The viewer grows with its code (no inner max-height here; the story scrolls).
- **Level 2**: `app.renderPage(doc, app.focus)`; `app.keepScroll(doc)` when the doc key changed.
- Story padding `24px 28px 80px`; prose max-width `65ch`; h1 `1.9 × --size`.

#### `update(reason)` (162-183)

Rail is always rebuilt. Doc key = `"${level}:${level === 2 ? focus : coreId ?? focus}"`.
- Level 2: re-render the page every time; restore scroll only when the key changed.
- Level 0/1: `app.pageEl = null`; rebuild story HTML wrapped in `app.keepTyping(doc)` (preserves an open composer). If the key changed → `scrollTop = 0`. If key changed or reason is `"focus"`, `"level"` or `"graph"` → scroll the current step to the top (`behavior` smooth unless motion off). Otherwise (`"marks"`, `"comments"`, `"settings"`, …) keep the previous `scrollTop`.
- Leaving a level-2 page clears `doc._scrollKey` so story scrolling isn't recorded as the page's.

#### Interactions (185-195)

- Viewer header buttons via `viewerAction`; clicks inside `.fvw` or `.node` otherwise ignored.
- `.more` → expand. Core header / overview section (`data-core`) → `setFocus(first unreviewed walk item of that core ?? first, { level: 1 })`.
- Step (`data-open`) → `setFocus(id, { level: 2 })` (note: clicking any step, including the current one outside its viewer, opens the page).
- Rail row (`data-go`) → `setFocus(id, { level: max(1, level) })`.

#### Keys (198-216)

- `up`/`down`: previous/next `.row[data-go]` in rail DOM order (so includes the low-signal row; hidden/folded rows skipped), `setFocus(to, { level: max(1, level) })`. Requires the focus to be a real placement.
- `right`: first child in the tree; `left`: parent. Same level rule.
- `focus`: toggle `filled` (pane takes full width). `fullScreen`: level 2 ⇄ 1. `zoomOut`: leave fill if filled, else `setLevel(level − 1)`.

---

### 4.5 Lens

`public/app/views/lens.js`. `id: "lens"`, `name: "Lens"`, `hint: "Focus-centred: neighbours only"` (74-76). Ego-centric: the focus in the centre, direct up-neighbours left, direct down-neighbours right, nothing else from the graph. The whole root is rebuilt on every update (no element reuse).

#### Level 0 (or focus not a placement at level < 2) — `planets` (90-97)

Scrolling `.grid` (padding `30px 40px 60px`): intent block (`<small>` `"What this PR does"` + `graph.intent`, max 70ch, centred) and a responsive grid of core cards (`repeat(auto-fill, minmax(260px, 1fr))`, gap 14, max-width 1100): number `ci+1`, `c.title`, `c.summary` (2-line clamp), dots (7px, one per walk item of the core, filled when reviewed). The focus's core has class `cur` (border `--muted`) and is scrolled into view. `app.pageEl = null`. If the focus isn't a placement (`@low`/`@done`) **and** level is 2: just a `.pane` with `app.renderPage`.

#### Levels 1 and 2 — `ring` (99-124)

Grid of three columns `1fr minmax(320px, 420px) 1fr`, gap `0 90px`, padding `30px 40px 20px`, vertically centred. At level 1 (`.ring.wide`): `minmax(200px,1fr) minmax(480px,760px) minmax(200px,1fr)`, gap `0 88px`, top-aligned, sides offset 40px down. At level 2 (`.lens.paged`): rows `auto 1fr`; ring padding `14px 40px 12px`, gap `0 60px`, bottom border; a `.pane` below.

- **Left side**: heading `"relies on"`; one neighbour card per `neighbours.up` edge (the edge's `from`), right-aligned; empty → `"nothing upstream in this core"`.
- **Right side**: heading `"affects"`; one per `neighbours.down` edge (`to`); empty → `"nothing downstream in this core"`.
- **Neighbour card** (`button.nb`, width `min(100%, 320px)`, 83-88): glyph, `pl.title`, `riskdot` (high), `✓` (reviewed), `↺` (repeat); `pl.why` 2-line clamp (hidden at level 2). `context` kind → dashed border; reviewed → opacity .55. No flag marker here. Carries the edge label in `data-edge`.
- **Centre**: heading `"${BAND_TEXT[band]} · core ${ci+1}/${cores.length}"`; focus card (2px border, radius 4, padding `18px 22px`, shadow; dashed when context): glyph + `pl.title` + `" ✓"` if reviewed; `pl.why`; then at **level 1** a `.nbody` (max-height `calc(100vh − 330px)`, scrolls) filled by **`app.renderNode(nbody, app.focus)`** (comments + code only; the only view using `renderNode`); at **level 2** a meta line instead: context → `"path:line · untouched"`, change → `"file · +a −d"`, and the card is compact (padding `10px 16px`, no why, no shadow).
- **Orbit** (full-width row under the ring, centred, margin-top 28px / 12px paged): label = `core.title`, then one 9px dot per placement of the core in band order, with a 1×12px separator after each non-empty band except the last. Dot: filled for `change`/core, hollow for context; `cur` (`--signal`) when it is the focus; `done` (opacity .35) when its canonical target is reviewed; `data-go` = canonical id; tooltip `"${BAND_TEXT[band]}: ${title}"`.
- **Connectors** (`wire`, 126-150): measured from the DOM after render (rAF): for each left card a cubic bezier from its right-middle to the focus card's left-middle; for each right card from the focus's right-middle to the card's left-middle; `M x1,y1 C mx,y1 mx,y2 x2,y2`, stroke `--muted` 1.5px opacity .7. **Edge labels** (`.elbl`, 11.5px, `--bg` backdrop, centred at `(mx, (y1+y2)/2)`, `max-width = max(48, |x2−x1| − 8)` px, wraps) shown for edges with a `label` when level < 2. Rewired on ResizeObserver of the focus card, on `update("resize")` (which only calls `wire()`), and again 340 ms after a slide.
- **Slide animation**: on `reason === "focus"` with a previous focus: class `slide-l` (enter from +60px, opacity .2) if the new focus was on the previous right side, `slide-r` (from −60px) if on the left; duration `--dur`.
- Level 2: `.pane` gets `app.renderPage(pane, app.focus)`.
- After render: `app.keepScroll(codeEl)`; on `"marks"`/`"comments"` the previous `scrollTop` of the pane/nbody is put back. Rebuild is wrapped in `app.keepTyping(root)`.

#### Fill mode (`.lens.filled`, CSS 54-58)

Level 1 only (`filled` resets whenever level ≠ 1). Sides, orbit, connectors, labels and the centre heading are hidden; the focus card fills the stage (no border/radius/shadow, padding `12px 16px`), `.nbody` flexes with no max-height. `fill()`: if not at level 1, `setLevel(1)` and retry after 60 ms; else toggle.

#### Interactions (190-197)

- Clicks inside `.node` (code) ignored.
- Core card (`data-core`) → `setFocus(first unreviewed walk item of that core ?? first, { level: 1 })`.
- Focus card (`data-open`) → `setLevel(2)` (anywhere on the card outside code; cursor pointer).
- Neighbour card or orbit dot (`data-go`) → `app.setFocus(id)` (level unchanged).

#### Keys (199-234)

- At level 0 all four arrows switch core: `left`/`up` → `switchCore(-1)`, `right`/`down` → `switchCore(1)`: the previous/next core (from the focus's `ci`) whose first core-band placement (else first placement in the walk) is in `walkPos`; focus it (level unchanged, stays 0).
- Level > 0:
  - `right`/`left`: first `neighbours.down[0].to` / `neighbours.up[0].from`; if no edge, the first placement (in `corePlacements` order, in the walk) whose `coreLevels` value is `current ± 1`.
  - `up`/`down`: previous/next placement with the same `coreLevels` value (in `corePlacements` order, walk members only). When none and the current level is 0 (a core change), `switchCore(±1)`.
- `focus` → fill toggle. `fullScreen` → level 2 ⇄ 1. `zoomOut` → leave fill if filled, else `setLevel(level − 1)`.

Returned handle: `{ update: r => r === "resize" ? wire() : update(r), keys, destroy }`.

### 4.6 Layered (`public/app/views/layered.js`) — a layout helper, not a view

`layered(ids, edges, { h, gap, compGap, wrap = 3 }) → { rank: Map<id, column>, y: Map<id, top>, comps: [{ ids, top, bottom, linked }] }` (`layered.js:11`). Pure function, no DOM. Only caller in scope: Diff's `layout()` with `ids` = file paths in preferred order, `h(path)` = measured viewer height, `gap = 64`, `compGap = 162`, default `wrap = 3`.

Algorithm, in order (port verbatim to get identical placement):

1. **Adjacency** (`:12-14`): ignore self-edges and edges naming unknown ids; `out`/`inn` are Sets (duplicate edges collapse).
2. **Cycle breaking** (`:17-29`): DFS over `ids` in the given order, visiting each node's successors sorted by preferred index; an edge to a node currently on the DFS stack (state 1) is dropped. The rest form `dag`; `preds` is its reverse.
3. **Components** (`:32-43`): undirected connectivity over the *original* `out ∪ inn`; each component's ids sorted by preferred index; components keep first-seen order.
4. For each component with more than one node, in order (`:47-93`):
   - **Rank** = longest path from sources (Kahn's algorithm over `dag`; sources rank 0; `rank[b] = max(rank[b], rank[a] + 1)`).
   - **Order within rank**: start in preferred order; 4 barycentre sweeps, even sweeps left→right sorting each rank by the mean position of predecessors, odd sweeps right→left by the mean position of successors; a node with no neighbours on that side keeps its own position as key.
   - **Y**: pass 1, ranks left to right: each box wants `mean(centre of preds) - h/2` (rank 0, or no preds: 0); boxes in a rank are stacked top-down with `y = max(floor, want)`, `floor = y + h + gap`. Pass 2, ranks right to left from the second-last: a box with no preds but with successors wants `max(0, mean(centre of succs) - h/2)`; others keep their y; re-stack with the same floor rule.
   - Normalise so the component's min y = running `top`; record `{ ids, top, bottom, linked: true }`; `top = bottom + compGap`.
5. **Unlinked boxes** (`:96-105`): all single-node components, in preferred order, in a grid of `wrap` columns: `rank = column index (0..wrap-1)`, each row's y = running top, row height = tallest box + `gap`. Recorded as one component `{ linked: false, top: start, bottom: top - gap }`.

Note that ranks are per component and all start at 0, so every component (and the unlinked grid) shares the same leftmost columns and they stack vertically.

## 5. Shared code page (code.js)

All paths below are `public/app/`. `code.js` is the only renderer of diff/code rows; every view calls it through `app.renderPage(el, pid)`, `app.renderNode(el, pid)` (`head:false`) and `app.renderFile(el, pids)` (main.js:115-117, which also set `app.pageEl = el`, the element the `c`/`m`/`e`/`]`/`[` keys act on). It renders HTML strings into `el.innerHTML` and installs one delegated listener set per container (`bind`, code.js:988); a re-render is "call the stored `rerender` closure again" (`bound.get(el)()`).

### 5.1 Exports

| export | signature | purpose | line |
|---|---|---|---|
| `langOf` | `(path) → hljs language id \| undefined` | by extension (`EXT` table, code.js:14-20); basename `dockerfile` → `"dockerfile"` | 21 |
| `hlBlock` | `(lines: string[], lang) → string[]` (HTML per line) | block highlight, split per line | 37 |
| `renderNode` | `(app, el, pid, { head = true })` | page (`head:true`) or card body (`head:false`) | 510 |
| `renderPage` | `(app, el, pid)` = `renderNode` with head | level-2 page | 543 |
| `renderFile` | `(app, el, pids)` | whole file: one titled section per placement, nothing folded | 545 |
| `escapeCode` | `(app) → bool` | Esc, innermost first: inspector back/close → composer close (text kept as wip draft) → clear line selection | 285 |
| `keepDraft` | `async (app, c, text?) → bool` | save a composer's text as an unfinished draft | 321 |
| `startFileNote` | `(app, el, path)` | open the whole-file private-note composer (`composing = { key: "file:<path>", kind: "note", file: true, path }`) | 372 |
| `layoutBtn` | `(path, cls = "lay") → html` | per-file Inline/Split button | 382 |
| `startComment` | `(app, el, kind = "comment")` | `c` / `m` keys | 1230 |
| `moveLine` | `(app, el, d, extend = false) → bool` | `]` `[` (and `}` `{` extending) | 749 |
| `expandAll` | `(app, el)` | `e` key | 1257 |
| `inspectorKey` | `(app, ev) → bool` | keys while the inspector shows uses / a ref | 721 |
| `inspectorOpen` | `() → bool` | | 869 |
| `openRef`, `wireRefs`, `closePeek` | | reference window for `a.cref` links in Claude's text (LLM; the window itself is non-LLM code, §5.11) | 773, 790, 801 |

Transient state lives in `app.page` (core.js:129, reset on focus change at core.js:294 keeping `exp`, `open`, `kind`, `peek`, and a whole-file note composer):

```ts
app.page = {
  exp: Record<string, {above:number, below:number} | {start:number, end:number}>, // hunk id → extra context lines; "ctx:<path>:<line>" → shown range
  open: Set<string>,          // unfolded block ids (hunk id or "ctx:<path>:<line>")
  lowOpen?: Set<string>,      // opened files on the low-signal page
  sel: RowData & { start?: {line, side, key, indiff} } | null,   // RowData = a row's dataset: {key, path, line, side, indiff} (all strings)
  selKeys: Set<string> | null, anchor: RowData | null,
  composing: (sel fields) & { kind: "comment"|"ask"|"note", text?, editing?: draftId, file?: true } | null,
  kind?: "comment"|"ask"|"note",   // last composer kind chosen: what a second click on the selected line opens
  peek: { stack: Entry[] } | null, // inspector window
}
```

### 5.2 Page structure

`renderNode` (code.js:510-542), wrapped in `<div class="node page">` (head) or `<div class="node body">`:

- `pid === "@done"` (`DONE`) → `donePage` (code.js:495): h1 is `"Nothing to walk"` if `total == 0`, `"All reviewed ✓"` if `done === total`, else `"End of the walk"`. Paragraph: `"No pages to review here: the PR has no changes Bobby can show, or the Tests and Unchanged switches in the top bar hide them all."` / `"<N> draft comment(s). Press <submit key> to submit your review."` (N = `state.comments.length`) / `"<total-done> page(s) still unreviewed. Press <nextUnreviewed key> to jump to the next one."`. If any walk placement is flagged: band `"Flagged for a second look"` + one pill button per flagged placement (title, or `"Low-signal changes"`), click → `app.setFocus(pid)`.
- `pid === "@low"` (`LOW`) → `lowPage` (§5.8).
- Otherwise, with head: band line (`<i class="glyph core|change|context">` + `BAND_TEXT[pl.band]`), `<h1>` = `pl.title` + badges (`"high risk"` if `pl.risk === "high"`, `"✓ reviewed"`, `"⚑ flagged"`), `<p class="why">` = `pl.why`, `stackNote(app, pid)` (stack.js), then file notes block, then code. Without head: file notes block + code only.
- Code = for a change node, `app.hunksOf(pid).map(hunkBox)` (node.hunkIds order); for a context node, one `contextBox`.
- After `innerHTML`: focus the composer textarea if any (`preventScroll: !head`), restore a reply box being typed (`replying(el)`, keepplace.js), `syncPop` (selection popover), `placeNotes` (comments.js: clips long comment bodies with `"Show more"`, positions floating notes).

File notes block `fileNotesHtml(app, path)` (code.js:357), where `path` = `node.file` (change) or `node.location.path` (context), in order:
1. Outdated threads button (code.js:350): from `graph.outdated` filtered to this path, minus resolved ones when `settings.resolved === "hidden"`. Label `"◌ N outdated thread(s)"` + `" (K unresolved)"` / `" (all resolved)"` / `" (resolved)"` when some are resolved, + `" on this file "` + `"Open in Conversation →"`. Click sets `app.convTarget = <first unresolved thread id, else first>` and `app.switchView("conversation")` (code.js:996).
2. `<section class="fthreads"><h4>On this file</h4>` + GitHub file-level threads = `threadsAt(app, fileKey(path))` where `fileKey(path) = "<path>|RIGHT|0"` (comments.js:254).
3. `<h4>Your notes on this file · N</h4>` + private notes with `n.path === path && !n.line` (each: `"You · private note"`, ✕ `data-delnote` → `app.deleteNote(id)`), plus the composer when `composing.key === "file:<path>"`.

`renderFile(app, el, pids)` (code.js:545): `<div class="node file">`, file notes block once (path of `pids[0]`), then per pid a `<section class="sec [cur] [done]" data-pid>` (`cur` when `pid === app.focus`, `done` when reviewed) with header: glyph, `pl.title`, red risk dot if `pl.risk === "high"`, `⚑` if flagged, `stackChip`, and the **Viewed** toggle button (`data-viewed=pid`, label `"Viewed"` with a `✓` box when on; title `"Mark viewed: tracks your progress here only, not on GitHub"`). Code boxes are rendered with `opts.whole = true`: never folded, and the box header shows `L<newStart>` (hunk) or `L<line> · not changed in this PR` (context) instead of the file path.

### 5.3 A hunk box (`hunkBox`, code.js:419-453)

Input hunk (graph.ts:90): `{ id, file, header, context, oldStart, newStart, hash, lines: {t:" "|"+"|"-", o, n, s}[], lowSignal? }`.

Layout top to bottom inside `<div class="code">` (1px border, radius, 12px bottom margin; theme.css:320):
1. Header `.fh` (`fileHead`, code.js:377): `dir/` + bold basename, then ` · <h.context>` (git funcname, faint), right side `+A −D` (A green `--ok`, D red `--risk`), a `hide` button if the hunk is foldable, and the per-file layout button (label is what you would switch **to**: `"Split"` or `"Inline"`; title `"Show this file split: old beside new (<layout key> for every file)"` / `"Show this file inline (…)"`; click `data-flayout` is handled outside code.js → `app.toggleLayout(path)`, core.js:372).
2. `cmMore … above` marker (first hunk of the file only), §5.5.
3. `⋯ more above` button (`data-exp="<hunkId>:above"`) when `caps.files && h.newStart > 1 && lo > 1`.
4. `<div class="lines">`: expanded context above + diff rows + expanded context below.
5. `cmMore … below` marker.
6. `⋯ more below` button when `caps.files && !endOfFile(h, hi)`.
7. `.nlayer`: floating private notes for the line keys this box shows (`notesFor`, comments.js:309), absolutely positioned at the right edge (`right: 12px; width: min(300px, 45%)`, theme.css:490) and stacked downward by `placeNotes`.

Row (`row`, code.js:147): CSS grid `3px 38px 38px 14px 1fr` (bar, old no, new no, sign, code), font `calc(var(--code-size) - 1px)/1.55` with `--code-size: 13px`, `white-space: pre`, horizontal scroll on `.lines` (theme.css:332-337). Per row:
- `side = t === "-" ? "LEFT" : "RIGHT"`, `line = t === "-" ? o : n`, **line key** `"<path>|<side>|<line>"`.
- class: `add` (`+`), `del` (`-`), `exp` (`t === "x"`, an expanded context line, code at 70% opacity), `ctx` (unchanged). Sign column shows `+`, `−` (U+2212) or nothing.
- dataset: `data-key`, `data-path`, `data-line`, `data-side`, `data-indiff`. **`data-indiff` is `1` only when the box is a hunk (`target.inDiff`) and the row is a real diff line (`t !== "x"`)**; expanded context rows and every row of a context node are `0`. This is what later becomes a draft's `inDiff`.
- `sel` class when selected; `target` class (context nodes only) on the node's own line (`target.hi === n`).
- Inline layout: directly under the row, `.cmline` = open composer for this key + `threadsAt(key)` + for an unchanged line also `threadsAt("<path>|LEFT|<o>")` (GitHub may anchor to the old side of a context line).

### 5.4 Context expansion

- API: `GET /r/<owner>/<repo>/<n>/api/file?path=<repo-relative path>` → `{ lines: string[] }` (whole file at head; `&side=base` gives it at `baseSha`); 404 `{ error: "no local clone" }` when the session has no clone (server.ts:853). Fetched once per path and cached for the page lifetime in a module `Map` (`"loading"` while in flight; a failure deletes the entry so it is asked again) (code.js:134-144). Only used when `app.caps.files` (session `caps: { files: !!cwd, inspect: !!cwd }`, server.ts:448); without it there are no expand buttons on hunks.
- Hunk: `app.page.exp[h.id] = { above, below }` (line counts, default 0). Each click on `⋯ more above/below` adds **12** (code.js:1069). The `e` key (`expandAll`, code.js:1257) first unfolds any folded block of the focused node; if nothing was folded, it adds **10** above and below every hunk of the node (or widens a context node by 10 each way).
- Rows above: new lines `max(1, newStart - above) … newStart - 1`; rows below: `lastN + 1 … lastN + below` clamped to the file length, where `lastN = newStart + count(non "-") - 1`, `lastO = oldStart + count(non "+") - 1`. Expanded rows are `{ t: "x", n, o: n + offset }` with offset `oldStart - newStart` above and `lastO - lastN` below (so both number columns stay right). They are highlighted as their own block via `hlBlock`.
- `endOfFile` (code.js:389): true when the file's status is `deleted`, the hunk has no lines (binary), or the file text is loaded and `hi >= lines.length` (minus 1 when the last array element is `""`, the trailing newline). Before the file is loaded, "more below" always shows.
- There is no "gap between hunks" expander: each hunk box expands independently and expanded ranges of neighbouring hunks may overlap.
- Context node (`contextBox`, code.js:455): range `app.page.exp["ctx:<path>:<line>"] = { start, end }`, default `line - 6 … line + 6` (min 1). While the range is inside `node.snippet` (`{ start, lines }`) the snippet is used and no fetch happens; otherwise `/api/file`. `more above` → `start -= 12` (min 1), `more below` → `end += 12`. Buttons show when `caps.files` or the snippet still has undisplayed lines (`canMore`); above only if `lo > 1`. Header: `path` + `:<line> · not changed in this PR` + `hide`. Rows are `{ t: " ", o: null, n }` (old number column empty), `inDiff: false`.

### 5.5 Comments outside the shown lines (`cmMore`, code.js:192)

`outside(app, path, from, to, shift)` (comments.js:342) lists comments/notes of the file whose new-file line (LEFT lines are shifted by `shift`) falls in a range not shown: below a hunk = `hi + 1 … nextHunk.newStart - 1` (shift `lastN - lastO`); above = `1 … lo - 1`, only for the file's first hunk (shift `newStart - oldStart`). If any: a button `"<bubble> N comment(s) below"` / `"N note(s) above"` (`note` wording only if every item is a note; N counts thread items). Click (`data-expto="<hunkId>:<dir>:<lines>"`) sets `exp[dir] = max(exp[dir], lines)` where lines = distance to the furthest such comment **+ 2** (code.js:446, 449, 1048). Without `caps.files` it is a plain label `"N comments below, outside the diff"`.

### 5.6 Folding (code.js:394-414)

- `foldLabel(h)`: a hunk is foldable only if it is pure additions or pure removals (has `+` and `-` both → never folds). Label: file status `added` → `"new file · +A"`; `deleted` → `"deleted file · −D"`; else `"N line(s) added"` / `"N line(s) removed"`.
- Folded is the default: `folded(id) = !app.page.open.has(id)`. So **pure-add/pure-delete hunks and every context node start collapsed**; mixed hunks are always open. Inside `renderFile` (`opts.whole`) nothing folds.
- Folded box: a single full-width header button `▸ dir/<b>name</b>` … `"<label> · show"`; for a context node the "path" is `<path>:<line>` and the label `"untouched · N lines"` (N = current range size). Click (`data-fold=id`) toggles membership in `app.page.open`; open boxes get a `hide` button in the header.
- `unfoldAll(app)` opens every folded block of the focused node; it is called automatically by `c`/`m` (`startComment`), `]`/`[` (`moveLine`) and a jump to a line when no row is on screen.

### 5.7 Word-level diff (code.js:54-131)

Computed once per hunk and cached by `h.hash` (`hunkCache`).
1. Highlight: the new side (all non-`-` lines) and the old side (all non-`+` lines) are each highlighted as one block (`hlBlock`), then lines are re-interleaved; unchanged lines take the new-side HTML.
2. `wordRanges(lines)`: walk the hunk; for each run of `-` lines immediately followed by a run of `+` lines, pair them index by index for `min(#del, #add)` pairs (extra lines unpaired, no marks).
3. `changedRanges(a, b)` per pair: tokenise with `/\w+|\s+|[^\w\s]/g`; strip the common token prefix and suffix; if one side is then empty, the other side's remainder is the single changed range; otherwise LCS over the remaining tokens (DP table `Uint16Array`, backtrack preferring to emit an added token when `dp[i][j+1] >= dp[i+1][j]`), merging adjacent changed tokens into `[start, end)` character ranges. Limits: if `A.length * B.length > 40000` **or** exceeds the hunk's remaining budget (`lcsBudget`, reset to **400 000** cells per hunk and decremented by each table), the whole of both lines is one range.
4. Suppression: marks are kept for a line only if the changed characters total **< 70 %** of that line's length (`tiny`); otherwise no word marks (the whole-line tint is enough).
5. `applyRanges(html, ranges, cls)` wraps those character ranges in `<mark class="wa">` (added line) / `<mark class="wd">` (removed line), counting an HTML entity as one character and closing/reopening the mark across highlighter span boundaries. Columns are in text characters of the raw line.

Syntax highlighting comes from the vendored highlight.js 11.9.0 (`/vendor/highlight.min.js`, index.html:10) run client-side; the server sends no tokens. `hlBlock` special case: when a slice starts inside a block comment (its first line that is not `^\s*\*`-style contains `*/` with no `/*` before it; languages in `BLOCK_COMMENTS`, code.js:26) a synthetic `/*` line is prepended before highlighting and dropped afterwards. Unknown language or a highlighter error → escaped plain text.

### 5.8 Low-signal page (`lowPage`, code.js:481)

`app.hunksOf("@low")` = `graph.lowSignal` hunk ids. Band `"Low-signal changes"`, h1 `"Skim, don't read"` (+ `"✓ reviewed"` badge), why text `"Lockfiles, generated output, whitespace-only edits, binary files and moves without changes. Open anything that looks surprising, then press <reviewed key>."`. One box per file (grouped in hunk order): header button `<b>file</b> · <hs[0].lowSignal reason>` … `+A −D · show|hide`; `data-low=file` toggles `app.page.lowOpen`. Open: all the file's hunks' rows concatenated, **plain escaped text (no highlighting, no word diff, always inline)**, at most **300** lines per hunk then a row `"… N more lines not shown"`. Rows still carry keys/`data-indiff=1`, so lines can be selected and commented.

### 5.9 Split vs inline (`diffRows`, code.js:163)

Layout per file = `app.layoutOf(path)` = per-file override (`app.fileLayout` Map, in memory only) else `settings.diffLayout` (`"inline"` | `"split"`). `app.toggleLayout(path)` flips one file (the override is dropped when it equals the global); `toggleLayout()` with no path flips the setting (core.js:371-377).

Split: each output row is `.srow`, a 2-column grid `minmax(0,1fr) minmax(0,1fr)`; each half is a `.ln` with grid `3px 38px 14px 1fr` (one number column: old on the left, new on the right) and **code wraps** (`pre-wrap; overflow-wrap: anywhere`), unlike inline which scrolls (theme.css:602-605). Pairing: an unchanged (or expanded) line appears on both sides (`pair(i, i)`); a run of `-` lines followed by a run of `+` lines is zipped index by index for `max(#del, #add)` rows, the shorter side padded with an empty `.ln.none` cell. The left copy of an unchanged line is a "mirror": it does not get `sel`/`target` and its key is not collected for notes, but it carries the same `data-key` (RIGHT) as the right copy.

Threads/composer in split go in a second `.srow.cmrow` under the pair, in the cell of their side: left cell key = the removed line's key, or for an unchanged line `"<path>|LEFT|<o>"`; right cell key = the RIGHT key (code.js:170-174). Inline puts everything in one `.cmline` under the row.

### 5.10 Line selection and the composer entry points

- **Click** a row (anywhere, not on a link): sets `anchor` and selects that one line. **Click the already-selected line again** (no composer open) opens the composer with kind `app.page.kind ?? "comment"` (code.js:1087-1093).
- **Shift-click** with an anchor: range from anchor to the clicked row (text-selection default prevented on mousedown).
- **Drag** starting on the gutter (`.no`, `.bar`, `.sg`): range from the pressed row to the row under the pointer; needs ≥3 px movement; in split, the empty half of a row counts as that row's line. Holding at the edge of the visible scroller auto-scrolls: `edgeSpeed(y, top, bottom)` = within 40 px of an edge start at 120 px/s growing by 400 px/s per 40 px past, capped 1600 px/s, only in the drag's direction (onstage.js:15, code.js:1111-1152). Dragging on the code text itself selects text, not lines.
- `selectRange(el, anchor, end)` (code.js:233): rows are taken in DOM order between the two; kept rows must be in the end's file, and when both ends are on the same side only rows of that side (so a RIGHT–RIGHT range skips removed lines; a LEFT→RIGHT range keeps both). Result: `app.page.sel = { ...endRowDataset, start?: { line, side, key, indiff } }` (`start` only for a real range; `sel.line/side` is always the **last** line, as GitHub's `line`, `start` maps to `startLine`/`startSide`), `app.page.selKeys = Set<lineKey>`.
- Selection popover `.selpop` (`syncPop`, code.js:251): three 24×24 icon buttons in the gutter of the selection's last line — Comment (`data-compose="comment"`, title `"Comment[ on N lines]: a draft for your GitHub review (<key>)"`), Ask Claude (`"ask"`, LLM), Private note (`"note"`, title `"Private note[ on N lines]: only you see it, never posted (<key>)"`). Hidden while a mouse button is down or a composer is open.
- Keys: `]`/`[` → `moveLine(±1)` moves the selection by one row (from the selection, else the first row in view), `}`/`{` extends from the anchor; scrolls only when the row nears the scroller's edge, placing it a third from the top. `c`/`m` → `startComment(kind)`: with no selection picks the `.target` row, else the first added/removed row, else the first row. Esc → `escapeCode`.
- Jump to a line (`data-jump="path|side|line[|startSide|startLine]"`, used by note/comment lists): unfolds if needed, selects the range, scrolls the start row to centre.

Composer (code.js:216-229): avatar (`/api/avatar?u=<me.avatar ?? me.login>`), kind switch `Comment` / `✦ Ask` / `Private note` (file note: caption `"Private note on this file"`), range label (`L12`, `L10–L12`, `old L7`, `old L5–L9`), textarea placeholders `"Leave a comment: saved as a draft for your review"` / `"A private note: only you see it, and it's never posted to GitHub"`, footer `"± Suggest change"` (only for kind comment, RIGHT side, range start also RIGHT), hint `"<MOD>↵ to save · esc keeps it for later"`, buttons `Cancel` and `Save draft` / `Add note` / `Ask Claude`.
- **Save** (button or ⌘/Ctrl+Enter; `saveComment`, code.js:1211): note → `app.addNote({ body, path, line?, side?, startLine?, startSide? })`; comment → `POST /api/comment` `{ path, line, side, body, inDiff, startLine?, startSide? }`, response pushed to `state.comments`. **`inDiff = sel.indiff === "1" && (!sel.start || sel.start.indiff === "1")`** — false for any line of a context node or an expanded context row; such drafts go into the review body on submit. If the composer was continuing a wip draft (`editing`), that draft is then `DELETE /api/comment/<id>`. On failure the composer reopens with its text.
- **Esc / moving focus** (`closeComposer` → `keepDraft`, code.js:313-333): non-empty text is saved as an unfinished draft: same POST plus `wip: true` (and `kind: "note"` for a note); a whole-file note is just saved as a note; an unasked question is dropped. **Cancel** discards.
- **Suggest change** (`insertSuggestion`, code.js:204): inserts at the caret ```` ```suggestion\n<current new-side text of the selected lines>\n```\n ```` (lines from the hunks, else the loaded file; if unknown, toast `"Those lines aren't loaded: open more of the file around them, and try again."`), caret left at the end of the last suggested line.
- Deleting a draft (`data-del`): `DELETE /api/comment/<id>`, then `app.offerUndo("Draft deleted", …)` whose restore re-POSTs the same fields.

### 5.11 Inspector: definitions, uses, references (code.js:565-912)

A single modal `.inspector` appended to `<body>` (fixed, backdrop `--bg` at 70 %, window `min(980px, 100%)` wide, `max-height: 80vh`, top padding `9vh`; theme.css:508-509), driven by `app.page.peek.stack` (a breadcrumb trail; clicking a crumb truncates the stack; Esc pops one, then closes; ✕ or a click that both started and ended on the backdrop closes). Holding ⌘/Ctrl adds `body.inspecting` (shows inspectable code).

**Trigger**: ⌘/Ctrl-click on code in a row → `inspect`; ⌘/Ctrl+Shift-click → `uses`. The word is found from the caret position: `[\w$]+` around the click, rejected if it starts with a digit; `col` = 0-based UTF-16 offset of the word start in the line (`wordAt`, code.js:569). A click on a `LEFT` row opens a window with only the note `"Removed lines can't be inspected yet: this code isn't at the PR's head."`. Inside the inspector's own code (`.pl` rows carrying `data-path`/`data-line`) the same gestures push a deeper entry.

**Definition** (`inspect`, code.js:587): `GET /api/inspect?path=&line=&col=` (only if `caps.inspect`) →
```ts
{ name?: string, to?: { path: string, line: number, end?: number }, ext?: string, hover?: string /* markdown */,
  via: "lsp" | "syntax" | "none", pending: boolean, server?: ServerInfo, changed?: true }
// 400 { error: "a repo-relative path, a line and a column" }
```
Fallback when the call fails or caps are off: the stored `graph.definitions[path]` entry with `d.line === line && col ∈ [d.col, d.col + d.len)` → `{ to, ext, via: d.via ?? "syntax" }`; else `{ via: "none" }`. If `res.server` differs in `state` from `app.servers`, it is merged and `app.emit("llm")` fires. With `res.to`: fetch `/api/file?path=<to.path>` and show lines `to.line … min(to.end ?? to.line + 12, to.line + 300)`; `"⋯ N more lines"` if the declaration is longer.
Window: trail; badge `types` (via lsp, title `"Found by the language server"`) or `imports` (via syntax, `"Found through imports and the syntax tree, without types"`); where-line: `"looking…"` → `"<path>:<line>"` + `GitHub ↗` (`https://github.com/<owner>/<repo>/blob/<headSha>/<path>#L<line>[-L<end>]`, not for local) / `"in <ext>, outside this repo"` / `"not found"` + (`": types are still loading, try again in a moment"` if `pending`; else if a server exists and its state isn't `done`: `": locals and members of values need the <server.title> language server"`). If `changed`: `"This file has changed since the review started, so it's answered from imports alone. Restart Bobby to inspect it with types."`. Body: `hover` markdown (fenced blocks highlighted, default lang `typescript`; remaining prose escaped, backtick code spans, cut at 1200 chars), then the declaration's code with its first line marked. Hint `"<MOD>-click a name to go deeper · esc to go back"`.

**Uses** (`uses`, code.js:620): `GET /api/references?path=&line=&col=` →
```ts
{ name?: string, refs: { path: string, line: number, col: number, text: string /* ≤400 chars */, scope: string /* "outer › inner" */ }[],
  total: number, via: "lsp" | "syntax" | "none", pending: boolean, server?: ServerInfo, changed?: true }   // refs capped at 500 (server.ts:815)
```
Each ref is grouped: 0 `"In the diff"` (its `path:line` is a new-side line of some hunk), 1 `"In the PR's files, outside the diff"` (path is a non-deleted graph file), 2 `"Elsewhere in the codebase"`; sorted by group, then the clicked file first, then path, then line. Summary `"Used N time(s) in M file(s)"`; filter chips `All`, `In the diff`, `In the PR`, `Elsewhere` (with counts, disabled at 0) and kind toggles `call` / `import` (`useKind`, code.js:636: regex on the line text; scope ending in `import` counts as import). Empty: `"No uses found"` + (`": types are still loading, try again in a moment"` | `" through imports (uses through a value need the language server)"`) + `"."`. List: cards per (path, group) with badge `in diff` / `in PR` / `elsewhere`, file name, dir, count; one row per line (`line`, `scope`, trimmed highlighted text with every use on that line marked). Group 2 shows at most `SHOW_ELSEWHERE = 200` minus the number of group 0/1 rows unless filtered to Elsewhere; the rest → `"and N more elsewhere: filter to Elsewhere to see more"`. Clicking a row (or Enter) opens its code in place: lines `line − 6 … line + 6` from `/api/file` (cached per path), `▲ more above` / `▼ more below` add **12**, buttons `Open in diff` (when `app.pidAt(path, line)` finds a page and group < 2: closes the window, `app.setFocus(pid)`, and for group 0 selects line `path|RIGHT|line` after 350 ms) and `GitHub ↗`. No clone: `"No local clone: the code can't be shown."`. Keys (`inspectorKey`): `↓`/`j`, `↑`/`k` move, `Enter` opens/closes, `o` opens in diff. Hint: `"Click a use to read it here · ↑ ↓ to move, enter to open, o for its diff node · esc to go back"`.

**Reference window** (`openRef`, kind `"ref"`, for `a.cref[data-rpath][data-rside][data-rline][data-rend]` links): `GET /api/file?path=…[&side=base]`, shows `line − 8 … min(end + 8, line + 300)`, `⋯ N lines above/below` buttons add **20**, lines the PR added (head) or removed (base) tinted, the referenced lines marked; `Show in diff` / `o` switches to the diff view at level 2 and selects the line.

**Symbol hover highlight** (code.js:917-974): on mousemove (rAF-throttled, not while a button is down), the name under the pointer is matched against `graph.definitions[path]` for that RIGHT line; symbol identity = `"<to.path>:<to.line>:<name>"` or `"<ext>:<name>"` (unplaced names never highlight). Every on-screen occurrence of that symbol (rows whose key is `"<path>|RIGHT|<line>"`, columns `col … col+len`) gets a background of `--signal` at 22 % (CSS Highlight API `bobby-sym`).

### 5.12 Viewed

- Per-section `Viewed` toggle in `renderFile`: `app.mark(pid, isReviewed ? null : "reviewed")` (→ `POST /api/mark { keys, mark }`), i.e. it is the same mark as "reviewed". A file is viewed when every walk page in it is reviewed (`app.isFileRead`, core.js:230); `app.markFile(path, on)` marks all its pages in one `POST /api/mark`.
- `viewed.js` `syncViewed(app)` (called once on load) keeps this in step with GitHub's Viewed checkboxes; skipped for `pr.provider === "local"` or `pr.commit` (server answers 400 for those). `GET /api/viewed` → `{ ok: true, files: Record<path, "VIEWED" | "UNVIEWED" | "DISMISSED"> }` (or `{ ok: false, error }`, status 400). On load: every file GitHub has as `VIEWED` that Bobby shows as pages and isn't read yet → `app.markFile(path, true)`. Then on every `"marks"` event: for each known file whose read state changed and differs from GitHub's (`DISMISSED` counts as not viewed) → `POST /api/viewed { path, viewed: boolean }` → `{ ok: true }`. First failure per visit shows a toast (8 s): `"Couldn't update GitHub's Viewed box for <basename>: <error>"`; later ones are silent.

### 5.13 look.js and tip.js

- `look.js` (plain script, before first paint): reads `localStorage["bobby.look"]` (`{ palette, theme, motion, font }`) and sets `<html data-palette>` (`warm` | `silverpoint`, else `github`), `data-theme` (`light`/`dark`; `system` or unset follows `prefers-color-scheme`), `data-motion` (`on`/`off`; `system` or unset follows `prefers-reduced-motion`). Loads Google Fonts only for non-default looks. On a review URL (`/r/<o>/<r>/<n>…`) it pre-fetches `window.bobbyBoot = { graph: fetch("<base>/api/graph"), session: fetch("<base>/api/session") }` for main.js. It also hides (`data-av`) or removes (`data-av="remove"`) avatar images that fail to load.
- `tip.js`: one shared tooltip for any element with `data-tip` (bold title), `data-tip-key` (a `<kbd>`), `data-tip-more` (second line). Shows after **350 ms** hover (immediately if another tip was visible within the last **400 ms**) or on keyboard focus; centred under the target, 8 px gap, clamped 8 px from the window edges, flipped above if it doesn't fit; `max-width: 280px`. Hidden on pointerdown, keydown, scroll, blur.

### 5.14 LLM branch points (out of scope, one line each)

Composer kind `"ask"` and `data-qchip` / `data-qact` / `textarea[data-qbox]` handlers call ask.js; `data-afind` calls `findingAct` (agent.js); `a.cref` links come from Claude's text. A port can drop the `✦ Ask` kind and the popover's middle button.

## 6. Comments

Sources: `public/app/comments.js` (index, thread/note HTML, reply/edit/delete/resolve actions, Markdown), `public/app/reactions.js`, the composer in `public/app/code.js:200-345, 993-1093, 1153-1241`, the submit / notes dialogs in `public/app/chrome.js:413-495`, server routes in `src/server.ts:450, 526-568, 634-667, 879-936`, `src/submit.ts`, `src/watch.ts`, types in `src/graph.ts:45-80` and `src/types.ts:103-126`.

All paths below are per-review: the client's `api()` (`core.js:56-64`) prefixes any `/api/…` URL (except `/api/avatar`) with `reviewBase` (`/r/<owner>/<repo>/<number>`). `api(url, body, method = body ? "POST" : "GET")` sends JSON, parses JSON, and **throws** `Error(j.error ?? "<status> <statusText>")` only when the response is not ok *and* the JSON has no `ok` key; responses carrying `{ok:false,error}` are returned and the callers check `r.ok` themselves. Network failure throws `"Bobby isn't answering. Is it still running in your terminal?"`.

### 6.1 The four kinds of thing on a line

| thing | lives in | client thread id | posted to GitHub? |
|---|---|---|---|
| GitHub review comment (others' and yours, incl. pending) | `graph.discussion: GDiscussion[]` | root comment id (`"123456"`) | already there |
| Draft comment | `state.comments: Comment[]` with no `kind`, `wip` falsy | `d:<id>` | on Submit |
| Unfinished ("wip") draft | `state.comments` with `wip: true` | `d:<id>` (comment) or `n:<id>` (when `kind:"note"`) | never, until finished |
| Private note | `state.notes: PrivateNote[]` | `n:<id>` | never |

(Also `a:<findingId>` agent findings and `q:<askId>` asks: LLM, out of scope; they are merged into the same index at `comments.js:38-44`.)

Data shapes:

```ts
// src/types.ts:103
interface Comment { id: string; path: string; line: number; side: "LEFT"|"RIGHT"; startLine?: number; startSide?: "LEFT"|"RIGHT";
  body: string; wip?: boolean; kind?: "note"; inDiff: boolean }   // NB: no createdAt is ever stored, so drafts render no "ago"
// src/types.ts:117
interface PrivateNote { id: string; body: string; createdAt: string; path?: string; line?: number; side?: "LEFT"|"RIGHT"; startLine?: number; startSide?: "LEFT"|"RIGHT" }
// src/graph.ts:46
interface GDiscussion { id: string; path: string; line: number; side: "LEFT"|"RIGHT"; author: string; body: string; url: string; createdAt: string;
  replyTo?: string; startLine?: number; startSide?: "LEFT"|"RIGHT"; avatar?: string; html?: string; resolved?: boolean;
  thread?: string /* thread GraphQL node id */; node?: string /* comment GraphQL node id */; reactions?: Reaction[];
  pending?: true; file?: true /* whole-file comment: line is 0 */ }
interface Reaction { content: string; count: number; mine: boolean }
interface PendingReview { id: string; databaseId: string; body: string; comments: number }   // graph.pending
interface GOutdated { id: string; path: string; author: string; url: string; createdAt: string; comments: number; resolved?: boolean; thread?: string }  // graph.outdated
```

### 6.2 Index (`commentIndex(app)`, comments.js:16-56)

Memoised on `(graph, discussion array identity, signature string)`. Returns `{ byKey, notesByKey, byPath, threads }`.

- **Line key** = `` `${path}|${side}|${line}` `` (`keyOf`, :13). Same string as a code row's `data-key`. Whole-file GitHub comments use `fileKey(path)` = `` `${path}|RIGHT|0` `` (:254).
- **Thread grouping** (:25-32): discussion sorted by `createdAt` (string compare). `root = c.replyTo` if that id exists in the discussion, else `c.id`. Thread = `{ id: root, kind: "gh", path, side (RIGHT if c.file), line (0 if c.file), startLine, startSide, node: c.thread, file, pending, items[] , resolved? }` taking position from the first (oldest) comment; `resolved` true if any item has `resolved`. Item = `{ gid: c.id, node, author, avatar, body, html, url, createdAt, pending, reactions }`.
- **Drafts** (:34-37): each `state.comments` entry with `kind !== "note"` is its own thread `d:<id>`, one item `{ author: me.login ?? "you", avatar: me.avatar, body, draft: true, wip, cid: id }`.
- If `settings.resolved === "hidden"`, resolved threads are deleted from the index (:45). Default is `"collapsed"`.
- **Notes** (:48-53): `state.notes` with a `line` → `{ id: "n:<id>", nid }`; plus `state.comments` with `kind === "note"` → `{ id: "n:<id>", cid, wip: true }`. Side defaults to `"RIGHT"`. Notes go in `notesByKey` and (flagged `note: true`) in `byPath`.
- Counts: `fileCount(app, path)` sums `items.length` (notes count 1) (:245); `prCount(app)` the same over files that are on screen, excluding agent/ask (:247). "On screen" (`shown`, :248) = `app.filePages(path).length > 0 || a LOW (low-signal) hunk is in that file`.

### 6.3 Collapsed vs open (comments.js:58-105)

Three-level override, page-lifetime only (`app.commentState = { files: Map, items: Map, replies?, edits?, confirm?, full?, lastUnresolved? }`):

`itemOpen(id, path)` = `items.get(id) ?? (thread.resolved ? "collapsed" : fileState(path))`; `fileState(path)` = `files.get(path) ?? settings.comments ?? "open"`.

- `toggleItem(id, path)`: flips one thread/note (click on its header `.cwho[data-tid]`, the `.cfold` button, or anywhere on a collapsed `.slim` marker).
- `toggleFile(path)`: flips the file's state and clears per-item overrides for items in that file.
- `togglePR()`: clears both maps, flips `settings.comments` (`"open"` ⇄ `"collapsed"`) and persists with `app.saveSettings({ comments })` (key `C`, title "Show or collapse every comment in the PR", `keys.js:43`; chrome action `pr-comments`).
- After every change `keepPlace(app, clicked)` (:68-85) emits `"comments"` and restores scroll so the clicked thread (or the first visible `.ln[data-key]`) stays at the same y.
- Long bodies: `.cbody` is clipped at `max-height: 18em` (`theme.css:428`); if `scrollHeight > clientHeight + 8` a `Show more` button (`data-cfull="<threadId>:<itemIndex>"`) is appended; clicking adds the key to `commentState.full` (never re-clipped while the page is open) (`placeNotes`, :321-326; `showFull`, :236).

### 6.4 Thread rendering (`threadHtml`, comments.js:259-290)

**Collapsed** (one line, class `cthread slim [draft] [resolved]`, title `Show this thread` / `Show this comment`): up to 3 distinct-author avatars, bold first author, tag `unfinished` or `draft` for drafts, `pending` tag, `resolved` tag, a plain-text preview of the first body (`plain()`: code fences → `[code]`, tags and `*_\`#>` stripped, whitespace collapsed, first 140 chars), `N comments` when N > 1, and an outline bubble icon.

**Open** (class `cthread [draft] [resolved]`), per item:
- avatar (`/api/avatar?u=<avatar URL or login>`), bold author, tag `draft` / `unfinished draft`, `pending` tag (tooltip "In your review on GitHub that isn't submitted yet: only you see it, until you submit (from here or GitHub)"), relative time (`ago()`: `just now`, `Nm ago`, `Nh ago`, `Nd ago` up to 30 days, then `toLocaleDateString()`; title = raw timestamp).
- first item only: range label `L<start>–L<line>` when `startLine && startLine !== line`; `resolved` tag; fold button (filled bubble, title `Collapse` / `Collapse this thread`).
- `↗` link to `item.url` (title "Open on GitHub").
- Draft actions: `Continue` (wip only; `data-wip`, title "Open it again to finish"), `Delete` (`data-del`, title "Discard this draft").
- Own posted comment actions (only when `item.gid && me.login === item.author` and not currently being edited): `Edit` (title "Edit your comment on GitHub"), `Delete` (title "Delete your comment from GitHub"; after first click the label is `Delete it? Click again`, class `sure`).
- Body: if the thread is on `RIGHT` and the body contains `` ```suggestion `` and the new-side text of `startLine ?? line .. line` is known from the hunks (`newLines`, :414), Bobby's own Markdown renders it with a before/after block (heading `Suggested change`, `−` rows for the current lines, `+` rows for the suggested ones); else GitHub's `html` re-sanitised by `ghHtml` (:431-451); else `md(body)` (:352-405).
- Reactions row (6.9) for posted, non-pending comments not being edited.

Footer (GitHub threads only, not pending): `Reply…` button (`data-rstart`) and, if the thread has a node id, `Resolve conversation` / `Unresolve conversation` (`data-resolve="<threadNode>" data-to="1|0"`).

**Placement in the code** (code.js:160, 170-174): inline layout draws, under each row, composer + `threadsAt(key)`; an unchanged (`" "`) row additionally draws `threadsAt(path|LEFT|<old line>)`. Split layout draws a `.srow.cmrow` with a left cell (key of a `-` row, or `path|LEFT|o` for an unchanged row) and right cell (key of a non-`-` row). Whole-file GitHub threads render above the code in a section headed `On this file` (code.js:361-364).

**Comments outside the lines shown**: `outside(app, path, from, to, shift)` (:342-348) lists items in a file whose line (LEFT lines mapped to new-file numbers by adding `shift`) falls in `[from, to]`; code.js uses it for "N comments below" expanders.

### 6.5 Composer: draft comments, range comments, private notes (code.js)

**Opening.**
- Click a line row → selects it (`app.page.sel = row.dataset` = `{ key, path, line, side, indiff }`, `app.page.anchor` = same). Clicking the already-selected line again opens the composer with `kind = app.page.kind ?? "comment"` (code.js:1087-1093).
- Shift-click → range from `anchor` to the clicked row; dragging down the gutter (`.no`, `.bar`, `.sg`) also selects a range (≥3 px movement; auto-scrolls at the edge) (code.js:1097-1152).
- A selection shows a 3-button popover (`.selpop`) in the gutter of its last line: Comment (title `Comment[ on N lines]: a draft for your GitHub review (<key>)`), Ask Claude (LLM), Private note (title `Private note[ on N lines]: only you see it, never posted (<key>)`) → `data-compose="comment|ask|note"` (code.js:251-282, 1029).
- Keys: `c` (comment), `m` (note), `q` (ask) call `startComment(app, el, kind)` (code.js:1230): with no selection it picks the row with class `target`, else the first added/removed row, else the first row (unfolding everything first if no rows are visible). At level < 2 the `note` action first does `setLevel(2)` (`main.js:415`).
- `Continue` on a wip draft (`data-wip`): selection rebuilt from the draft (`indiff` from `d.inDiff`), composer opened with `text: d.body`, `editing: d.id`, kind `note` or `comment` (code.js:1030-1038).
- File note: `app.noteOnFile(el, path)` → `composing = { key: "file:<path>", kind: "note", file: true, path }` (code.js:372).

**Position rule (`selectRange`, code.js:233-245).** Rows between anchor and end, same file. `sel` = the **end** row's dataset (`line`, `side` = last line), plus `start: { line, side, key, indiff }` = the first row's, only when more than one row. In split view rows on the other side are excluded unless the two ends are on different sides. Row side: `-` row → `LEFT` with the old line number; every other row (`+`, context, expanded) → `RIGHT` with the new line number (code.js:148-150).

**`inDiff` rule.** Each row carries `data-indiff`: `1` when the row belongs to a diff hunk (`target.inDiff`, code.js:424) and is not an expanded-context row (`t === "x"`), else `0`; rows of untouched-context snippets always `0` (`target.inDiff = false`, code.js:468). Saved value: `inDiff = sel.indiff === "1" && (!start || start.indiff === "1")` — a range counts only when both ends are in the diff (code.js:1221, 327). The server re-checks at submit (6.11).

**Composer UI (`composer()`, code.js:216-229).** Class `cthread ccompose [note] [asking]`, your avatar, then:
- Kind switch (segmented, `aria-pressed`): `Comment` · `✦ Ask` · `Private note` (`data-ckind`); switching keeps the text and is remembered as `app.page.kind` for the next composer. For a file note the switch is replaced by the caption `Private note on this file`.
- Range label (right-aligned, only for ranges; `rangeLabel`, code.js:338-342): same side → `L10–L12` (`old L10–L12` on `LEFT`); ends on different sides → `` `${old(startSide)}L${startLine}–${old(side)}L${line}` `` where `old(s)` is `"old "` for `LEFT`, e.g. `old L10–L12` (LEFT start, RIGHT end).
- `<textarea data-composer>` placeholders: comment → `Leave a comment: saved as a draft for your review`; note → `A private note: only you see it, and it's never posted to GitHub`; (ask → `What do you want to know about these lines? Claude checks the code around them; only you see it`).
- Footer: `± Suggest change` (only when kind is comment, not a file note, side `RIGHT` and range start side `RIGHT`; title "Suggest a change: these lines as they are, to edit. GitHub offers to commit it"), hint `⌘↵ to save · esc keeps it for later` (`Ctrl` off macOS; `MOD` in `palette.js:6`), `Cancel`, primary button `Save draft` / `Add note` (/ `Ask Claude`).
- `± Suggest change` inserts at the caret `` ```suggestion\n<current new-side lines of the range>\n```\n `` (prefixed with `\n` if the caret is not at a line start) and puts the caret at the end of the last line inside the block; if the lines aren't loaded: toast "Those lines aren't loaded: open more of the file around them, and try again." (5 s) (code.js:204-215).

**Keys in the textarea** (code.js:1176-1181; keydown is stopped from propagating): `⌘/Ctrl+Enter` saves; `Escape` closes **keeping the text as an unfinished draft**. The `Cancel` button **discards** (code.js:1041). The text is mirrored into `app.page.composing.text` on every input so re-renders rebuild the box (code.js:1154); `keepplace.js:5-11` restores focus, caret and scrollTop of `textarea[data-composer|data-rbox|data-gedit]` across a re-render.

**Save (`saveComment`, code.js:1211-1227).** Empty text → composer just closes.

- Draft comment:
  `POST /api/comment` body `{ path, line: number, side, body: text.trim(), inDiff: boolean, startLine?: number, startSide? }` → `200` the stored `Comment` (server adds `id = crypto.randomUUID().slice(0, 8)`, pushes to `state.comments`, saves the state file; **no validation**, the body is stored as sent) (`server.ts:879-884`). Client pushes it into `app.state.comments`.
- Private note on lines: `app.addNote({ body, path, line: number, side, startLine?, startSide? })` → `POST /api/notes` (6.7).
- If the composer was continuing a wip draft (`editing`), then `DELETE /api/comment/<oldId>` (errors only toasted).
- Then `emit("comments")`. On failure the composer reopens with the text and `app.fail(e)` toasts.

**Unfinished ("wip") drafts (`keepDraft`, code.js:321-333).** On `Escape`, and also on any `app.setFocus()` (moving to another step; a whole-file note composer survives this) or `app.setLevel()` change while a composer is open (`core.js:290-291, 305`, via `app.keepDraft`, `main.js:122`): if text is non-empty and kind isn't ask:
- file note → saved straight away as a real note (`addNote({ body, path })`);
- otherwise `POST /api/comment` with `{ path, line, side, body, inDiff, wip: true, kind?: "note", startLine?, startSide? }`; then the replaced draft (if `editing`) is deleted. If saving fails the composer stays open with its text.
- A wip comment renders as a draft thread tagged `unfinished` / `unfinished draft` with `Continue`; a wip note (`kind: "note"`) renders as a floating note labelled `unfinished note` with `Continue`. Wip entries are never submitted (`!c.wip && c.kind !== "note"` filter on both client and server) and survive a submit.

**Delete a draft** (`data-del`, code.js:1072-1082; also the trash button in the submit dialog, chrome.js:415-427): `DELETE /api/comment/<id>` → `{ ok: true }`; then removed from `app.state.comments`, and `app.offerUndo("Draft deleted", …)` whose undo re-`POST`s `/api/comment` with the same fields minus `id` (so it comes back with a new id).

There is no "edit a finished draft" request: a finished draft can only be deleted (and rewritten); only wip drafts have `Continue`.

### 6.6 Floating notes on lines (comments.js:307-337)

Line notes are not rendered under the row: each code box has a `.nlayer`; `notesFor(app, keys)` returns the notes for the line keys the box shows and `placeNotes` absolutely positions each at its row's `offsetTop` (the last matching row; stacked with a 4 px gap, never overlapping; hidden if its row isn't rendered).

- Collapsed: an icon-only button `fnote slim`, title `Your private note: <first 140 chars>`.
- Open: header `private note` / `unfinished note`, ` · L<start>–L<line>` for a range, relative time, `Continue` (wip), `✕` (title `Delete`; `data-delnote=<noteId>` for a real note, `data-del=<commentId>` for a wip one), `–` fold button; body via `md()`.

### 6.7 Private notes API (core.js:252-265, server.ts:893-905)

- `POST /api/notes` body `{ body, path?, line?, side?, startLine?, startSide? }` → `200 PrivateNote`. Server builds `{ id (8 hex chars), body, createdAt: ISO now, path? , line+side (only if line truthy), startLine+startSide (only if line && startLine) }`. Scope by fields: line note (`path`+`line`), whole-file note (`path` only), PR note (neither).
- `DELETE /api/notes/<id>` → `{ ok: true }`. Client then offers undo (`"Note deleted"`) which re-adds the note without `id`/`createdAt`.
- Both emit `"comments"`.

Other places notes appear:
- **File notes** above a file's code: section `Your notes on this file · N`, each `You · private note` with `✕` (title `Delete note`), plus the composer when writing one (code.js:365-370).
- **Notes dialog** (key `M`, "Your notes"; chrome.js:477-495): heading `Your notes`, text `Private: only you see these. They're never posted to GitHub.`, section `On this PR` listing PR-level notes (time ago + `✕`), textarea `#gnote` placeholder `A note about the whole PR.  ⌘/Ctrl+Enter to add`, buttons `Add note` (→ `addNote({ body })`) and `Done`; section `On code` listing notes with a path sorted by path then line, each labelled `<basename>[:<line>]` (+ ` · whole file`), clicking one jumps to `app.pidAt(path, line)`.
- (The separate single "parked thought" is `state.note` via `POST /api/note { note }` — not a private note; see the shell section.)

### 6.8 Replying, editing, deleting, resolving (posted at once)

All four act on GitHub immediately (no draft), are refused with `400 { ok:false, error }` for a local review, and reset the server's cached conversation.

**Reply** (comments.js:123-155). `Reply…` opens a box under the thread: your avatar, `<textarea data-rbox="<rootId>" placeholder="Reply…">`, hint `⌘↵ posts · esc closes`, `Cancel`, `Reply` (label `Posting…` while in flight). Text is kept in `commentState.replies` (Map root id → text). `Escape` closes the box only if it's empty, otherwise just blurs (text kept); `Cancel` drops it.
- `POST /api/conversation/reply` body `{ body: string, to: "<root comment id, digits>" }` → `{ ok: true, url }`; errors `400 { ok:false, error }`: `"Nothing to post"`, `"to must be the id of a review comment"`, the local-review message, or gh's error text. Server calls `POST repos/{owner}/{repo}/pulls/{number}/comments/{to}/replies` and re-reads the discussion.
- Client then `GET /api/discussion` → `{ comments: GDiscussion[], outdated: GOutdated[] }` and replaces `graph.discussion` / `graph.outdated`.
- Failure toast: `Couldn't post the reply: <error>` (8 s).

**Edit your own posted comment** (comments.js:187-215). `Edit` swaps the body for `<textarea data-gedit="<id>">` (caret at end), hint `⌘↵ saves · esc cancels`, `Cancel`, `Save` (`Saving…`). `Escape` cancels.
- `POST /api/posted/edit` body `{ kind: "review", id: "<comment id>", body }` → `{ ok: true, comments: GDiscussion[], outdated: GOutdated[] }`. Errors: `400` `"kind must be review or issue, and id a comment's id"`, `"Nothing to save: delete it instead"`, local review; `403` `"GitHub won't let you edit it: only its author (or a repo admin) can"`; else `400` with gh's message. Server: `PATCH repos/{o}/{r}/pulls/comments/{id}` (`issues/comments/{id}` for `kind: "issue"`, used by the Conversation view).
- Failure toast `Couldn't save it: <error>`.

**Delete your own posted comment** (comments.js:216-234). Two clicks: first sets `commentState.confirm = id` (button reads `Delete it? Click again`), which expires after **4000 ms**; second sends
- `POST /api/posted/delete` body `{ kind: "review", id }` → same response shape as edit; `403` text uses "delete". Server: `DELETE` on the same REST path.
- Failure toast `Couldn't delete it: <error>`.

**Resolve / unresolve** (comments.js:108-122).
- `POST /api/thread` body `{ thread: "<thread GraphQL node id>", resolved: boolean }` → `{ ok: true, comments, outdated }`. Errors: `400` `"thread must be a review thread's node id, and resolved true or false"`, local review; `403` `"only the PR's author or someone with write access to <owner>/<repo> can resolve its threads"`; else `400`. Server runs `resolveReviewThread` / `unresolveReviewThread` and re-reads the discussion.
- Client replaces `graph.discussion`/`outdated` and deletes the thread's own open/collapsed override, so a newly resolved thread collapses (resolved default) and an unresolved one follows its file. Failure toast `Couldn't resolve it: …` / `Couldn't unresolve it: …`.

**Unresolved navigation** (comments.js:158-186). `unresolved(app)` = GitHub threads that are not resolved, not pending, not whole-file, in a file on screen and mappable to a page (`app.pidAt(path, line)`), sorted by walk position then line; followed by unresolved outdated threads in files on screen. Top bar pill `N unresolved` (tooltip "Go to the next unresolved thread"). Key `N` → `nextUnresolved`: the one after the last visited (wrapping), else the first at or after the current focus; an outdated one sets `app.convTarget = id` and switches to the Conversation view; otherwise (switching to Diff if currently in Conversation) the thread is forced open, `setFocus(pid, { level: 2 })`, and after 60 ms it's scrolled to centre and flashed (`cflash`). None: toast `No unresolved threads: every GitHub thread here is resolved.` (4 s).

### 6.9 Reactions (reactions.js)

Eight kinds, in this order: `THUMBS_UP 👍 "+1"`, `THUMBS_DOWN 👎 "-1"`, `LAUGH 😄 "Laugh"`, `HOORAY 🎉 "Hooray"`, `CONFUSED 😕 "Confused"`, `HEART ❤️ "Heart"`, `ROCKET 🚀 "Rocket"`, `EYES 👀 "Eyes"`.

`reactionsHtml(node, list)` renders nothing without a `node` id; otherwise a chip per kind with `count > 0` (emoji + count, highlighted `on` when `mine`, title `<Name>` + ` · you reacted; click to take it back`) and a smiley button (`aria-label`/title `Add a reaction`) that toggles a menu of all eight (only one menu open at a time; any outside click closes it).

Click on a chip or menu entry: the button is disabled and
- `POST /api/react` body `{ subject: "<GraphQL node id>", content: "<KIND>", on: boolean }` (`on` = add when you haven't reacted, remove when you have) → `{ ok: true, reactions: Reaction[] }` (only kinds with count > 0). Errors `400 { ok:false, error }` (validation: `subject` matches `^[\w-]+$`, `content` one of the eight, `on` boolean; local review; gh error). Server runs `addReaction` / `removeReaction` and patches `discussion[].reactions` on its graphs.
- Client: `setReactions` replaces the reactions of the discussion comment with that `node` and redraws (comments.js:241-244). Failure toast `Couldn't react: <error>` (6 s).

### 6.10 Outdated threads and pending review

**Outdated** (`graph.outdated`): threads whose line the diff no longer has (REST comment with `line == null`, not a reply, not a whole-file comment; `git.ts:386-391`). They are never drawn in code. Above a file's code: button `◌ N outdated thread(s) (K unresolved | all resolved | resolved) on this file  Open in Conversation →` (the parenthesis only when some are resolved; resolved ones are dropped when `settings.resolved === "hidden"`) with title "Comments on lines this diff no longer has: read them in the Conversation view". Click sets `app.convTarget` to the first unresolved one's id (else the first) and switches to the Conversation view, which opens and centres that thread (code.js:350-356, 995-996).

**Pending review** (`graph.pending`, comments with `pending: true`): a review you started on github.com and haven't submitted. Its comments appear in `discussion` flagged `pending` (not for a single-commit review), render with the `pending` tag, have **no** Reply/Resolve footer and no reactions row, and are excluded from `unresolved`. Submitting from Bobby adds your drafts to that review and submits it (6.11).

**Discussion refresh.** Server `watchPr` re-reads review comments every 60 s (skipped if no page polled in 3 min) and bumps `discussionAt` when the signature (id, line, body length, resolved, thread id per comment/outdated thread) changes (`watch.ts:19-49`). The page's `/api/status` poll (10 s visible / 60 s hidden when idle) compares `discussionAt`; on change it `GET /api/discussion`, replaces `graph.discussion`/`outdated`, emits `"comments"`, and toasts `N new comment(s) from <authors>.` (6 s) for ids it hadn't seen that aren't yours (`main.js:297-308`). Note: `/api/discussion` does not return `pending`; `graph.pending` only changes on load and after a submit.

### 6.11 Submitting the review (chrome.js:429-474, server.ts:907-936, submit.ts)

**Dialog** (key `s`, "Submit review"; also `Review changes…` in the Conversation view).
- Local review: dialog `Nothing to post to` — "This is a local review of ⎇ <branch>, with no PR behind it, so your N draft(s) and notes stay here. Open a PR and review it with `bobby <number>` to post a review on GitHub.", list of drafts `· path:line <first 70 chars>`, `Close`.
- Otherwise heading `Submit review`; optional pending paragraph `You started this review on GitHub, with N comment(s): they're submitted with it, and its summary is below.`; then `N draft comment(s) will be posted together.` or `No draft comments.`, plus ` Your N private note(s) stay here and aren't posted.` and ` N unfinished draft(s) stay(s) behind: finish them/it with Continue to include them/it.`
- `<textarea id="rbody" placeholder="Summary (optional for Approve)">`, prefilled with `graph.pending.body` on first open.
- Draft list: `path:line`, body, a destination hint — nothing when inline; `goes on its file` (title "Its lines aren't in the diff, so it's a comment on the whole file, saying which lines") when not inline but the file is in `graph.files`; `goes in summary` otherwise — and a trash button (`Delete this draft`).
- Buttons: `Comment` (primary, `COMMENT`), `Approve` (`APPROVE`), `Request changes` (`REQUEST_CHANGES`), `Cancel`. An error from the last attempt shows below; the typed summary is kept.

**Inline rule (identical on client and server).** `lines` = set of `"<file>:RIGHT:<n>"` for every hunk line with `n != null && t !== "-"` and `"<file>:LEFT:<o>"` for every line with `o != null && t !== "+"`; **when reviewing one commit (`pr.commit`) only `"<file>:RIGHT:<n>"` of `+` lines**. A draft is inline iff `c.inDiff && lines.has(path:side:line) && (!c.startLine || lines.has(path:(startSide ?? side):startLine))`.

**Request.** `POST /api/submit` body `{ event: "COMMENT" | "APPROVE" | "REQUEST_CHANGES", body: string }` (drafts are taken from server state, not sent). All submit buttons are disabled and a module flag blocks a second submit while one is in flight.

Response:
```ts
// 200
{ ok: true, url: string, discussion?: GDiscussion[], outdated?: GOutdated[], pending?: PendingReview | null }
// 400
{ ok: false, error: string, comments?: Comment[] /* state.comments now: what didn't land */, discussion?, outdated?, pending? }
```
Validation errors (400): `"event must be COMMENT, APPROVE or REQUEST_CHANGES, and body a string"`; `"This is a local review with no PR, so there's nowhere to post. Your drafts stay here."`. `discussion/outdated/pending` are present only if the re-read of GitHub succeeded.

Client after success: `state.comments` keeps only `wip` or `kind === "note"` entries; `graph.discussion`/`outdated`/`pending` replaced when `discussion` is present (`pending` deleted when null); emit `"comments"`; dialog `Review posted ✓` with the review URL as a link and `Close`. After failure: `state.comments = r.comments` if given (a half-finished submit has already removed what landed), graph updated the same way, dialog reopened with the error and the summary text.

**What the server posts** (`submitReview`, submit.ts:47-87). `ready` = `state.comments` without wip and without `kind:"note"`. Split into:
- `lines` — inline drafts;
- `files` — not inline but the path is one of `graph.files` → a **whole-file comment** whose body is `On [<label>](<link>):\n\n<body>` where label is `L12`, `L10–L12`, or `old L…` for `LEFT`, and link is `https://github.com/<o>/<r>/blob/<headSha, or baseSha for LEFT>/<encoded path>#L10-L12`;
- `untouched` — neither → appended to the review body as
  `**Notes on code this PR doesn't touch**\n- \`path:start-line\`: body` (one bullet each), after the trimmed summary, joined by a blank line.

Then it reads your pending review on GitHub now (GraphQL, `reviews(states: PENDING, first: 1)`):
1. No pending review and no `files` → **one REST call** `POST repos/{o}/{r}/pulls/{n}/reviews` with `{ commit_id: headSha, event, body, comments: [{ path, line, side, body, start_line?, start_side? }] }` (`start_side` defaults to `side`). If the call errors but a review by you on that commit with the same body submitted < 10 minutes ago exists, it counts as success. All ready drafts are then removed from state.
2. Otherwise GraphQL: if no pending review, `addPullRequestReview(pullRequestId, commitOID: headSha, threads: [...lines])`; else each line draft is added with `addPullRequestReviewThread(..., subjectType: LINE)` unless an identical comment (same path, line, trimmed body) is already in the pending review; each file draft with `subjectType: FILE`; finally `submitPullRequestReview(review, event, body)`. Each draft is removed from state (and the state file saved) as soon as it's on GitHub, so a retry after a mid-way failure never double-posts.

Answer is the review's URL. Private notes are never read by submit.

### 6.12 Markdown and sanitising (comments.js:350-451)

For a native port the rules are:

- `md(src, ctx)`: fenced blocks ``` ```lang\n…``` ``` are pulled out first (highlighted with hljs when the language is known; `suggestion` gets the heading `Suggested change`, or the before/after block when `ctx.orig` lines are supplied); everything else is HTML-escaped, then a whitelist of bare tags is restored (`details summary b i em strong code p sub sup ul ol li blockquote kbd`, `<br>`), every other tag and HTML comments dropped. Inline: `` `code` ``, `**bold**`, `*em*`, `[label](ref://head|base/<path>#L<a>[-L<b>])` code references (LLM; open in the code viewer), `[text](http(s)://…)`, bare http(s) URLs. Block: tables (`|` row followed by a `|---|` row), list items (`-`, `*`, `1.`; task boxes `[ ]`/`[x]` → `☐ `/`☑ `) all rendered as `<ul>`, headings `#`–`######` (one style, `.ch`), `>` blockquotes, blank line → `<br>`; trailing breaks trimmed, 3+ collapsed to 2.
- `ghHtml(html)`: GitHub's `bodyHTML` parsed and cleaned: removes `script, style, iframe, frame, object, embed, form, link, meta, base, foreignObject, template, noscript, button, textarea, select`, heading anchor links; strips `on*`, `style`, `id`, `name` and any `class` not starting `highlight`, `pl-`, `task-list`, `contains-task-list`; URL attributes kept only for `http(s):`, `mailto:`, `#`; root-relative ones are prefixed with `https://github.com`; others removed; links open in a new tab; checkboxes disabled; images lazy.
- Avatars: `GET /api/avatar?u=<login | https://avatars.githubusercontent.com/… | https://github.com/…>` (global route, not under `/r/…`): image bytes, cached a week (`cache-control: max-age=604800`), `400 "not a GitHub avatar"` for other hosts, `404 "no avatar"` when it can't be fetched; requested at `s=64`.

## 7. Keyboard shortcuts

### 7.1 How a key becomes an action (review page)

Keys are bound to **action ids** (`public/app/keys.js:5-63`). The user's own bindings live in `settings.keys: { [actionId]: string[] }`, each entry *replacing* that action's defaults; only entries that differ from the defaults are stored (`tidy`, `keys.js:104-111`). `keysOf(settings, id) = settings.keys?.[id] ?? defaults` (`keys.js:67`). A key belongs to at most one action: binding it takes it from whichever action had it (`bind`, `keys.js:85-91`). Everything that prints a key (hints, help sheet, palette, tour, tooltips) reads the first binding via `keyHtml` / `keyName`; an action with no key prints `unbound`.

**Key string of an event** (`keyOfEvent`, `keys.js:118-122`):
- Ctrl held → `"Ctrl+" + key` (single characters lower-cased), e.g. `Ctrl+1`, `Ctrl+.`
- Shift + physical `Digit1` → `"!"` (whatever the layout prints)
- Shift + a named key (length > 1: arrows, Enter…) → `"Shift+<key>"`
- otherwise `event.key` as is (`"j"`, `"J"`, `"?"`, `" "`, `"Enter"`, `"ArrowLeft"`): a printed character already carries its shift.

There are no chords, sequences or count prefixes.

**Dispatch order** — one `keydown` listener on `document` (`main.js:469-495`):
1. `⌘K` / `Ctrl+K` (no alt/shift): toggle the command palette. Not opened over another dialog or from a `textarea`/contenteditable. Not rebindable.
2. A dialog (`#overlay`) is open and key is `Escape` (no modifiers): close it — even from a text box inside it.
3. Ctrl held (no meta/alt/shift), not typing, no dialog, inspector closed: look up `Ctrl+<key>`; run and `preventDefault` if bound; **always stop here**.
4. Ignore the key if the target is `input, textarea, [contenteditable]`, or meta/ctrl/alt is held.
5. `Enter`/`Space` on a keyboard-focused control (`button, a[href], select, summary, [role=button]` matching `:focus-visible`) is left to the control. (A control focused by a mouse click is not `:focus-visible`, so Space still turns the page.)
6. A dialog is open: `Enter` closes it; every other key is ignored.
7. The inspector window is open: only its own keys (§7.4) and `Escape` (step back / close); every other key is ignored.
8. A tour callout is open: `Enter`, `Escape`, and with several steps `←` `→` belong to it (§7.4); other keys continue.
9. `Escape` unwinds the innermost thing first (`escapeCode`, `code.js:285-300`): inspector peek (one step back, then closed) → an open comment composer (closed) → a line selection (cleared). Only if none of those applied does it fall through to its binding (`zoomOut`).
10. `press(keyOfEvent(ev))`: `actionFor(settings, key)`; if nothing is bound and the key is `Shift+<named>`, retry with the unshifted key (so Shift+Enter acts as Enter). If an action runs, `preventDefault`.

**Running an action** (`runAction`, `main.js:394-401`): the mounted view's own handler `view.keys[id]` wins, else the view's handler for the fallback id, else the shell's `ACTS[id]`, else the shell's fallback. Fallbacks: `back→left`, `forth→right`, `treeUp→up`, `treeDown→down`. Each keyboard use increments `settings.hintUses[id]` (saved when it reaches 5; a hint is hidden once used 5 times when `settings.hints === "fade"`); palette runs don't count.

**Keys that cannot be bound** (`bindable`, `keys.js:114-115`): lone modifiers, `CapsLock`, `Tab`, `Dead`, `Unidentified`; anything with Meta or Alt; `Ctrl+Shift+…`; `Ctrl+K`.

**Display names** (`keys.js:71-74`): `Enter→enter`, `Escape→esc`, `" "→space`, arrows `← → ↑ ↓`, `!→shift 1`, `Tab→tab`, `Backspace→⌫`, `Delete→del`; `Shift+X → shift X`, `Ctrl+X → ctrl X`; each word in its own key cap.

### 7.2 Actions and default keys (scope: review page, not typing, no dialog)

Titles are the exact strings shown in the help sheet, the keys editor and the palette (`keys.js:7-62`). "Shell default" is `ACTS` in `main.js:404-431`; view overrides are in §7.3.

| Default key(s) | Action id | Title (exact) | Shell default behaviour |
|---|---|---|---|
| `j`, `Space` | `next` | Next page | `app.step(1)` along the walk |
| `k` | `prev` | Previous page | `app.step(-1)` |
| `←` | `left` | Back along an edge: in Diff, a node that leads into this one (Outline: parent) | `app.step(-1)` |
| `→` | `right` | On along an edge: in Diff, a node this one leads into (Outline: first nested page) | `app.step(1)` |
| `↑` | `up` | Previous page at the same level (Outline: row; Diff: the node above) | `app.step(-1)` |
| `↓` | `down` | Next page at the same level (Outline: row; Diff: the node below) | `app.step(1)` |
| `Shift+←` | `back` | Back: in Diff, the node you were on before (elsewhere, as ←) | as `left` |
| `Shift+→` | `forth` | Forth: in Diff, the node you came back from (elsewhere, as →) | as `right` |
| `Shift+↑` | `treeUp` | As ↑ | as `up` |
| `Shift+↓` | `treeDown` | As ↓ | as `down` |
| `J` | `nextCore` | Next core | `app.stepCore(1)` |
| `K` | `prevCore` | Previous core | `app.stepCore(-1)` |
| `!` (Shift+1) | `entry` | Back to the entry point, where a load starts | `setFocus(entryPoint().pid, { level: 1 })` |
| `n` | `nextUnreviewed` | Next unreviewed page | `app.nextUnreviewed()` |
| `F` | `nextFlagged` | Next flagged page | `app.nextFlagged()`, else 5 s toast `Nothing flagged yet. Skim at the core level and press <flag key> on anything worth a closer look.` |
| `N` | `nextUnresolved` | Next unresolved GitHub thread | `nextUnresolved(app)`, else 4 s toast `No unresolved threads: every GitHub thread here is resolved.` |
| `Enter`, `+`, `=` | `zoomIn` | Zoom in: overview → core → page | `setLevel(level + 1)` |
| `Esc`, `-`, `_` | `zoomOut` | Zoom out (esc also closes what's open first) | `setLevel(level - 1)` (after the Escape unwinding of §7.1 step 9) |
| `f` | `focus` | Focus mode: what you're on fills the screen; again to go back | view only |
| `d` | `fit` | Fit: the file you're on, as wide as it goes with its top at the top (as a double-click in the file tree); again to go back | view only (Diff) |
| `g` | `fullScreen` | Details: the page on its own, with what it relies on and affects; again to go back | view only |
| `e` | `expand` | Open collapsed code, then more context | `expandAll` on the focused page's code, if it is on screen |
| `v`, `Ctrl+.` | `nextView` | Next view, to the right: Conversation, Map, Lens, Outline, Flow, Diff | next available view, wrapping |
| `Ctrl+,` | `prevView` | Previous view, to the left | previous view, wrapping |
| `Ctrl+1` | `view:conversation` | Switch to Conversation | `switchView` (only if the review has that view) |
| `Ctrl+2` | `view:map` | Switch to Map | (LLM view) |
| `Ctrl+3` | `view:lens` | Switch to Lens | |
| `Ctrl+4` | `view:outline` | Switch to Outline | |
| `Ctrl+5` | `view:flow` | Switch to Flow | |
| `Ctrl+6` | `view:diff` | Switch to Diff | |
| `l` | `layout` | Diff layout: inline or split | `app.toggleLayout()` |
| `t` | `files` | Show or hide the file tree | `chrome.toggleFiles()` |
| `T` | `tests` | Show or hide test files, in every view | flip `settings.tests` `show`⇄`hide` |
| `G` | `generated` | Show or hide generated files, in every view | flip `settings.generated` `show`⇄`hide` |
| `U` | `untouched` | Show or hide unchanged code the changes rely on or affect, in every view | flip `settings.untouched` `hide`⇄`show` |
| `C` | `comments` | Show or collapse every comment in the PR | `togglePR(app)` |
| `a` | `reviewed` | Looks good: mark reviewed and move on | `mark(focus, "reviewed")` then `nextUnreviewed()` |
| `u` | `unmark` | Un-mark this page | `mark(focus, null)` |
| `x` | `flag` | Flag or unflag, to come back to | `mark(focus, flagged ? null : "flagged")` |
| `]` | `lineDown` | Select the next line, to comment on | `moveLine(+1)` |
| `[` | `lineUp` | Select the previous line | `moveLine(-1)` |
| `}` | `lineDownMore` | Grow the selection down | `moveLine(+1, extend)` |
| `{` | `lineUpMore` | Grow the selection up | `moveLine(-1, extend)` |
| `c` | `comment` | Comment on a line (the selected ones, else the likeliest) | `startComment` |
| `m` | `note` | Private note on a line: only you see it | `startComment(…, "note")` |
| `q` | `ask` | Ask Claude about the selected lines (else the likeliest) | (LLM) |
| `Q` | `claudeReview` | Review with Claude: what it's doing, or its findings once it's done | (LLM) |
| `M` | `notes` | Your notes | `chrome.notes()` dialog |
| `p` | `park` | Park a thought, shown when you return | `chrome.park()` |
| `s` | `submit` | Submit review | `chrome.submit()` dialog |
| `R` | `switchTree` | Switch to Claude's tree, when it's ready | (LLM branch) `app.switchTree()` |
| `,` | `settings` | Settings | `chrome.settings()` |
| `?` | `help` | All keys | `chrome.help()` |

Groups for the help sheet / editor, in order: **Moving** (`next` … `zoomOut`), **Reading** (`focus` … `comments`), **Reviewing** (`reviewed` … `submit`), **Bobby** (`switchTree`, `settings`, `help`).

Line and comment actions (`lineDown/Up[More]`, `comment`, `note`, `ask`) need the focused node's code on screen (`app.pageEl` connected). If it isn't, they first `setLevel(2)` and run on the next tick (`main.js:403`, `414-416`).

### 7.3 View overrides (`view.keys`)

| View | Action | Behaviour |
|---|---|---|
| Diff (`diff.js:1023-1030`) | `left/right/up/down` | `moveFile(±1, 0)` / `moveFile(0, ±1)`: the neighbouring file node on the canvas |
| | `back` / `forth` | step through the trail of nodes visited (history) |
| | `focus` | below level 2: toggle fill; at level 2: `setLevel(1)` then fill after 60 ms |
| | `fit` | below level 2: fit; at level 2: `setLevel(1)` then fit after 60 ms |
| | `fullScreen` | at level 2 → `setLevel(1)`; else open the active file's details |
| | `zoomOut` | if filled and level < 2: un-fill; else `setLevel(level − 1)` |
| Flow (`flow.js:530-535`) | arrows | `move(±1, 0)` / `move(0, ±1)` on the canvas grid |
| | `focus` | toggle fill |
| | `fullScreen` | toggle level 2 ⇄ 1 |
| | `zoomOut` | if filled: un-fill; else level − 1 |
| Outline (`outline.js:211-216`) | arrows | `←` parent, `→` first nested page, `↑`/`↓` previous/next row |
| | `focus` | reading pane takes the whole width (toggle) |
| | `fullScreen` | toggle level 2 ⇄ 1 |
| | `zoomOut` | if filled: un-fill; else level − 1 |
| Lens (`lens.js:228-234`) | arrows | at level 0: all four switch core (`←`/`↑` previous, `→`/`↓` next); else `move` within the core |
| | `focus` | (goes to level 1 first if needed) toggle fill |
| | `fullScreen` | toggle level 2 ⇄ 1 |
| | `zoomOut` | if filled: un-fill; else level − 1 |
| Conversation (`conversation.js:386`) | `next`, `down` / `prev`, `up` | step to the next / previous item of the thread |
| Layered | — | none (shell defaults) |

### 7.4 Keys bound outside the action table

| Key | Where (scope) | Action | Source |
|---|---|---|---|
| `⌘K` / `Ctrl+K` | review page | toggle command palette | `main.js:470` |
| `↓` / `Ctrl+n`, `↑` / `Ctrl+p` | palette input | next / previous row (wraps) | `palette.js:35` |
| `Enter` | palette input | run the row | `palette.js:37` |
| `⌘/Ctrl+Enter` | palette input | open the row's `href` in a new tab (PR rows), else run | `palette.js:37,59` |
| `Esc` | palette input | close | `palette.js:38` |
| `Esc` | any shell dialog | close (works from its text boxes) | `main.js:476` |
| `Enter` | any shell dialog, focus not in a text box / tabbed-to control | close | `main.js:483-486` |
| `Tab` / `Shift+Tab` | any shell dialog | focus is trapped inside, wrapping | `chrome.js:316-322` |
| `⌘/Ctrl+Enter` | notes dialog, `#gnote` textarea | add the PR-level note | `chrome.js:42-44` |
| `Enter` / `Esc` | drift prompt input (`#drift`) in the toast | park the thought / hide the toast | `chrome.js:36-39` |
| any key | keys editor while recording | becomes the binding (capture phase, nothing else sees it); `Esc` cancels; unbindable keys are ignored | `chrome.js:370-383` |
| `⌘/Ctrl+Enter` / `Esc` | comment composer (`textarea[data-composer]`) | save the comment / close the composer (text kept as a wip draft) | `code.js:1176-1181` |
| `⌘/Ctrl+Enter` / `Esc` | reply box (`textarea[data-rbox]`) | post the reply / close (kept if it has text) | `code.js:1163-1168` |
| `⌘/Ctrl+Enter` / `Esc` | editing your posted comment (`textarea[data-gedit]`) | save / cancel | `code.js:1157-1162` |
| `⌘/Ctrl+Enter` / `Esc` | Conversation: comment / reply boxes | post; `Esc` on an *empty* reply box cancels it | `conversation.js:325-334` |
| `⌘/Ctrl+Enter` / `Esc` | Conversation: editing your own comment | save / cancel | `conversation.js:327-330` |
| hold `⌘` / `Ctrl` | review page | body class `inspecting`: inspectable names are marked; released on keyup / blur | `code.js:914-915` |
| `⌘/Ctrl`-click, `⌘/Ctrl+Shift`-click | on a name in code | inspect it / list its uses | `code.js:907-911, 1014-1023` |
| `↓`/`j`, `↑`/`k` | inspector showing a uses list | move the selected use | `code.js:727-731` |
| `Enter` | inspector uses list | expand/collapse the selected use in place | `code.js:733` |
| `o` | inspector uses list / a reference | open the selected use (or the reference) in the diff | `code.js:723,734` |
| `Esc` | inspector | one step back, then close | `code.js:285-290` |
| `Enter`, `→` / `←` / `Esc` | tour callout | next (or run its action) / back / end; arrows only with several steps | `tour.js:89-96` |
| `↑` / `↓` | commits dialog, focus on a commit row | focus the previous / next row | `commits.js:18-22` |
| `Shift`-click | commits dialog row / a code line number | extend to a range | `commits.js:88`, `code.js:1089` |
| `Esc` | gh setup modal | close (not while installing); all keys are kept from the page | `gh-setup.js:114-117` |

**Home page** (`home.js:243-262`; "typing" = focus in an `<input>`):
| Key | Scope | Action |
|---|---|---|
| `/` | not typing | focus the search box |
| `Esc` | typing | blur the box |
| `↓` | anywhere (from the box: blurs it first) | select next row (clamped at the last) |
| `↑` | anywhere | select previous row (clamped at 0) |
| `j` / `k` | not typing | as `↓` / `↑` |
| `Enter` | not typing, a row selected | open the row |
| `Enter` | in the box (form submit) | open the pasted PR, else the selected (or first) row |
| `o` (no modifiers) | not typing, a row selected | open the PR on GitHub in a new tab (no-op for local reviews) |
| `Shift+F10` or `ContextMenu` | not typing, a row selected | open the row's menu under it |
| `↑` / `↓` | row menu | cycle items |
| `Esc` / `Tab` | row menu | close, focus back to the row |
| ⌘/ctrl/shift/middle click | a row | browser default: the review in a new tab |

### 7.5 Key hints footer (`#keys`, `chrome.js:280-295`)

Per level, a list of `<keys> label` hints, in the user's keys; a hint is dropped when any of its actions is unbound, and (in `fade` mode) once every one of its actions has been used ≥ 5 times:
- level 0: `next prev` **step** · `zoomIn` **open core** · `nextView` **switch view**
- level 1: `next prev` **step** · `focus` **focus** · `fit` **fit** · `fullScreen` **details** · `flag` **flag for later** · `reviewed` **looks good →** · `comment` **comment** · `expand` **open / more** · `zoomOut` **overview**
- level 2: `next prev` **next / back** · `fullScreen` **back** · `reviewed` **looks good →** · `flag` **flag** · `comment` **comment** · `expand` **open / more** · `park` **park a thought** · `zoomOut` **zoom out**
- In the Diff view below level 2, `back forth` **back / forth** is inserted after the first hint.
Then always `<help> all keys` and `⌘K commands` (`ctrl k` off Mac), and the "New · …" chip (tour.js) at the far right. `settings.hints`: `"fade"` (default behaviour above), `"always"` (never dropped for use), `"never"` → only `<help> keys`.

### 7.6 Help sheet and keys editor (`chrome.js:324-383`)

- Help (`?`): heading `How the walk works`, the paragraph `Each core change comes with its surroundings, in this order: untouched code it relies on → changed code it relies on → the core → changed code it affects → untouched code it affects. Solid dots ● are changed code, hollow ○ are untouched, and ◆ is the core.`, then per group a table of `keys (joined by "or") | title`, then three fixed rows: `⌘K` — `Command palette: search every command, core, file and page`; `⌘-click` — `Inspect a name: where it's declared, its type and its code`; `⌘⇧-click` — `Where a name is used: in the diff first, then the PR's files, then the rest of the codebase`. Buttons `Got it`, `Customize keys`, `Take the tour`.
- Keys editor: heading `Keyboard shortcuts`, text `Click + and press a key to bind it; a key bound elsewhere moves here. Esc still closes what's open first. Saved for every review.` Per action: its key chips each with `✕` (remove), a `+` (then `press a key… esc to cancel`), and `reset` when customised (tooltip `Back to <defaults>`). After a bind that took a key from another action: `<key> was bound to <that title>; it's here now.` plus ` That action has no key left.` when so. Footer: `Reset all to defaults` (only when anything is customised) and `Done`. Every change is `saveSettings({ keys })`. Resetting one action removes its default keys from any other action's custom list (`keys.js:95-102`).

### 7.7 Diff view: keys and pointer bindings (from `views/diff.js`)

Keyboard and pointer bindings in views/diff.js and commits.js

Diff does not listen for keys itself. It returns a `keys` map of **action id → handler** (diff.js:1023-1030); the shell (`main.js:396`) runs `current.keys[id]` in preference to its own handler, and maps `back→left`, `forth→right`, `treeUp→up`, `treeDown→down` when the view has no handler for the first. Default keys are from `keys.js` and are user-rebindable (`settings.keys`).

| default key | action id | what Diff does | scope | file:line |
|---|---|---|---|---|
| `ArrowLeft` | `left` | `moveFile(-1,0)`: to the nearest file that leads into this one (`fileLinks.prev`); if none, the nearest file in the column to the left. Focuses that file's first visible section (else its first section). | Diff, any level | diff.js:973-989, 1024 |
| `ArrowRight` | `right` | `moveFile(1,0)`: nearest file this one leads into (`fileLinks.next`), else nearest in the next column | Diff | 1024 |
| `ArrowUp` | `up` | file above in the same column (column sorted by current y, so drags count) | Diff | 1024 |
| `ArrowDown` | `down` | file below in the same column | Diff | 1024 |
| `Shift+ArrowUp` | `treeUp` | no Diff handler → falls back to `up` | Diff | main.js:394-396 |
| `Shift+ArrowDown` | `treeDown` | falls back to `down` | Diff | main.js:394-396 |
| `Shift+ArrowLeft` | `back` | history back: previous file visited, at the section you were on | Diff | 1012-1025 |
| `Shift+ArrowRight` | `forth` | history forward | Diff | 1025 |
| `f` | `focus` | level <2: toggle "fill" (file fills the stage, code at 1.1×). Level 2: `setLevel(1)` then fill after 60 ms | Diff | 700-714, 1026 |
| `Escape`, `-`, `_` | `zoomOut` | if filled and level <2: un-fill; else `app.setLevel(app.level - 1)` | Diff | 1027 |
| `d` | `fit` | level <2: toggle "fit" (viewer at `fitScale`, top at 40px). Level 2: `setLevel(1)` then fit after 60 ms | Diff | 729-737, 1028 |
| `g` | `fullScreen` | level 2 → `setLevel(1)`; else open Details (level 2) on the active file | Diff | 1029 |

"Nearest" = minimising `|Δx| * 4 + |Δy|` between viewer positions (diff.js:977).

All other actions (`next`/`prev` = `j`/`k`/space, `zoomIn` = Enter, `layout` = `l`, etc.) are the shell's; Diff reacts to the resulting `focus`/`level`/`settings` updates.

Direct key listener:

| key | action | scope | file:line |
|---|---|---|---|
| `ArrowDown` / `ArrowUp` | move DOM focus to the next / previous commit row (`[data-cmt=i±1]`); default prevented | commits dialog, when a commit row has focus | commits.js:18-22 |
| `Enter` / `Space` (native button activation) | same as clicking the focused row (select / make range) | commits dialog | commits.js:88 |
| `Shift`+click on a commit row | extend the selection from its low end | commits dialog | commits.js:88, commitrange.js:29-32 |

Pointer / gesture bindings in Diff (for completeness):

| input | action | file:line |
|---|---|---|
| press-drag on canvas background (>4px) | pan | 887-915 |
| click on background (no drag) | disengage (leave the file) | 925 |
| pointerdown in a viewer's code | make that file active (reads its focus), engage | 860-867 |
| click on a header (not a button, no drag) | make that file active, engage | 916-924 |
| drag a header (>4px) | move the viewer on the canvas (kept for the session) | 870-876, 897-908 |
| double-click a header | Details (level 2) on that file | 892-895 |
| wheel / two-finger scroll | pan canvas; scrolls the code instead when engaged and over the active viewer's body, or when filled | 932-943 |
| ctrl+wheel (trackpad pinch), Safari `gesture*`, two-finger touch | zoom about the pointer (and pan, for touch) | 934-937, 945-968 |
| click `⤢` / `⤡` / `Mark viewed` / comments count / `✎` | Details / back to canvas (`setLevel(1)`) / `app.markFile` / `toggleFile` / `app.noteOnFile` | 630-641, 877-886 |
| click a rail card (level 2) | `app.setFocus(pid)` | 637-640 |

## 8. Other features

### 8.1 Commits picker / commit range (`public/app/commits.js`, `public/app/commitrange.js`)

**Data.** `GET <review>/api/commits` → `{ commits: PrCommit[] }`, oldest first, `PrCommit = { sha, parent, subject, author, at, merge }` (`git.ts:210-217`: `git log --first-parent --reverse base..head`; `parent` is the first parent, `""` if none; `at` ISO date; `merge` = has more than one parent). Always the **whole PR's** commits even when the review covers only some (`server.ts:570-580`). `{ commits: [] }` for a local review or a review with no checkout; `502 { error }` if git fails (the client treats any failure as an empty list). Loaded at init and again on every `graph` event, but only when `"<baseSha>..<headSha>"` changed; never for `pr.provider === "local"` (`commits.js:24-31`).

**Which commits this review covers** (`spanOf(list, pr)`, `commitrange.js:7-16`) → `[lo, hi]` indices or `null`:
- no `pr.commit` → `[0, n-1]` (whole PR)
- `hi` = index of `pr.commit.sha`; not found → `null`
- no `pr.commit.from` → `[hi, hi]` (one commit)
- `pr.commit.from === list[0].parent` → `[0, hi]`
- else `before` = index of `pr.commit.from`; valid when `0 <= before < hi` → `[before + 1, hi]`; otherwise `null` (force-push since, or a range starting off the first-parent line).

**Crumb** (`commitCrumb()`, `commits.js:34-42`): in the where-bar between the PR crumb and what follows; empty for local reviews or when there is no text. Text (`crumbText`): `short(sha)` = first **4** hex chars; a single commit shows `abcd`, a range `abcd...ef01` (three dots; first and last commit covered, oldest first). If `spanOf` is null but `pr.commit` exists: `rangeText(pr.commit.from ?? pr.commit.sha, pr.commit.sha)`; whole PR with no list loaded: nothing. Button `.crange[data-act="commits"]`, tooltip title `Commits`, tooltip detail `<what>. Click to choose which to review.`, where `<what>` is `All <n> commit(s) of this PR` (whole PR), `<n> of this PR's <total> commits` (part, span known), or `Part of this PR`. aria-label `Commits <text>. Choose which to review`.

**Dialog** (`openCommits()`, `commits.js:44-57`; dialog kind `"commits"`). If no commits loaded: toast `Couldn't read this PR's commits.` (6000 ms). Otherwise:
- heading `Commits`; hint `Click a commit to review it alone. Click another to review everything between the two.`
- ordered list (max-height 52vh, scrolls), one row button per commit `data-cmt="<index>"`: selection tick bar, `short(sha)` in code (title = full sha), subject (ellipsised), a `merge` chip when `c.merge` (title `A merge: reviewing it includes what it brought in`), then `<author> · <ago(at)>` (`ago`: `just now`, `Nm ago`, `Nh ago`, `Nd ago` under 30 days, else locale date; `comments.js:455-460`).
- buttons: primary `Review <rangeText(lo.sha, hi.sha)>` (disabled, title `This is what you're reviewing`, when the selection equals the current span); `All <n>`; `Cancel`.
- Initial selection = current span (or all if unknown), `anchor: null`; the first selected row is focused and scrolled into view. Selected rows have class `on` / `aria-pressed`.

**Selection rule** (`pick`, `commitrange.js:29-32`): state `{lo, hi, anchor}`. A click on row `i`: `from = anchor ?? (shift ? lo : null)`. If `from == null` → `{lo: i, hi: i, anchor: i}` (that commit alone, armed). Else → `{lo: min(from,i), hi: max(from,i), anchor: null}` (range, disarmed). So: first click selects one, second click makes a range with it, third click starts over; shift-click always extends from `lo`.

**Opening** (`openRange`, `commits.js:72-80`): closes the dialog, toasts `Opening <text>…`, then **global** `POST /api/open` with `{ arg }` (plain `fetch`, not the review-scoped `api()`), expects `{ id }` and navigates to `/r/<id>`; on `{ error }` or failure toasts `Couldn't open them: <message>` (8000 ms).
- `All <n>` → `arg = pr.url`, text `all <n> commits`.
- `Review …` → `argFor(commits, lo, hi, pr.url)` (`commitrange.js:24-27`):
  - whole list selected → `pr.url`
  - one commit → `<pr.url>/changes/<sha>`
  - range → `<pr.url>/changes/<commits[lo].parent>..<commits[hi].sha>` (two dots; the *parent* of the first commit, full shas)
- Server parsing (`git.ts:69-70`): `github.com/<owner>/<repo>/pull/<n>` optionally followed by `/(changes|commits|files)/<sha7-40>` and `..` or `...` plus a second sha → `{ commit }` or `{ from, commit }`.
- Resulting review id / page URL (`review.ts:50-54`): `/r/<owner>/<repo>/<number>` for the whole PR, `/r/<owner>/<repo>/<number>@<sha7>` for one commit, `/r/<owner>/<repo>/<number>@<from7>..<sha7>` for a range (7-char prefixes). The graph then has `pr.commit = { sha, from?, subject }`, `headSha = sha`, `baseSha = parent or from`.

**"Since your review"** is not in these files: it is `openSince()` and a pill in `chrome.js:159-173`. It uses the same mechanism — global `POST /api/open { arg: app.since.arg }` then navigate to `/r/<id>` — with pill text `Since your review · <n> commit(s)`, toast `Opening the <n> commit(s) since your review…`, and the same failure toast. (`app.since = { arg, commits, at }` comes from the shell.)

### 8.2 "Since your last review"

- Server (`server.ts:583-602`): `GET /r/<id>/api/since` → `{ ok: true, since: { sha, at, commits, arg } | null }`. Looks up your latest non-pending review on the PR (`gh api repos/<o>/<r>/pulls/<n>/reviews`, by your login), and answers a value only when its `commit_id` differs from the current `headSha`, is still an ancestor of it, and at least one commit lies between. `arg = "<pr.url>/changes/<sha>..<headSha>"`. Always `null` for a local review, a commit/range review, or without a clone. Cached per head.
- Client: asked once after boot (`main.js:342`); a value is kept as `app.since` and emits `"view"`.
- Top-bar pill (`chrome.js:172`): `Since your review · <n> commit(s)`, tooltip `Review only what changed since your review on <local date-time>: a review of those commits`.
- Palette command (`main.js:444`): `Review changes since your last review` / `<n> commit(s) since <local date>: just what they changed`.
- Action `openSince()` (`chrome.js:159-169`): toast `Opening the <n> commit(s) since your review…`, global `POST /api/open { arg: since.arg }` → `{ id }` → navigate to `/r/<id>` (id form `owner/repo/number@<from7>..<sha7>`); failure toast `Couldn't open them: <error>` (8 s).
- A range review is its own review: its own state file, marks and drafts (state.ts:32); `graph.pr.commit = { sha, from, subject }`; submit only anchors comments on `+` lines (§1.5).

### 8.3 Stacks (`public/app/stack.js`, `src/stack.ts`, `src/stackctx.ts`, routes `server.ts:463-524`)

A PR's stack is the chain of PRs it sits on and the ones built on it. Never for local reviews (`pr.provider === "local"` → no stack UI, `/api/stack` answers 404).

**Data** (`stack.ts:11-25`; the route adds `progress` and `drafts` per layer from recents):
```ts
type Layer = {
  number: number; title: string; url: string; author: string;
  state: "OPEN" | "CLOSED" | "MERGED"; draft: boolean;
  head: string; base: string;          // branch names
  headSha: string;
  decision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  unresolved: number;                  // unresolved review threads (of the first 100)
  checks: "SUCCESS" | "FAILURE" | "PENDING" | null;
  restack?: boolean;                   // not on the head of the open PR below any more
  progress: { done: number; total: number } | null;  // your review of that PR, from recents
  drafts: number;
};
type Stack = {
  source: "github" | "yours" | "branches";
  trunk: string;       // branch the bottom layer targets
  layers: Layer[];     // BOTTOM FIRST
  at: number;          // this PR's index in layers
};
```
**Where a stack comes from** (server, in priority order, `stack.ts:46-63`): (1) `github` — GitHub's native stack (`stackEntry`), if it has > 1 layer; (2) `yours` — a chain saved in `~/.bobby/stacks.json` (`{ "owner/repo": number[][] }`, bottom first, a PR in at most one); (3) `branches` — followed through branch names: an open same-repo PR whose head is this PR's base is below, the single open PR whose base is this PR's head is above (several → the stack stops there), up to 12 steps each way, never below the default branch. Fewer than 2 layers → `null`.

**Loading** (`stack.js:10-29`): at init `app.stack` is taken from a browser cache so the bar draws at once, then `GET /r/<id>/api/stack` replaces it; the dialog opening asks again with `?fresh`. No timer. Each time the set of `[number, headSha]` changes, the stack context is (re)loaded. Server caches the stack 60 s per review.
- Cache: `localStorage["bobby.stacks"]` = `{ "<owner>/<repo>" lower-cased: Stack[] }`, max 20 stacks per repo, one stack per PR (storing one evicts any cached stack sharing a layer). On read, the cached stack containing this PR number is used with `at` recomputed (`stack.js:33-47`). A native client can keep any equivalent cache or none.

**Where-bar crumb** (`stackCrumb`, `stack.js:93-102`), shown only when there is a stack: `‹` · `Stack <at+1>/<layers.length>` · `›`.
- `‹` goes to the layer below (`layers[at-1]`), tooltip `The PR below: #<n>` + its title; `›` to the layer above, `The PR above: #<n>`. A missing neighbour's arrow is disabled and invisible.
- The middle button opens the dialog; tooltip `Stack` / `<n> PRs on <trunk>, <source text>` with source text `GitHub's stack` | `defined by you` | `followed through branches`.

**Going to another layer** (`goTo(n)`, `stack.js:105-115`): if `n` is this PR, just close the dialog. Else toast `Opening #<n>…`, `POST /api/open` (**global**, not under `/r/`) `{ arg: <layer.url or https://github.com/<owner>/<repo>/pull/<n>> }` → `{ id }` → navigate to `/r/<id>`. Failure: 8 s toast `Couldn't open #<n>: <error>` (`Bobby couldn't open it` when no error text).

**Dialog** (`draw`, `stack.js:125-147`), title `Stack`:
- Layers listed **top first** (reverse of `layers`), then a last row for the trunk (its name in mono). Each row: a state dot (`open` green filled, `draft` hollow, `merged` purple `#a371f7`, `closed` red; tooltip `Open`/`Draft`/`Merged`/`Closed` — draft only applies to non-merged, non-closed), **`#<n>`** title, a small line `<author> · <head branch> · <how>` where how = `you're here` | `<done>/<total> reviewed[ · N draft(s)]` | `not opened in Bobby`, the flags, and an `Open` button (not on the current PR's row, which is highlighted).
- Flags, only for `state === "OPEN"` (`flags`, `stack.js:182-191`): `needs restack` (bad; tooltip `It isn't on the latest head of the PR below any more: rebase it onto that (gh stack rebase)`); one of `approved` (ok) / `changes requested` (bad) / `review required`; `<n> unresolved`; one of `checks failing` (bad) / `checks running` / `checks pass` (ok).
- No stack: `#<n> isn't in a stack: GitHub has none for it, and no open PR's branch leads to or from it. If it belongs with other PRs, define its stack: Bobby then shows each PR beside its neighbours.`
- "Next to merge" line (`nextToMerge`, `stack.js:194-200`), omitted for a `yours` stack unless this review has `pr.onto`: **`Next to merge: #<n>`**`, the lowest open PR.` then `Nothing in its way.` or `Waiting because <reasons joined by ", ">.` with reasons, in order: `it's a draft`, `it needs a restack`, `changes were requested`, `it needs a review`, `<n> thread is unresolved` / `<n> threads are unresolved`, `its checks fail`, `its checks are running`.
- Source hint: `github` → `From GitHub's stack. Change it on GitHub, or with gh stack.`; `branches` → `Followed through branches: each PR's base is the branch of the one below.`; `yours` → `Defined by you, in Bobby only: GitHub doesn't see it.` + the layering sentence below.
- Buttons: `Edit stack` (or `Define a stack` when none; absent for a `github` stack) · `Retarget on GitHub…` (only for `yours` with at least one retarget) · `Remove` (only `yours`) · `Done`.

**How `pr.onto` matters**: for a stack you defined, the server builds this PR's review against the head of the PR below it when this PR really contains that PR's commits (`layerOnto`, `stackctx.ts:195-203`): `pr.baseSha` becomes the merge-base with that PR's head and `pr.onto = <number below>`, so the graph is only this PR's own layer although GitHub still targets the trunk. Never for a commit review or a local review. The dialog's layering sentence (`layering`, `stack.js:149-155`):
- layer below's `head` equals this layer's `base` → nothing (GitHub already has it so);
- else `pr.onto` set → `#<n> is compared with the head of #<onto>, the PR below it, so you review only its own layer; on GitHub it still targets <base>.`
- else (there is a layer below) → `#<n> isn't built on #<below>'s commits, so it's compared with its base, as on GitHub.`
Saving a stack marks every open review of the same repo whose "PR below" changed with an update `{ headSha, detail: "stack changed", refresh: true }` (`server.ts:471-478`), which reaches the page through `/api/status` as the usual "refresh" offer.

**Editing** (`drawEdit`, `stack.js:202-214`; state `editing: number[]`, **top first**): title `Edit stack` / `Define a stack`; hint `Top first, the PR nearest <trunk | pr.baseRef | "the base"> last. Kept in Bobby only: GitHub doesn't see it.` Starts from the current layers reversed, or `[this PR]`. Each row: `#<n>` + title if known (this PR: its title and `this PR`), buttons `↑` (`Move up`), `↓` (`Move down`), `✕` (`Take out`; not for this PR). Add form: input placeholder `Add a PR: its number or link`, radios `on top` (default) / `below`, button `Add`. Accepted (`prNumber`, `stack.js:221-227`): `1234`, `#1234`, or a `github.com/<owner>/<repo>/pull/<n>` link in this repo. Client-side errors: `A PR's number (1234 or #1234) or its GitHub link`; `Only PRs in <owner>/<repo>: a stack lives in one repo`; `#<n> is in the stack already`. Buttons `Save` / `Cancel`.
- Save: `POST /r/<id>/api/stack { numbers }` with numbers **bottom first** (the edit list reversed) → `{ stack }` (the new stack, possibly `null`); the dialog returns to the list. `Remove`: same with `{ numbers: [] }`. A list of 0 or 1 removes the saved stack. Errors (HTTP 400 `{ error }`, shown under the form): `numbers: the stack's PRs, bottom first`, `PR numbers only`, `A PR can be in the stack once`, `The stack has to include #<n>`, `At most 24 PRs`, `<owner>/<repo> has no PR #a, #b`. GitHub failure → 502 `{ error }`. Note GitHub's own stack still wins over a saved one.

**Retarget on GitHub** (`drawRetarget` / `doRetarget`, `stack.js:157-179`; a GitHub write): candidates are each layer with `state === "OPEN"` whose layer below is also `OPEN` and whose `base !== below.head` → `{ number, from: base, to: below.head }`.
- Confirm screen, title `Retarget on GitHub`: `Sets each PR's base on GitHub to the branch of the PR below it, so GitHub too shows each one's own changes, and merges them in order. Everyone sees the change; you need write access to each PR.`, a list `#<n> <from> → <to>`, hint `Once they all are, the branches are the stack: Bobby follows them, and the stack you defined goes.`, buttons `Retarget <k> PR(s)` / `Cancel`.
- Go: button becomes disabled `Retargeting…`; `POST /r/<id>/api/stack/retarget {}` → `{ done: {number, to}[], failed: {number, error}[] }`; then the stack is re-read fresh and a result list shown: `#<n> now targets <to>` / `#<n> couldn't be changed: <error>`, with `Done`. If nothing failed and the stack was `yours`, the server deletes the saved stack (branches now define it). Request failure: button `Try again`, 8 s toast `Couldn't retarget: <error>`. Errors: 404 local; 400 `This PR isn't in a stack`.

**Stack context: what neighbours do with this PR's code** (`GET /r/<id>/api/stack/context`, `stack.js:52-59`, `stackctx.ts`):
```ts
type StackContext = {
  below: Record<string /* context node id */, { layer: number; lines: number[] }>;
  above: Record<string /* change node id */, Array<{ layer: number; kind: "changes" | "uses"; path: string; line: number; text: string; name?: string }>>; // ≤ 6 per node
};
// or { pending: true } after 8 s of server work, or { error } with 502
```
Empty (`{ below: {}, above: {} }`) for local reviews, commit reviews, no clone, or no stack. On `pending` the page asks again every **3000 ms**, up to 20 tries. When non-empty the code re-renders (same event as comments). `below[id]`: unchanged context code whose lines were mostly written by a lower layer. `above[id]`: where an open layer above changes this node's lines further (`changes`) or uses a name this node adds (`uses`).
- Page note at a page's head (`stackNote`, `stack.js:66-81`):
  - below: **`From #<layer>`**`, lower in the stack and still open: lines <a>–<b> of this code are that PR's, so they're under review there, not on <trunk> yet.` (single line: `line <a>`); if that layer is merged/closed: `…, lower in the stack: … are that PR's, already merged.` Button `Open #<layer>`.
  - above: **`Later in the stack`** then a list: `#<layer> changes this further, at <file>:<line> <text>` or `#<layer> uses <name> in <file>:<line> <text>` (file = basename, full `path:line` as tooltip), then one `Open #<layer>` button per distinct layer.
- Section chip in file views (`stackChip`, `stack.js:83-90`): `from #<layer>` (tooltip `<lines> of this code are #<layer>'s, lower in the stack`) or `#<a>, #<b> builds on this` (tooltip: one line per hit, `#<layer> changes this further at <path>:<line>` / `#<layer> uses <name> at <path>:<line>`).
Both resolve the node via `app.nodeOf(placementId).id`.

**Palette entries**: `Stack…` / `Define this PR's stack…`, `Open the PR below in the stack`, `Open the PR above in the stack` (see Command palette).

### 8.4 Viewed files sync

See §5.12: `viewed.js` mirrors "every page of the file is reviewed" to GitHub's per-file Viewed checkbox (`GET`/`POST /api/viewed`), for whole-PR reviews only. On load GitHub's `VIEWED` files are marked reviewed locally (`DISMISSED` = not viewed); afterwards each local change of a file's read state is pushed.

### 8.5 Update notice

The server checks GitHub releases at start and every 6 h (`updates.ts:12,120-126`), unless env `BOBBY_NO_UPDATE_CHECK` is set or setting `updates === "off"`. A newer release becomes `app.release: { version, tag, url, how }` (`how` = `bobby update` for a release binary, `git pull && bun install` from source).
- Home: `GET /api/home` → `release` (or `null`) → header pill `Update · <version>` (`home.js:31`).
- Review: every `/api/status` poll carries `release`; when its version differs from what the page holds (`main.js:288-296`) the top bar gets a pill `Update · <version>` linking to `release.url` (tooltip `Bobby <version> is out. Update with: <how>`, `chrome.js:171`), and, once per version per browser (`localStorage["bobby.release.told"]`), a 15 s toast: **`Bobby <version> is out`** / `Update with <how>, then start Bobby again. What's new` (link to `release.url`).
The UI never installs an update itself.

### 8.6 gh setup (`public/app/gh-setup.js`, `src/github.ts`, `server.ts:404-429`)

Two entry points: `offerGh({ force, then, onReady })` — a modal overlay (`.cs-overlay`, z-index 60) — and `mountGh(container, { onReady, onSkip })` — inline in the welcome page. `offerGh` first does `GET /api/gh`; if ready it just opens `then` (if any) and shows nothing; it shows the dialog only when `force` or the status has `ask: true` (`ask = !ready && !dismissed && settings.gh !== "never"`). It is offered automatically on the home page (after load) and in a review 1500 ms after start, retried every 2000 ms (up to 150 times) while a dialog or the tour is open (`main.js:501-505`); forced from the home header button, the review's Settings (`GitHub CLI…`), the palette command `Set up GitHub CLI`, and when `/api/open` answers `setup: "gh"`.

Status type (`GET /api/gh`, and the body of every POST below):
```ts
type GhStatus = {
  installed: boolean; version?: string;
  loggedIn: boolean; login?: string;
  step: "idle" | "installing" | "login";
  code?: string; url?: string;   // only while step === "login"
  error?: string;                // why the last step failed (sticky until the next step starts)
  log?: string;                  // last 6 install log lines joined by \n, only while installing
  dismissed?: true;              // "not now", for this server run
  ask: boolean;
}
```
States, in the order they are tested (`body()`, `gh-setup.js:69-91`):
1. `step === "installing"` — `Installing GitHub CLI…`, `Bobby is downloading gh from GitHub's releases.`, a log box (`st.log` or `Starting…`). No buttons; backdrop click and Esc are ignored.
2. `!installed` — `Set up GitHub CLI?`; why-text: `Bobby reads PRs and posts your reviews through GitHub's CLI, gh, signed in as you. Without it, Bobby reviews local branches only.` (or, with a pending PR, `To open <b><then></b>, Bobby needs GitHub's CLI, gh, signed in as you.`); `Bobby downloads it from GitHub's releases, checks it against their checksums, and puts it in ~/.local/bin. No sudo, nothing else changed.`; buttons `Install GitHub CLI` (primary) + later-buttons.
3. `!loggedIn && code` — `Sign in to GitHub`; `Enter this one-time code on GitHub, and authorize GitHub CLI. Bobby notices when you're done.`; a read-only code field (`XXXX-XXXX`) joined to a primary link-button `Copy and open GitHub ↗` (after the first click: `Copied · open GitHub ↗`) that copies the code and opens `st.url` (default `https://github.com/login/device`) in a new tab; then `Cancel` and a pulsing `Waiting for GitHub…`.
4. `!loggedIn` — `Sign in to GitHub`; `GitHub CLI <version> is installed, but not signed in. Bobby gets a one-time code from it: you enter it on github.com, and authorize it.`; primary `Get a sign-in code` (while the request runs: disabled `Getting a code…`) + later-buttons.
5. ready — modal: `GitHub is ready`, `GitHub CLI <version> is signed in as <b><login></b>.` (+ ` Opening <b><then></b>…`), `Done`. Inline: just `GitHub CLI <version> is signed in as <login>.`
An `error` is shown in red in states 2–5.
Later-buttons: modal → `Not now`, `Don't ask again` (tooltip `You can still set it up from Settings, or the command palette`); inline → `Skip: review local branches only` (same tooltip).

Actions:
| Button | Request | Then |
|---|---|---|
| Install | `POST /api/gh/install {}` | redraw with the returned status |
| Get a sign-in code | `POST /api/gh/login {}` (blocks up to ~20 s until gh prints the code; 400 `{ ok:false, error, ...status }` if none) | redraw |
| Cancel | `POST /api/gh/cancel {}` then `GET /api/gh` | redraw |
| Not now | `POST /api/gh/dismiss { never: false }` | close |
| Don't ask again | `POST /api/gh/dismiss { never: true }` (saves `settings.gh = "never"`) | close |
| Skip (inline) | `POST /api/gh/dismiss { never: true }` | `onSkip()` |
| Done / backdrop / Esc | — | close; focus returns to what had it |

Polling (`gh-setup.js:56-57`): while `step === "installing"` or a request is busy, `GET /api/gh` again after **1200 ms**; while `step === "login"`, after **2000 ms**; otherwise no polling. On the transition to ready: `onReady(status)` and, if a PR is pending, `POST /api/open { arg }` → navigate to `/r/<id>`; failure shows `Couldn't open <arg>: <error>` in the dialog. Keys inside the modal do not reach the page (`stopPropagation`).

Server notes: a signed-in probe is cached 60 s; not-signed-in is re-probed every call (`github.ts:36-48`). Unknown POST path or non-GET/POST → `404 { error: "not found" }`.

### 8.7 Welcome / onboarding (`/welcome`, `public/welcome.html` + `welcome.js`)

Shown when `needsOnboarding()` (`onboarding.ts:19-27`): `settings.onboarded` unset **and** not both tools settled, where a tool is settled if `installed && loggedIn` or its setting (`settings.gh` / `settings.claude`) is `"never"`. Every page request (`/`, `/r/...` non-API) redirects there with `?next=`. If both are already settled, the server marks it finished itself (`settings.onboarded = <ISO time>`) and never redirects.

Page (640px column): brand, `<h1>Welcome to Bobby</h1>`, lede `Two things to set up, once. Bobby installs each for you, with no sudo, and you sign in with your own accounts.`, two steps, then a finish row.
- Step 1 `GitHub` — `Reads PRs and posts your reviews, through GitHub's CLI, gh`
- Step 2 `Claude Code` — `Organises each PR into a few core changes, and answers your questions` (LLM setup, `claude-setup.js`)
Each step: number badge, title/subtitle, a right-hand tag, and a body that holds the inline setup UI while it is the open step (`.on`). Step 1 opens first; settling it opens step 2 (`welcome.js:16-32`). Settled states: `done` (badge `✓`, tag `Signed in as <login>` — for Claude `<email>` — or `Signed in`) or `skipped` (badge `–`, tag `Skipped`). An already-ready tool settles immediately as done.
- Finish button `Start reviewing`, disabled until both steps are settled. Note beside it once enabled: `Then Bobby opens <b><open arg></b>.` (when `next` has `?open=`), or `Then Bobby opens the review you asked for.` (when `next` starts with `/r/`), else `Set either up later from Settings, or the command palette (⌘K).`
- Click → `POST /api/onboarding/done` body `{}` → `{ ok: true }`; then `location.replace(next)`. `next` is `?next=` only if it starts with `/` and not `//`, `/\` or `/welcome`; otherwise `/`; the page's `#fragment` is appended (`welcome.js:9-11`). Failure: `Couldn't save that setup is done (<status>): is Bobby still running?`

### 8.8 Settings

One global JSON object (`~/.bobby/settings.json`, free-form). Read from `session.settings` / `/api/home`.`settings` / loading answers; the client merges it over `DEFAULT_SETTINGS` (core.js:14-39). Written with `POST /r/<id>/api/settings <patch>` (shallow merge on the server; answers the merged object). `app.saveSettings(patch)` applies locally, posts, then either re-indexes (when `untouched`/`tests`/`generated` changed → `"graph"` event) or emits `"settings"`.

| key | values (default first) | Settings-dialog label → option labels | effect |
|---|---|---|---|
| `view` | `"diff"`; any view id | (not in dialog) | view mounted on load; saved on every view switch |
| `palette` | `github` · `warm` · `silverpoint` | Style → GitHub / Warm / Silverpoint | `data-palette`; colours (and fonts for github) |
| `theme` | `system` · `dark` · `light` | Theme → System / Dark / Light | `data-theme` |
| `font` | `sans` · `hyper` · `serif` · `mono` | Reading font → Sans / Hyperlegible / Serif / Mono | `--font-prose` |
| `size` | `15`; 14 · 15 · 16 · 18 | Text size → 14 / 15 / 16 / 18 | `--size` px; code = round(size × 0.87) |
| `spacing` | `normal` · `wide` · `wider` | Word spacing → Normal / Wide / Wider | `--word-spacing` 0 / .08em / .16em |
| `motion` | `system` · `on` · `off` | Motion → System / On / Off | `data-motion`; off = no transitions, instant scrolls |
| `hints` | `fade` · `always` · `never` | Key hints → Fade when learned / Always / Hidden | footer hints |
| `diffLayout` | `split` · `inline` | Diff layout → Split / Inline | old beside new, or one column |
| `edges` | `all` · `focus` | Diff edges → All, faint / Focused only | Diff view's background edges |
| `timebox` | `0`; 0 · 15 · 25 · 45 (minutes) | Break reminder → Off / 15m / 25m / 45m | break toast |
| `rabbit` | `12`; 0 · 8 · 12 · 20 (minutes) | Rabbit-hole nudge → Off / 8m / 12m / 20m | nudge after N minutes on a page |
| `drift` | `on` · `off` | Drift prompt → On / Off | park-a-thought prompt after 90 s idle |
| `comments` | `open` · `collapsed` | Comments → Open / Collapsed | comments and notes in place: open, or slim markers |
| `resolved` | `collapsed` · `hidden` | Resolved threads → Collapsed / Hidden | resolved GitHub threads |
| `updates` | `on` · `off` | Tell me about new versions → On / Off | server's release check |
| `untouched` | `hide` · `show` | Unchanged code → Hidden / Shown | up/downUnchanged placements (top bar `Unchanged`) |
| `fileTree` | `show` · `hide` | File tree → Shown / Hidden | `#files` |
| `fileTreeSide` | `right` · `left` | File tree side → Right / Left | `data-files` |
| `tests` | `hide` · `show` | Test files → Hidden / Shown | test placements |
| `generated` | `hide` · `show` | Generated files → Hidden / Shown | generated-file placements |
| `hintUses` | `{}` : `Record<actionId, number>` | — | how often each key action was used (hints fade at 5) |
| `tour` | `unseen` · `seen` | — | first-run tour offered once |
| `news` | `[]` : ids of what's-new notes seen | — | tour.js news chip |
| `keys` | absent : `Record<actionId, string[]>` | Keyboard shortcuts… | user key bindings (keys.js) |
| `onboarded` | absent : ISO date | — | server: first-launch setup finished (onboarding.ts) |
| `gh` | absent · `"never"` | — | server: never offer GitHub CLI setup |
| `claude` | absent · `"never"` | — | server: never offer Claude setup (LLM) |
| `cloneSsh` | absent · `"always"` | — | server: clone over SSH without asking (set by `/api/open {sshAlways}`) |
| `servers` | absent : `Record<serverId, "never">` | — | server: language servers declined for good |

A session whose saved settings hold only `onboarded` / `gh` / `claude` keys counts as a first launch (`fresh`, main.js:112) → the tour is offered.

Browser-only storage: `localStorage["bobby.look"]` (`{theme, palette, motion, font}`, first-paint look), `localStorage["bobby.release.told"]` (release version already announced). Others (tour, home) are listed in their sections.

### 8.9 Theme tokens (`public/app/theme.css`, `look.js`, `main.js:124-146`)

**Mechanism.** Four attributes on the root element select everything; all colours are CSS custom properties.
- `data-palette`: `"github"` (default; anything that isn't `"warm"` or `"silverpoint"`), `"warm"` (the base `[data-theme]` blocks, `theme.css:17-69`), `"silverpoint"` (`theme.css:132-183`). Setting `palette` (labelled **Style**).
- `data-theme`: `"dark"` | `"light"`. Setting `theme` = `system` (default; follows `prefers-color-scheme`) | `dark` | `light`.
- `data-motion`: `"on"` | `"off"`. Setting `motion` = `system` (follows `prefers-reduced-motion`) | `on` | `off`. Off sets `--dur: 0ms` and disables every animation and transition (`theme.css:185-186`).
- `data-files`: `"right"` | `"left"` — side of the file tree (setting `fileTreeSide`).
Inline root properties from settings: `--size` = `settings.size` px (14/15/16/18, default 15); `--code-size` = `round(size × 0.87)` px (15 → 13); `--word-spacing` = `0` / `.08em` / `.16em` for `spacing` normal/wide/wider; `--font-prose` from `font`: `sans` → the UI font, `hyper` → `"Atkinson Hyperlegible", "Inter", sans-serif`, `serif` → `"Literata", Georgia, serif`, `mono` → `"JetBrains Mono", ui-monospace, monospace`. `--font-prose` is used for prose (dialog paragraphs, comments, notes), not chrome.
`{ theme, palette, motion, font }` is mirrored to `localStorage["bobby.look"]` so the next page paints right before settings load.

**Base tokens** (`:root`, `theme.css:5-15`): `--size: 15px`, `--code-size: 13px`, `--word-spacing: 0`, `--ease: cubic-bezier(.2, .7, .2, 1)`, `--dur: 320ms`, `--radius: 3px`, `--subbar: 42px` (`theme.css:262`).

**Fonts, github palette** (`theme.css:72-75`):
- `--font-ui`: `-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif` (system font; no web font loaded)
- `--font-code`: `ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace`
- (warm/silverpoint use `"Inter"` and `"JetBrains Mono"`, loaded from Google Fonts.)

**`github` palette colour tokens** (`theme.css:76-127`):

| Token | Role | Dark | Light |
|---|---|---|---|
| `--bg` | page background | `#0d1117` | `#ffffff` |
| `--surface` | bars, cards, dialogs, code boxes | `#0d1117` | `#ffffff` |
| `--raised` | hover, segmented-control track, file headers, buttons | `#151b23` | `#f6f8fa` |
| `--line` | borders | `#3d444d` | `#d1d9e0` |
| `--line-soft` | hairlines between bars/rows | `#262c36` | `#e2e7ec` |
| `--text` | primary text | `#f0f6fc` | `#1f2328` |
| `--muted` | secondary text | `#9198a1` | `#59636e` |
| `--faint` | tertiary text, line numbers | `#6e7681` | `#818b98` |
| `--signal` | the one accent: "you are here / needs you", primary buttons | `#4493f8` | `#0969da` |
| `--focus` | focus borders (text boxes), spinner | `#6e8aa8` | `#4f6d8e` |
| `--signal-ink` | text on a signal background | `#0d1117` | `#ffffff` |
| `--signal-soft` | selected row / line, current file | `rgba(56, 139, 253, .15)` | `rgba(9, 105, 218, .1)` |
| `--risk` | errors, deletions, "bad" flags | `#f85149` | `#d1242f` |
| `--risk-soft` | risk background | `rgba(248, 81, 73, .15)` | `rgba(209, 36, 47, .1)` |
| `--ok` | additions, reviewed, approved | `#3fb950` | `#1a7f37` |
| `--add-tint` | added line background | `rgba(46, 160, 67, .15)` | `#dafbe1` |
| `--add-word` | added word highlight | `rgba(46, 160, 67, .4)` | `#aceebb` |
| `--del-tint` | removed line background | `rgba(248, 81, 73, .1)` | `#ffebe9` |
| `--del-word` | removed word highlight | `rgba(248, 81, 73, .4)` | `rgba(255, 129, 130, .4)` |
| `--target` | target line highlight | `rgba(187, 128, 9, .15)` | `#fff8c5` |
| `--hunk` | hunk separator / "show more" rows | `rgba(56, 139, 253, .1)` | `#ddf4ff` |
| `--shadow` | dialog / popover shadow | `0 8px 24px rgba(1, 4, 9, .75)` | `0 8px 24px rgba(140, 149, 159, .2)` |
| `--hl-kw` | syntax: keyword, built-in, literal | `#ff7b72` | `#cf222e` |
| `--hl-str` | syntax: string, regexp | `#a5d6ff` | `#0a3069` |
| `--hl-num` | syntax: number | `#79c0ff` | `#0550ae` |
| `--hl-com` | syntax: comment, quote (not italic in github) | `#9198a1` | `#59636e` |
| `--hl-fn` | syntax: title / function name | `#d2a8ff` | `#8250df` |
| `--hl-type` | syntax: type, class name | `#ffa657` | `#953800` |
| `--hl-attr` | syntax: attr, property, params | `#79c0ff` | `#0550ae` |

One hard-coded colour outside the tokens: merged-PR purple `#a371f7` (stack dialog dot, `theme.css:720`). Overlay backdrop: `--bg` at 72% + 4px blur (`theme.css:653`).

Syntax classes are highlight.js 11.9.0's (`.hljs-keyword/.hljs-built_in/.hljs-literal` → kw; `.hljs-string/.hljs-regexp` → str; `.hljs-number` → num; `.hljs-comment/.hljs-quote` → com; `.hljs-title`, `.hljs-title.function_` → fn; `.hljs-type`, `.hljs-title.class_` → type; `.hljs-attr/.hljs-property/.hljs-params` → attr) (`theme.css:644-650`).

**Layout facts**
- Page grid (`theme.css:190-196`): rows `top` (auto) / `where` (auto) / `view | files` (1fr) / `keys` (auto); columns `minmax(0,1fr) auto`. With `data-files="left"` the tree column is first. Body font `var(--size)/1.55 var(--font-ui)`.
- Top bar `#top`: flex, gap 16px, padding `10px 20px`, bottom hairline, background `--surface` (≈ 51px tall with 30px controls). Brand 22px icon + bold name. PR title muted, ellipsised, takes the free space.
- Progress (`.prog`): 13px muted text + bar 140×4px (`--raised` track, `--signal` fill); per-core variant 56px wide, `--muted` fill. Bars hide ≤ 1520px wide.
- Segmented control (`.seg`): track `--raised`, padding 3px, radius 3px, gap 2px; buttons `3px 11px`, 13px, muted; pressed = `--surface` background, `--text`, shadow `0 1px 2px rgba(0,0,0,.15)`.
- Icon button 30×30px, radius 2px. Pill: 12px text, padding `4px 10px`, radius 99px, 1px `--line` border; `.signal` variant uses the accent for border and text; `.pulse` adds a 6px pulsing dot.
- Where bar `#where`: min-height 38px, padding `8px 20px`, 13px muted, bottom hairline; crumbs are buttons (max-width 360px, ellipsis), current one `--text` 600; separators `›` faint; level meter on the right: three 16×4px bars, `--signal` when on.
- File tree `#files`: width **290px**, 12.5px text, hairline on the view side, header strip `--subbar` (42px) tall with a filter input; rows indent `10px + depth × 14px`; current file = `--signal-soft` background + 2px inset accent bar; hidden ≤ 900px wide.
- Key-hint footer `#keys`: min-height 36px, padding `8px 20px`, 12px faint, gap `2px 18px`.
- `kbd`: `500 11px` code font, padding `3px 6px`, 1px border with 2px bottom, radius 1px, `--surface` background, muted.
- Glyphs (`theme.css:301-304`): change = 9px filled circle (`--muted`); context = 9px hollow circle (1.5px `--muted` border); core = 8px accent square rotated 45° (diamond).
- Code box `.code`: 1px `--line` border, radius 3px, `--surface`; file header `12px/18px` code font on `--raised`, padding `5px 10px`. Lines: font `calc(--code-size − 1px)/1.55` code font (12px at default size), no ligatures; a line is a grid `3px bar | 38px old no. | 38px new no. | 14px sign | code`; line numbers `--code-size − 2px`, faint, right-aligned; added = `--add-tint` + `--ok` bar and sign; removed = `--del-tint` + `--risk`; selected = `--signal-soft` + accent bar; target = `--target` + accent bar; expanded context at 70% opacity; "show more" rows `11px/20px` on `--hunk`, indented 82px.
- Buttons `.btn`: padding `8px 14px`, radius 3px, 1px `--line`, `--raised`, 14px; `.primary` = accent background, `--signal-ink` text, 600; `.quiet` = borderless muted; disabled 60% opacity. Small code-area button `.cbtn`: `3px 10px`, `500 12px`.
- Dialog `.modal`: width `min(560px, 100vw − 32px)`, max-height 86vh, padding `24px 26px`, radius 4px, 1px border, shadow; `h2` 18px; paragraphs muted in the prose font; button row gap 8px, margin-top 18px. Commits dialog 680px. Palette 680px × ≤ 72vh, input `16px` with padding `15px 18px`, rows 14px with padding `7px 12px`, selected row = `--signal-soft` + 2px inset accent bar.
- Settings rows: grid `130px 1fr`, padding `9px 0`, hairline between.
- Toast: fixed bottom-right (`right: 20px; bottom: 52px`), max-width 360px, padding `12px 16px`, radius 4px, 14px text, clamps to 4 lines. Tooltip: max 280px, `12.5px/1.45`, padding `7px 10px`.
- Tour card: 340px, padding `14px 18px`; ring = 2px accent outline + everything else dimmed with `--bg` at 45%.
- Boot card: 560px, 14vh from the top, radius 6px, padding `22px 26px`; step rows 14px with a 14px status circle (done: `--ok` ring + ✓; current: spinning, 0.8 s per turn).
- Home page: column 980px; inputs/selects/refresh 32px tall, radius 4px; rows padding `9px 12px` with a bottom hairline, selected/hover `--raised`; tags 11px in 99px-radius outlines (`open` in `--ok`, `draft` dashed, `approved` `--ok` on 15% `--ok`); progress bar 64×4px with `--ok` fill; avatars 16px round; section headings `600 12px` uppercase, letter-spacing `.08em`, faint.
- Focus rings are removed globally (`:focus-visible { outline: none }`); text boxes show focus with a `--focus` (falling back to `--signal`) border.

## 9. Claude (the LLM features)

Everything here runs Claude Code on the user's machine with their account; nothing happens until they set it up and
ask, except Claude's tree, which a review asks for when it opens (unless opened with `noLlm`).

### 9.1 Setting up Claude Code (`claude-setup.js`, `server.ts:375-400`)

- `GET /api/claude` → `{ installed, version?, loggedIn, method?, email?, step: "idle"|"installing"|"login"|"verifying", url?, log?, error?, ask, install }`; `ask = !ready && !dismissed && settings.claude !== "never"`. `POST /api/claude/{install|login|code|cancel|dismiss}` answer `{ ok, ...status }` (`400 { ok: false, error, ...status }`); `code` takes `{ code }`, `dismiss` `{ never }` (never saves `settings.claude = "never"`).
- Dialog by state: `installing` → `Installing Claude Code…` / `Anthropic's installer is running. It takes about a minute.` + log (or `Starting…`), polled every 1.2 s; `!installed` → `Set up Claude Code?` + two paragraphs (what it does; that it runs with your account and the code goes to Anthropic, link `what leaves your machine` → usebobby.app/docs/privacy.html) + the install command + `Install Claude Code`, `Not now`, `Don't ask again` (tooltip `You can still set it up from Settings, or the command palette`); `!loggedIn && url && step != idle` → `Sign in to Claude` / `Open the sign-in page, …paste it here.` + `Open the sign-in page ↗` + code box (`Paste the code`, Enter sends) + `Sign in` (`Signing in…` while verifying) + `Cancel`; `!loggedIn` → `Sign in to Claude` / `Claude Code <v> is installed, but not signed in. …` + `Get a sign-in link` (`Getting a link…`) + later-buttons; ready → `Claude is ready` / `Claude Code <v> is signed in as <email> (<method>). Bobby asks it for the reviews you open, and the open ones that went without are asking it now.` + `Done`. Errors under it in `--risk`.
- Offered: on the home page after the gh offer, and in a review 1.5 s in (after gh; waiting while a dialog or the tour is open, every 2 s, up to 150 times), when `ask`; forced from the home header button (`Set up Claude` / `Sign in to Claude`, shown while not ready), Settings' `Claude Code…`, the palette's `Set up Claude Code` (`install it and sign in, for Claude's tree of the change`), the welcome page's second step, and starting an agent review without it.

### 9.2 Claude's tree (`main.js:114, 239-271`, `chrome.js:188-189`)

- `session.llm` / `status.llm`: `pending | done | failed | off`; `status.claudeReady`: Claude's tree is built. The boot `GET /api/graph` returns Claude's tree when ready; `?tree=static` the static one. `app.claudeReady = graph.generator.tree === "claude"` at boot.
- Top bar: `Claude is organising…` (pulsing, tooltip `The static tree is usable now`) while pending; else, when `claudeReady` and the shown tree is static, button `Smarter tree ready · <switchTree key>`. `claudeReady` turning true toasts `Claude's tree is ready. <key> switches; you keep your place.` (stays).
- `switchTree` (key `R`, group Bobby, `Switch to Claude's tree, when it's ready`; in the palette only when it applies) → `GET /api/graph`, `replaceGraph` (focus stays on the same node: the placement of the node the focus was on, not a repeat; else the walk's first), toast `Switched to Claude's tree. You're on the same code.` (4 s).
- The status poll runs every 3 s while `llm === "pending"`.

### 9.3 Asking Claude about lines (`ask.js`, `server.ts:745-782`)

- `GET /api/asks` → `{ asks: Ask[] }` for this head; an ask being answered has `running: true, step, partial`. `POST /api/ask { path, side, line, startLine?, question }` or `{ id, question }` (a follow-up) → `{ ok, ask }` (`400` no clone / empty question, `409` still answering); `POST /api/ask/stop { id }`; `DELETE /api/ask/<id>`. `Ask = { id, path, side, line, startLine?, turns: [{ q, a?, error?, at }] }`.
- Asked from the composer's kind `✦ Ask` (placeholder `What do you want to know about these lines? Claude checks the code around them; only you see it`; chips `Explain what this does`, `What could break here?`, `Is this tested?`, `Review these lines`, which ask at once; hint `<MOD>↵ to ask · esc closes`; button `Ask Claude`; esc keeps nothing), the selection popover's middle button, or `q` (`Ask Claude about the selected lines (else the likeliest)`). After asking, the next composer is a comment again.
- Polling: asks are fetched with the first status, then while `status.asking > 0` and once more after; the poll runs every 700 ms meanwhile.
- The thread on its lines (`askHtml`): head `✦ Claude` + range (`old ` for LEFT) + fold; each turn: your avatar + question, then `✦` + the answer (markdown); while answering, the partial answer with a caret, or `<step>…`; errors in `--risk`, `Stopped` muted. Under it (not while answering): `Comment from it` (the composer on the same lines with the last answer, kind comment), `Save as note` (a private note: `**Q:** … **Claude:** …` per answered turn, joined by `---`; toast `Kept as a private note on these lines.`), `Delete`. Foot: while answering `Claude is answering` + `Stop`; else a follow-up box `Ask a follow-up…` (`<MOD>↵` asks) + `Ask`. Folded: `✦ You asked Claude` + the last question + `answering…`.
- An answer that finishes while its thread isn't on screen: a notice in the bottom-right corner (three at most, 30 s while the tab is in front): `Claude answered` / `Claude couldn't answer`, the question, `<file>:<start>–<line>`, `Show answer` (→ its page at level 2, the thread opened, centred and flashed) and `✕`. A stopped one isn't announced.

### 9.4 Claude reviews the PR (`agent.js`, `agent-walk.js`, `server.ts:696-743, 784-797`)

- `status.agent = { running, step?, steps? (last 6), focus?, error?, at?, open }`; `GET /api/agent` → that + `review: { at, summary, findings: Finding[], focus? } | null`; `Finding = { id, path, side, line, startLine?, severity: bug|risk|question|nit, title, body, status: open|drafted|dismissed }`. `POST /api/agent/start { focus? }`, `POST /api/agent/cancel`, `POST /api/agent/finding { id, act: draft|dismiss|restore, body? }` → `{ ok, review, comment? }` (draft adds `comment` to your drafts). `GET /api/agent/tools[?fresh=1]` → `{ ok, servers: [{ name, status, read, write }], selection, source: pr|launch, launch, spec }`; `POST /api/agent/tools { selection | null }`. Findings are fetched again when `agent.at` changes; the poll runs every 1.5 s while it runs.
- Top bar pill (between Notes and the file tree): at rest an icon (`Review with Claude`, tooltip about asking it to review; or that its last review found nothing); running `✦ Reviewing…` (pulsing, tooltip `<step>. Click to see what it's doing, or stop it`); failed (until the dialog is opened) `✦ Claude's review failed`; else `✦ <n> finding(s)` (signal). Click or `Q` (`Review with Claude: what it's doing, or its findings once it's done`): the walk if findings are open, else the dialog.
- Dialog: running → `Claude is reviewing…`, `Focusing on: <focus>` or `Reading the diff, then checking the code around it.`, the steps numbered (last current), `It usually takes a minute or two. Close this and keep reviewing: the ✦ pill says when it's done.`, `Keep reviewing`, `Stop it`. Else `Review with Claude`, what it does, `What should it focus on? Optional` + textarea (placeholder `e.g. Could this break existing API clients? Is the retry logic safe under load?`), six idea chips that append a line (`Bugs and edge cases`, `Callers`, `Security`, `Errors`, `Concurrency`, `Tests`), the tools section (folded header `Your tools for this PR: <summary>` + source tag; open: an explanation, one row per server with `connector` / status tags, `<r> read · <w> other` and `Off / Read / All`; footer `Use the launch default (…)` or the `--agent-tools` note, and `Refresh`), `This replaces the last review…` when there is one, the last failure, `Start review <MOD>↵` and `Cancel`. Start checks `/api/claude` first and opens its setup if not ready.
- Walk (`openWalk`): open findings, worst first then by walk position; header `✦ Claude's review`, `<i> of <n>`, dots (current, added, dismissed), `New review…`, `✕`; on the first, the summary (and `You asked: <focus>`); severity tag, location button (`<path>:<start>–<line>` + ` (removed)` for LEFT, `↗`, shows it in Diff at level 2), title, the hunk's lines around it with its own marked, Claude's comment (markdown) or an edit box (`<MOD>↵ adds it as edited · esc stops editing`); state (`Added to your review`, `Dismissed` + `Bring it back`); footer `Add to review a`, `Edit first e`, `Dismiss d`, `←`, `Skip →` / `Next →`. Keys: j/→/↓ next, k/←/↑ back, a/enter add, e edit, d/x dismiss, o show, esc close. Done: `That's all…` with counts, the drafts note, `Done`, `Back to the ones left`.
- On their lines (open ones only): `✦ Claude` + `suggestion` + severity + range + fold; title; body; `Add to review` (primary), `Dismiss` (toast `Finding dismissed.` + Undo → restore), `only you see it`. Folded: `Claude` + severity + title.
- Palette: `Claude's tools for this PR…` (the dialog with tools open), `Go through Claude's findings` (else toast `No open findings from Claude.`).

### 9.5 Map (`views/map.js`, `views/maplayout.js`, `server.ts:708-724`)

- A view apart (`Map`, `How behaviour changes, before and after`, `Ctrl+2`, second in the switcher). `GET /api/map` → `{ running, steps (last 8), startedAt, error, map: { at, cost?, layers: [{ name, about, nodes: MapNode[], edges: MapEdge[] }] } | null, stale }`; `POST /api/map/start`, `POST /api/map/cancel`. Polled every 1.5 s while running. `MapNode = { id, label, kind, status: same|added|removed|changed, group?, note?, points?, before?, ref? }`, `MapEdge = { from, to, label, status, before? }`.
- No map: card `Map` / what it is / `It reads the PR and the code around it, reading only, in a minute or two.` / `Draw the map` / error. Drawing: card `Drawing the map` / `Claude is reading the PR and the code around it.` / the last 8 steps (older ones fading, a long one losing its middle) / elapsed `<s>s` or `<m>m <ss>s` · `usually a minute or two` · `Stop`.
- A map: a banner while redrawing (`Redrawing the map: <step>… Stop`), after a failed redraw, or when stale (`Drawn for an earlier commit of this PR. Redraw it`); the stage, one pane or (Split) `Before` and `After`; a zoom control bottom-left (`−`, the percentage = fit, `+`). Each layer laid out once (`mapLayout`: layered top to bottom, labels and waypoints in the rows between boxes, fewest crossings, then straightened); inline, the slider fades `added` parts in and `removed` ones out (`--t`), and a changed part's points and a changed edge's label cross-fade; split, each side laid out with only its own parts. Boxes: width 236 (steps and outcomes as wide as their words, 104–236), kind line (`function`, `module`, `service`, `person`, `screen`, `data store`, `queue`, `outside system`, `infra`) + group, label (code font for function/module), points; actors rounded, stores a thicker bottom, external/infra dashed, outcomes borderless. Edges: soft S-curves through their waypoints with an arrowhead. A box with `ref` opens its code (§5.11's reference window); its note is its tooltip. Pan by drag or scroll, zoom with ctrl/⌘+scroll or pinch (0.2–2), fitted to the stage until you move it.
- Crumb bar: the PR, then the layers down to the current one (each a button, tooltip `about`); controls: (inline) `Before` · slider · `After`, `Redraw` (tooltip `Drawn by Claude <date>, $<cost>. Click to draw it again`; disabled while running); the layout switch (`Before and after: inline on a slider, or side by side`); the layers as a level meter (`Layer <i> of <n>`). Keys: ← / → before and after (inline), enter / esc a layer down and up.

### 9.6 Claude's references (`comments.js:371`, `code.js:767-820`)

- In Claude's markdown, `[label](ref://head|base/<path>#L<a>[-L<b>])` is a reference: a click opens the reference window: `<file>:<a>[–<b>]` + tag (`code` / `before`), `<path> · line(s) · after the PR | before the PR | at the PR's head` (+ `added|removed lines highlighted`), the file's lines from 8 above to 8 below (at most 300) with the referenced ones marked and the PR's changes on that side highlighted, `Show in diff` (a head reference on a page) and `GitHub ↗`.

