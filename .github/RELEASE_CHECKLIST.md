Release checklist for Plugin Manager. One list for every release: tick each item as it happens and close this issue
when the release is live. The flow in short is in CONTRIBUTING.md under "Making a release".

## Before the version bump

- [ ] The local check passes with zero warnings, with the app: `bash scripts/check.sh --app`; Lint and CI are green
  on `main` (`gh run list --branch main --limit 5`).
- [ ] Run on a Mac since the last change to it: sign in to Ample Sound, an install of a plug-in and its library onto
  an external drive, a Sonnox install, an update, an uninstall into the Trash, and a found library linked.
- [ ] `CHANGELOG.md` has everything user-facing under `## Unreleased`.
- [ ] The release gate passes: `python scripts/check_repo.py --release` (nothing private, no attribution form, no
  dash, one version in every file, `## Unreleased` first in the CHANGELOG, the hero screenshot, the icon and the
  social preview present).
- [ ] The frozen identity in CONTRIBUTING.md is unchanged, or the CHANGELOG states the migration.

## The bump and the tag

- [ ] `python scripts/bump_version.py <version> --dry`, then without `--dry`: every file and CHANGELOG.md updated,
  commit `Release <version>`, `main` pushed.
- [ ] A first release, or the workflows changed since the last one: Build and release run by hand on `main`
  (artifacts only), and its zip opened on a Mac.
- [ ] Approval for the tag recorded with its date.
- [ ] `python scripts/bump_version.py <version> --tag`, then `git push origin <version>`; or Build and release run by
  hand with the version typed in (a `-rc.N` version first for a pre-release).
- [ ] The release run is green on every job with zero warnings.

## After

- [ ] The release page is not a draft; its title is the version; it holds `PluginManager-<version>-macOS.zip` and
  `SHA256SUMS.txt`; the notes are the CHANGELOG section plus the footer.
- [ ] The zip downloaded on a Mac: its digest equals its line in `SHA256SUMS.txt`,
  `gh attestation verify <file> --repo MaymiPR/Plugin-Manager` passes, and the app opens after **Open Anyway**.
- [ ] The README's badges show the new version.
- [ ] First release only: the social preview uploaded and the repository settings applied (description, topics,
  squash merge, delete head branches on merge, rulesets protecting main and the release tags, secret scanning,
  private vulnerability reporting, GitHub-owned actions only).
- [ ] This issue closed.
