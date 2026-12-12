# Building Plugin Manager

How to build the app from source on a Mac, and what `build.sh` does. Everything runs on the Mac that will use the
app; macOS 13 or later, with an internet connection for the first build.

## With the script

Run in Terminal, in the repository folder:

```sh
bash build.sh
```

The script writes everything it prints to `build.log` and stops at the first failed step, naming it. In order:

1. Checks Apple's command line tools (`xcode-select -p`). When they are missing it opens Apple's installer and stops;
   run it again when that finishes.
2. Checks Rust. When `cargo` is missing it installs Rust with [rustup](https://rustup.rs), then runs
   `rustup update stable`. Rust 1.82 or later is required.
3. Installs the [Tauri CLI](https://v2.tauri.app/reference/cli/) 2 (`cargo install tauri-cli --version "^2" --locked`)
   when `cargo tauri` is missing.
4. Makes the app icons from `src-tauri/icons/icon.png` (`cargo tauri icon`).
5. Builds the app (`cargo tauri build`): 10 to 20 minutes the first time, a minute or two after that.
6. Copies `Plugin Manager.app` to `/Applications` and clears the earlier decision on removable volumes
   (`tccutil reset SystemPolicyRemovableVolumes local.pluginmanager.app`), so the new build asks for drive access
   again instead of being refused.
7. Opens the app.

Check: Plugin Manager opens from `/Applications`, and macOS asks once to let it access files on a removable volume.

## By hand

```sh
xcode-select --install                                   # Apple's command line tools, one time
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust, one time
cargo install tauri-cli --version "^2" --locked          # the Tauri CLI, one time

cargo tauri dev                                          # run from source, with the interface reloading
cargo tauri icon src-tauri/icons/icon.png                # the macOS icons
cargo tauri build                                        # the app, in target/release/bundle/macos/
```

The [Tauri CLI reference](https://v2.tauri.app/reference/cli/) describes `dev`, `icon` and `build`.

The app is signed ad hoc (`"signingIdentity": "-"` in `src-tauri/tauri.conf.json`). macOS treats every build as a
new app for its privacy settings, which is why `build.sh` resets the removable-volume decision.

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check.sh            # the tests, clippy and every lint step of the workflows
```

The logic lives in `crates/pm-core` and needs no window, so the tests also run on Linux.

## The workflows

CI builds the app on macOS for every push to `main` and every pull request. Build and release builds the universal
app (Apple silicon and Intel) from a version tag and publishes it; run by hand from the Actions tab with the version
left empty, it keeps `PluginManager-<version>-macOS.zip` as the run's artifact instead. Both use Rust 1.97.0 and the
Tauri CLI 2.12.6 from npm (`npx @tauri-apps/cli@2.12.6 build --target universal-apple-darwin`).
CONTRIBUTING.md lists the three workflows and the release steps.

## Screenshots

`bash scripts/make_screenshots.sh` writes the images in [`docs/screenshots/`](screenshots/README.md) from the real
interface on sample data. Its header names what it needs.
