# Contributing to Plugin Manager

How to build, test and change the app. [CLAUDE.md](CLAUDE.md) is the short form for a session.

## The one rule

The app removes only what it installed or what you selected, and a change to what it installs or removes runs on a
Mac before it is merged. The tests prove the logic; only a Mac proves what `installer`, `pkgutil` and macOS privacy
do.

## Build

Rust 1.82 or later and the Tauri CLI 2 on macOS 13 or later. The commands are in [docs/BUILDING.md](docs/BUILDING.md).

## Tests

The tests live beside the code in `crates/pm-core/src/`, as Rust unit tests, and need no Mac:
`crates/pm-core/tests/fixtures/` holds an anonymized account page and a saved Sonnox feed.

| Module | Covers |
|---|---|
| `ample/parse.rs`, `ample/mod.rs` | reading products, links and versions from the account page |
| `pkg.rs` | package choices, which formats a choice installs, finding bundles in an unpacked package |
| `plan.rs` | a selection turned into install steps; library placement and its folder layout |
| `batch.rs` | the install and removal steps, the paths a step may touch, progress lines |
| `library.rs` | library paths and versions, finding libraries on drives |
| `sonnox.rs` | the feed, and matching installed plug-ins and their variants to products |
| `settings.rs`, `status.rs`, `uninstall.rs`, `scan.rs`, `version.rs`, `download.rs`, `worker.rs` | settings migration, product status, what an uninstall removes, bundle scanning, version order, resumable downloads, the helper's pipe |

A change to what the app installs, places or removes comes with a test.

## The local check

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```

Both pass with no warning before a change is handed over.

## Changing the code

1. Branch `fix/<slug>`, `feature/<slug>` or `chore/<slug>` from main.
2. Make the change, with its test.
3. The local check passes.
4. A change to what is installed, placed or removed runs on a Mac with the brand's real installers: say in the pull
   request which products and macOS version.
5. Squash merge; add the CHANGELOG line under `## Unreleased`.

## Repository layout

| Path | Holds |
|---|---|
| `crates/pm-core/` | all logic, testable without a window: `ample/` (account page), `sonnox.rs` (feed and matching), `scan.rs` and `status.rs` (installed against latest), `pkg.rs`, `plan.rs` and `batch.rs` (from a selection to safe install steps), `library.rs`, `uninstall.rs`, `download.rs`, `worker.rs` (the administrator helper's pipe), `settings.rs`, `state.rs`; `examples/` (`parse_page`, `overview_json`) |
| `src-tauri/` | the app: `commands.rs` (what the interface calls), `installer.rs` and `remover.rs` (install and uninstall runs), `ample_login.rs` and `sonnox_web.rs` (sign-in and download windows), `Info.plist` (the privacy texts macOS shows) |
| `ui/` | the interface: plain HTML, CSS and JavaScript, no build step |
| `docs/` | `BUILDING.md`, `how-it-works.md`, `branding/`, `screenshots/` |
| `scripts/` | `make_screenshots.sh` and its helpers in `screenshots/` |

## How the parts talk

The interface calls the app's commands through Tauri (`window.__TAURI__.core.invoke`) and listens for progress
events. For an install the app starts its own binary once as an administrator (`--root-worker`, one password
prompt) and sends each product's steps to it as JSON lines through a named pipe in a private folder; the helper
runs only steps that pass `batch::render_op`. How each step works is in [docs/how-it-works.md](docs/how-it-works.md).

## Adding another brand

1. Add a module beside `ample/` and `sonnox.rs` that produces the product list (name, latest version, download URL)
   and matches installed bundles to it.
2. Add the brand's id to `VENDORS` in `settings.rs`, so it gets its own settings block.
3. Add a branch in `installer.rs` (`items_for`) and a tab in `ui/`. Downloading, unpacking, format selection, custom
   folders and the one-password install work for any `.pkg`.

## Versions

One version for the app, `0.1.0` until the first release: `version` in the root `Cargo.toml` (both crates inherit
it) and in `src-tauri/tauri.conf.json`, which must match.

## Frozen identity

| Item | Value |
|---|---|
| Bundle identifier | `local.pluginmanager.app` (the app's privacy decisions and data folder follow it) |
| Data folder | `~/Library/Application Support/local.pluginmanager.app/` with `settings.json`, `state.json`, `work/` |
| Settings keys | `vendors.ample`, `vendors.sonnox` and the keys of `VendorSettings` |
| Library staging folder | `.plugin-manager-staging` inside the library folder |

## Deviations from the standard

The owner's other repositories each follow a STANDARDS.md written for their kind of project; this repository has
none of its own and follows their documents, naming, branches and commits, with these differences:

- The licence is GPL-3.0, not AGPL-3.0.
- The local check is the two commands above; there is no `scripts/check.sh`.
- The one workflow, `build-macos.yml`, builds the app on push and uses third-party actions without commit pins.
