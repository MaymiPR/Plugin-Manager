# CLAUDE.md: instructions for working in Plugin Manager

Plugin Manager is a macOS app that installs, updates and uninstalls Ample Sound and Sonnox plug-ins and Ample
sample libraries (AGPL-3.0). Rust and Tauri 2: the logic in `crates/pm-core`, the app in `src-tauri`, the interface in
`ui/`. Read this page first, then [CONTRIBUTING.md](CONTRIBUTING.md) (how to build, test and change it).

## The check

```text
bash scripts/check.sh
bash scripts/check.sh --app      (also builds the app; macOS only)
```

It runs the repository checks, the lint tools, the Rust tests and clippy with warnings as errors, prints one `CHECK`
line and exits 0 only when no step failed and none is incomplete. Run it before every commit that is handed over,
every push and every pull request. The tests run on Linux; the app itself builds and runs only on macOS.

## Where things are

| Path | Holds |
|---|---|
| `crates/pm-core/` | all logic and its tests; fixtures in `tests/fixtures/` |
| `src-tauri/` | the Tauri app: commands, install and uninstall runs, sign-in and download windows |
| `ui/` | plain HTML, CSS and JavaScript, no build step |
| `docs/` | `BUILDING.md`, `how-it-works.md`, branding, screenshots |
| `scripts/` | the check, the version and release-notes scripts, `make_screenshots.sh` |
| `.github/` | the Lint, CI and Build and release workflows, issue forms, the release checklist |

## Rules for a change

- Work on `feature/<slug>`, `fix/<slug>` or `chore/<slug>`; `main` is the only long-lived branch.
- A commit has one imperative subject line of at most 72 characters and an optional body with what and why; no
  quotations, absolute paths or session names. Commits carry the owner's no-reply identity.
- A change to what is installed, placed or removed has a test in `crates/pm-core` and runs on a Mac before it is
  merged.
- Every path the administrator helper touches passes the checks in `batch.rs`; a new kind of step adds its check
  and its test.
- Versions are written by `scripts/bump_version.py`, never by hand.
- Documents use the reference voice, no logs or dated notes, no em or en dashes; [docs/how-it-works.md](docs/how-it-works.md)
  is the one place that says how each step works.
- The frozen identity in CONTRIBUTING.md never changes.

## Never

- Never write an account name, e-mail address, password, session cookie or a real drive or machine name into a
  tracked file, a commit message or an issue. Fixtures are anonymized.
- Never commit an installer, a library or any other file of Ample Sound or Sonnox.
- Never push, tag, publish a release or change the repository's visibility without the owner's approval for that
  action.
