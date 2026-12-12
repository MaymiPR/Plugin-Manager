#!/usr/bin/env bash
# Writes the images in docs/screenshots/ from the real interface in ui/.
#
# The interface runs in headless Chrome on sample data instead of the app: the overview comes from
# the test fixtures (the `overview_json` example), scripts/screenshots/shim.js stands in for the
# Tauri bridge, and the install progress view replays progress events. Nothing is downloaded or
# installed. The script installs nothing: it stops and names what is missing.
#
# Needs: Rust, Node 22, Chrome or Chromium (path in CHROME), Python 3 with Pillow, and
# puppeteer-core 23.11.1 in scripts/screenshots/node_modules (one time:
# npm install --no-save --prefix scripts/screenshots puppeteer-core@23.11.1).
#
# Usage, from the repository root: CHROME=/path/to/chrome bash scripts/make_screenshots.sh

set -euo pipefail
cd "$(dirname "$0")/.."

chrome="${CHROME:-/usr/bin/google-chrome}"
missing=()
command -v cargo >/dev/null || missing+=("cargo")
command -v node >/dev/null || missing+=("node")
[ -x "$chrome" ] || missing+=("Chrome at $chrome (set CHROME)")
python3 -c "import PIL" 2>/dev/null || missing+=("Python Pillow")
[ -d scripts/screenshots/node_modules/puppeteer-core ] || missing+=("puppeteer-core in scripts/screenshots/node_modules")
if [ ${#missing[@]} -gt 0 ]; then
    printf 'missing: %s\n' "${missing[@]}" >&2
    exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Sample data: the fixture account page and Sonnox feed, with a generic drive name.
cargo run -q -p pm-core --example overview_json -- crates/pm-core/tests/fixtures/account_list.html \
    | sed 's#/tmp/pm-preview/SampleDrive#/Volumes/Samples#g' > "$work/overview.json"

CHROME="$chrome" node scripts/screenshots/shoot.mjs ui "$work/overview.json" "$work/shots"
python3 scripts/screenshots/optimize.py "$work/shots" docs/screenshots
