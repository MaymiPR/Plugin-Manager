# Regenerating the README screenshots

The images in `docs/images` are the real UI from `ui/`, run in headless Chrome with sample
data instead of the Tauri backend. `shim.js` stands in for `window.__TAURI__`; the install
progress shot replays progress events, so nothing is downloaded or installed.

The sample data comes from the test fixtures (an anonymized account page and a saved Sonnox
feed) plus a few made-up installed plugins, built by the `overview_json` example.

```sh
# From the repository root. Needs Node 18+, Chrome or Chromium, and Python with Pillow.
cargo run -q -p pm-core --example overview_json -- crates/pm-core/tests/fixtures/account_list.html \
  | sed 's#/tmp/pm-preview/SampleDrive#/Volumes/Music SSD#g' > /tmp/overview.json
cd docs/screenshots
npm install --no-save puppeteer-core@23
CHROME=/path/to/chrome node shoot.mjs ../../ui /tmp/overview.json /tmp/shots
python3 optimize.py /tmp/shots ../images
```

`optimize.py` crops each shot, scales it to at most 1600 px wide and saves it as a 256-colour PNG.
