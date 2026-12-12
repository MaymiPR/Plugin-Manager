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
bash scripts/check.sh          # every step a tool is present for
bash scripts/check.sh --app    # also builds the app (macOS, Tauri CLI)
```

It runs the steps of the Lint and CI workflows: `scripts/check_repo.py`, markdownlint-cli2, yamllint, actionlint,
shellcheck, the Rust tests and clippy with warnings as errors. It prints one `CHECK` line and exits 0 only when no
step failed and none is incomplete. It installs nothing: markdownlint-cli2 0.24.1, yamllint 1.38.0, actionlint
1.7.12 and shellcheck are installed by hand once.

## Changing the code

1. Branch `fix/<slug>`, `feature/<slug>` or `chore/<slug>` from main.
2. Make the change, with its test.
3. `bash scripts/check.sh` passes. Open a pull request; Lint and CI run on it.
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
| `scripts/` | `check.sh` (the local check), `check_repo.py`, `bump_version.py`, `release_notes.py`, `make_screenshots.sh` and its helpers in `screenshots/` |
| `.github/` | the three workflows, the issue forms, the pull request template, `RELEASE_CHECKLIST.md`, CODEOWNERS |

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

One version for the app, `0.1.0` until the first release, then `1.0.0`; a new feature raises the middle number, a
fix the last. `scripts/bump_version.py` writes it into the root `Cargo.toml` (both crates inherit it),
`src-tauri/tauri.conf.json` and `Cargo.lock`, and is the only way a version changes; `scripts/check_repo.py` fails
when the files disagree. A tag is the bare version (`1.2.0`, `1.2.0-rc.1`), without a leading `v`.

## Making a release

`.github/RELEASE_CHECKLIST.md` is the list to tick, opened as an issue:
`gh issue create --title "Release x.y.z checklist" --body-file .github/RELEASE_CHECKLIST.md`. In short:

1. `CHANGELOG.md` holds the version's entries under `## Unreleased`.
2. `bash scripts/check.sh --app` passes, Lint and CI are green on main, and the build has run on a Mac.
3. `python scripts/bump_version.py x.y.z` writes the version, dates the CHANGELOG section and commits. Push main.
4. On approval, `python scripts/bump_version.py x.y.z --tag` and `git push origin x.y.z`, or run Build and release by
   hand with the version. It publishes `PluginManager-x.y.z-macOS.zip`, `SHA256SUMS.txt`, the attestation and the
   notes (`scripts/release_notes.py`); a `-rc.N` version publishes a pre-release.

## Workflows

| Workflow | Trigger | Does |
|---|---|---|
| Lint (`lint.yml`) | push to main, pull request, by hand | Markdown, YAML, `scripts/check_repo.py`, actionlint with shellcheck, the shell scripts; one Ubuntu job |
| CI (`ci.yml`) | push to main and pull request (documents and `docs/` ignored), by hand | on macOS: the Rust tests, clippy and a build of the app, zero warnings |
| Build and release (`release.yml`) | a version tag; by hand, with a version to publish it or without for an artifact only | the version checked against every file, the universal app, and on publish: checksums, attestation, notes, the GitHub release |

Every action is GitHub-owned and pinned by commit SHA; every job has `contents: read` unless it publishes the
release, and a time limit.

## Frozen identity

| Item | Value |
|---|---|
| Bundle identifier | `local.pluginmanager.app` (the app's privacy decisions and data folder follow it) |
| Data folder | `~/Library/Application Support/local.pluginmanager.app/` with `settings.json`, `state.json`, `work/` |
| Settings keys | `vendors.ample`, `vendors.sonnox` and the keys of `VendorSettings` |
| Library staging folder | `.plugin-manager-staging` inside the library folder |

## Deviations from the standard

The owner's other repositories each follow a STANDARDS.md written for their kind of project; this repository has
none of its own and follows them for its documents, naming, branches, commits, licence and workflows, with these
differences:

- CI runs on `macos-15`, because the app builds only on macOS.
- The Tauri CLI comes from npm at an exact version (`@tauri-apps/cli`), and Rust from the runner's rustup at an exact
  version, as no GitHub-owned action provides either.
- `scripts/check_repo.py` reads the anonymized pages in `crates/pm-core/tests/fixtures/` as verbatim third-party
  text, and lets macOS's `/Users/Shared` and the tests' `/Users/me` pass the path rule.
