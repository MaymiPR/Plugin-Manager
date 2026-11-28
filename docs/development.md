# Development

## Build by hand

`bash build.sh` does all of this for you. To run the steps yourself:

```sh
# 1. Tools (one time)
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo install tauri-cli --version "^2" --locked

# 2. Run in development mode
cargo tauri dev

# 3. Build the .app
cargo tauri icon src-tauri/icons/icon.png   # makes the macOS .icns icon
cargo tauri build
open target/release/bundle/macos            # drag Plugin Manager.app to Applications
```

Rust 1.82 or newer is required.

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

All logic lives in `pm-core` and is tested without a window, so the tests also run on Linux.

## GitHub Actions

`.github/workflows/build-macos.yml` runs the tests and builds a universal app (Apple Silicon and
Intel) on every push to `main`, or by hand from the Actions tab. Download
`Plugin-Manager-macOS.zip` from the run's Artifacts. That copy is not notarized, so macOS blocks
it the first time: open it once, then click *Open Anyway* in System Settings > Privacy & Security.

## Project layout

```text
crates/pm-core/        All logic, testable without a window
  src/ample/           Account page parser, Ample product knowledge
  src/scan.rs          Find installed bundles and versions
  src/status.rs        Installed vs latest, per product
  src/pkg.rs           Package choices, unpack, find bundles
  src/plan.rs          Turn a selection into install steps
  src/batch.rs         Install steps, safety checks, progress parsing
  src/worker.rs        The administrator helper's named pipe
  src/library.rs       Library paths, inst.plist, finding libraries on drives
  src/uninstall.rs     What an uninstall removes
  src/download.rs      Resumable downloads
  src/sonnox.rs        Sonnox feed, catalog, matching installed plugins
  src/settings.rs      Settings per brand
  examples/            parse_page (dump a saved account page), overview_json (UI sample data)
  tests/fixtures/      Anonymized account page, saved Sonnox feed
src-tauri/             The app: commands, sign-in windows, install and uninstall runners
ui/                    Plain HTML, CSS and JS interface (no build step)
docs/screenshots/      Scripts that regenerate the README images
```

## Adding another brand

1. Add a module next to `ample/` and `sonnox.rs` that produces the product list (name, latest
   version, download URL) and matches installed bundles to it.
2. Add the brand id to `VENDORS` in `settings.rs` so it gets its own settings block.
3. Add a branch in `installer.rs::items_for` and a tab in `ui/`. Downloading, unpacking, format
   selection, custom folders and the one-password install already work for any `.pkg`.

## Screenshots

See [screenshots/README.md](screenshots/README.md).
