#!/usr/bin/env bash
# The local check: the steps of the Lint and CI workflows on this machine.
#
#   bash scripts/check.sh          every step a tool is present for
#   bash scripts/check.sh --app    also builds the app with the Tauri CLI (macOS only)
#
# Each step reads ok, skipped, incomplete or fail in the one CHECK line. A step whose tool is missing is incomplete,
# never ok: the script installs nothing and downloads nothing. Exit 0 only when no step failed and none is incomplete.
set -u
cd "$(dirname "$0")/.." || exit 2
APP=0
[ "${1:-}" = "--app" ] && APP=1
RESULT=""
BAD=0
LOG="$(mktemp)"
trap 'rm -f "$LOG"' EXIT

note() { RESULT="$RESULT $1=$2"; [ "$2" = ok ] || [ "$2" = skipped ] || BAD=1; }
have() { command -v "$1" >/dev/null 2>&1; }
# run <name> <command...>: ok when the command succeeds, fail (with its output) otherwise
run() {
    local name="$1"; shift
    if "$@" >"$LOG" 2>&1; then note "$name" ok; else note "$name" fail; echo "--- $name"; cat "$LOG"; fi
}
# zero <name> <command...>: as run, and a compiler warning line (warning: ...) fails the step too
zero() {
    local name="$1"; shift
    if "$@" >"$LOG" 2>&1 && ! grep -Eq '^warning(\[[^]]*\])?:' "$LOG"; then note "$name" ok
    else note "$name" fail; echo "--- $name"; cat "$LOG"; fi
}

if have python3; then run repo python3 scripts/check_repo.py; else note repo incomplete; fi

if have markdownlint-cli2; then run markdown markdownlint-cli2 "**/*.md" "#**/node_modules"
else note markdown incomplete; fi

if have yamllint; then run yaml yamllint --strict -c .yamllint.yaml .; else note yaml incomplete; fi
if have actionlint; then run workflows actionlint; else note workflows incomplete; fi

mapfile -t SHELL_SCRIPTS < <(git ls-files '*.sh')
if have shellcheck; then run shell shellcheck --severity=warning "${SHELL_SCRIPTS[@]}"; else note shell incomplete; fi

if have cargo; then
    zero rust-tests cargo test --workspace
    zero rust-lint cargo clippy --workspace --all-targets -- -D warnings
else note rust-tests incomplete; note rust-lint incomplete; fi

if [ "$APP" = 1 ]; then
    if [ "$(uname -s)" != Darwin ]; then note app incomplete
    elif cargo tauri --version >/dev/null 2>&1; then
        zero app cargo tauri build
    else note app incomplete; fi
else note app skipped; fi

echo "CHECK$RESULT"
exit "$BAD"
