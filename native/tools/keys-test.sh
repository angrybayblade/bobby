#!/bin/sh
# Regression tests for the review's keys: after anything that moves the keyboard, they must still reach the review.
#
# Twice the keys have gone dead: once when a composer that held them closed, and once when a page's code you had
# clicked into went off screen (f, d or g back to the canvas) and kept them. Each case below plays such a sequence in
# the real app, drawn off-screen, then checks with `expect:` steps (see `probe` in desktop/src/main.rs):
#   expect:keys        the review hears its keys: it, or something drawn inside it, holds the keyboard
#   expect:level=N     the level it's at
#   expect:dialog      a dialog is open (after `?`: the key was heard and did its work)
#   focus:code         gives the keyboard to the code you're reading, as a click into it does
#
# It runs against a scratch Bobby server on a throwaway local repo, with its own home, without Claude and without
# language servers, and leaves nothing behind. macOS, with bun and cargo.
#
#   sh native/tools/keys-test.sh
set -eu
# Run from a git hook, git's own variables (GIT_DIR above all) point every git command at the repository being
# pushed: the throwaway repo's init, config, commits and branch would land there. They go, before anything else.
for v in $(git rev-parse --local-env-vars 2>/dev/null) GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE; do unset "$v"; done
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
PORT=${BOBBY_KEYS_PORT:-4391}
URL=http://127.0.0.1:$PORT
T=$(mktemp -d "${TMPDIR:-/tmp}/bobby-keys.XXXXXX")
SERVER=
# Stops the server and removes the scratch, keeping the run's own exit code: a stopped server's status isn't it.
cleanup() {
  status=$?
  if [ -n "$SERVER" ]; then kill "$SERVER" 2>/dev/null || true; wait "$SERVER" 2>/dev/null || true; fi
  rm -rf "$T"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

if curl -s -o /dev/null "$URL/api/home"; then
  echo "keys-test: something already answers on $PORT; set BOBBY_KEYS_PORT to another port" >&2
  exit 2
fi

echo "keys-test: building the app with its test steps"
(cd "$ROOT/native" && cargo build --release --features shots -p bobby-desktop -q 2>&1 | grep -E "^error" -A12) && exit 2
BIN=$ROOT/native/target/release/bobby-desktop

# A home that has been through the welcome, the tour and the news: nothing opens over the review by itself.
mkdir -p "$T/home"
cat > "$T/home/settings.json" <<'EOF'
{ "onboarded": "2026-01-01T00:00:00.000Z", "tour": "seen", "news": ["palette", "tour", "inspect", "uses", "keys", "commits", "motion"], "motion": "off", "view": "diff" }
EOF

# Two commits: a file whose functions change, so the review has cores, pages and code to click into. Every git
# command names the throwaway repo, and none may look above the scratch for another.
export GIT_CEILING_DIRECTORIES=$T
mkdir -p "$T/repo/src"
cd "$T/repo"
git init -q -b main "$T/repo"
g() { git -C "$T/repo" "$@"; }
g config user.email keys-test@localhost
g config user.name keys-test
cat > src/math.ts <<'EOF'
export function add(a: number, b: number): number {
  return a + b;
}

export function mul(a: number, b: number): number {
  return a * b;
}
EOF
cat > src/use.ts <<'EOF'
import { add, mul } from "./math";

export function total(items: number[]): number {
  return items.reduce((s, x) => add(s, x), 0);
}
EOF
g add -A && g commit -q -m base
g checkout -q -b feature
cat > src/math.ts <<'EOF'
export function add(a: number, b: number): number {
  if (a < 0) throw new Error("negative");
  return a + b;
}

export function mul(a: number, b: number): number {
  return a * b * 1;
}

export const twice = (a: number) => add(a, a);
EOF
cat > src/use.ts <<'EOF'
import { add, mul, twice } from "./math";

export function total(items: number[]): number {
  return twice(items.reduce((s, x) => add(s, x), 0));
}
EOF
g commit -q -am feature
cd "$ROOT"

echo "keys-test: starting a scratch server on $PORT"
# A local review is the branch checked out where Bobby starts, against --base.
(cd "$T/repo" && BOBBY_HOME=$T/home exec bun run "$ROOT/src/cli.ts" --base main --no-llm --no-lsp --no-open --port "$PORT") > "$T/server.log" 2>&1 &
SERVER=$!
ID=local/repo/feature
i=0
until [ "$(curl -s -o /dev/null -w '%{http_code}' "$URL/r/$ID/api/status")" = 200 ]; do
  i=$((i + 1))
  if [ $i -gt 120 ] || ! kill -0 "$SERVER" 2>/dev/null; then
    echo "keys-test: the server didn't open the review:" >&2
    tail -20 "$T/server.log" >&2
    exit 2
  fi
  sleep 0.5
done

failed=0
# case NAME KEYS: one run of the app; it exits 1 when one of its `expect:` steps fails.
case_() {
  name=$1
  keys=$2
  if out=$("$BIN" --server "$URL" --shot "$T/shot.png" --wait 4000 --size 1400x900 --view diff --keys "$keys" "$ID" 2>&1); then
    echo "  ok    $name"
  else
    echo "  FAIL  $name"
    echo "$out" | grep "^bobby:" | sed 's/^/        /'
    failed=$((failed + 1))
  fi
}

echo "keys-test: playing"
case_ "the review hears its keys at first" "wait expect:keys ? expect:dialog"
case_ "into a page's code, then f to the canvas" "wait g expect:level=2 focus:code f expect:level=1 expect:keys ? expect:dialog"
case_ "into a page's code, then d to the canvas" "wait g focus:code d expect:level=1 expect:keys ? expect:dialog"
case_ "into a page's code, then g back" "wait g focus:code g expect:level=1 expect:keys g expect:level=2"
case_ "into a page's code, then esc" "wait g focus:code escape expect:keys ? expect:dialog"
case_ "into a page's code, then v to another view" "wait g focus:code v expect:view=map expect:keys v expect:view=lens"
case_ "into the canvas's code, then f and f again" "wait enter focus:code f f expect:keys ? expect:dialog"
case_ "a comment box opened and closed" "wait g c escape escape expect:keys ? expect:dialog"
case_ "a dialog opened and closed" "wait ? expect:dialog escape expect:nodialog expect:keys g expect:level=2"

if [ "$failed" -gt 0 ]; then
  echo "keys-test: $failed failed"
  exit 1
fi
echo "keys-test: all passed"
