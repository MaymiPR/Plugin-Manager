# Plugin Manager

A macOS app (Rust + Tauri 2) that installs and updates your Ample Sound instruments and sample
libraries and your Sonnox plugins in one place. Each brand has its own tab and its own settings:
plugin formats, install folders and, for Ample, library folders.

## Build and run

You need macOS 13 or later.

**Easiest:** open Terminal in this folder and run `bash build.sh`. It installs what is missing
(Apple command line tools, Rust, the Tauri build tool), builds the app, copies it to
Applications and opens it. The first build takes 10 to 20 minutes; later ones are quick.

**On GitHub instead:** push this folder to a private GitHub repository. The workflow in
`.github/workflows/build-macos.yml` builds a universal app (Apple Silicon + Intel) on GitHub's
Macs; download `Plugin-Manager-macOS.zip` from the run's Artifacts. Because that copy is
downloaded and not notarized, macOS blocks it the first time: open it once, then go to System
Settings > Privacy & Security and click *Open Anyway*.

**By hand:**

```sh
# 1. Tools (one time)
xcode-select --install                                  # Apple command line tools
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo install tauri-cli --version "^2" --locked

# 2. Run in development mode
cd plugin-manager
cargo tauri dev

# 3. Build the .app
cargo tauri icon src-tauri/icons/icon.png               # makes the macOS .icns icon
cargo tauri build
open "target/release/bundle/macos"                      # drag Plugin Manager.app to Applications
```

Run the tests with `cargo test`.

## Using it

1. **Sign in.** Click *Sign in*. A window shows amplesound.net, and you sign in there as usual.
   When your account page loads, the app reads it and closes the window. Your password is only
   typed into Ample's own site. Later, *Check for updates* refreshes in the background with the
   saved session, and shows the window again only if Ample asks you to sign in.
   *Import saved page* also works: in a browser, open MyAmpleSound and use File > Save Page As.
2. **Settings.** Pick formats (default AU + VST3), where plugins go, and where libraries go.
3. **Install.** Tick instruments (or *Select all that need action*), choose Plugins and/or
   Libraries, and click *Install / Update*. Downloads run first, a few at a time, and resume if
   interrupted. Then macOS asks for your password **once** and every install in the batch runs.

## How it works

| Topic | Detail |
|---|---|
| Account data | Parsed from the MyAmpleSound page: owned product codes, the Mac `.pkg` and library `.zip` link for each, and release dates from *My Updates*. Versions come from file names (`ACX_4_1_0_Installer_...pkg`), because link text is sometimes wrong. Personal details on the page are never read. |
| Installed versions | Plugin bundles are scanned in the system, user and custom folders, and `CFBundleShortVersionString` is read from each `Info.plist`. Ample bundles are matched by bundle id `com.amplesound.<CODE>`. |
| Library location | Read from `/Applications/Ample Sound/<CODE>/Configs/com.amplesound.<CODE>.inst.plist` (`InstDir`, `SampleVersion`), the file the Ample installer creates. |
| Library updates | The app remembers which library `.zip` it installed. A different file name on your account page means Ample published a new library (for example the Ample China 4.1 libraries). Libraries installed before this app show as *Installed*; use *mark current* if you know they are the latest. |
| Format choice | Ample's `.pkg` has one choice per format (`installAU`, `installVST`, `installVST3`, `installAAX`, `installRectanglesVST3`). The app passes a choices file to `installer -applyChoiceChangesXML`. Ample locks VST3, so when you do not want VST3 the app deletes it after installing, unless you already had it. |
| Plugin folders | *System* runs Ample's package as-is. *User* and *Custom* unpack the package (`pkgutil --expand-full`), let it install only its support files, and copy each bundle to your folder. Logic and GarageBand only load AU from the Components folders. |
| Libraries | Apple's installer refuses to install onto an external drive from a background helper ("Authorization is required"), so the app does what the library package would do, as you and without a password: it unzips the download in a hidden `.plugin-manager-staging` folder inside your library folder, unpacks the package there with `pkgutil --expand-full` (nothing is installed), moves the `XXX_Library` folder into the library folder and points the plugin at it. Everything stays on that drive and each intermediate file is deleted as soon as the next step has it. A zip holding a plain `XXX_Library` folder is moved into place directly; one holding an installer app is opened for you. |
| macOS privacy | The administrator helper is not allowed to read your Downloads folder or external drives, so every installer is first moved (same disk, instant) into the app's own folder in `~/Library/Application Support/local.pluginmanager.app/work`. Your own files (*Install from file*) are copied, never moved. |
| Libraries on other drives | Every drive attached to the Mac (`/Volumes/*`, network shares skipped), the folders you add in Settings and the default library folder are searched up to four folders deep for `<CODE>_Library` folders. A found library the plugin is not using shows *Found, not linked*; *Link* points the plugin at it (no password needed). Installing an Ample plugin links an already-present library automatically. The search is breadth first, six folders deep, with its own budget per drive. The first scan of an external drive makes macOS ask whether Plugin Manager may access it: click Allow. If access was refused, the Ample tab shows a warning naming the drive, and *Drive access* shows what the app can read. The app's Info.plist carries the reason texts macOS requires before it will ask (`src-tauri/Info.plist`); `build.sh` resets the old decision so each new build asks again. |
| Library version | Read from inside the library folder (a file with "version" in its name, or a plist/JSON with a version key), plus `SampleVersion` from the plugin's config. |
| Sonnox | The list comes from the public feed behind sonnox.com/installer-database (`sonnox-installers.sonnox.workers.dev`): every product's latest macOS version, formats, release date and direct `.pkg.zip` link. Installed Sonnox plugins are matched to it by name; variants (SuprEsser LL, SuprEsser HR...) fall under their main product, and plugins shipped under other names (VoxDoubler's Thicken and Spread) are matched by a built-in list or by their bundle id. Anything still unrecognised can be filed with "Part of…"; Settings > Sonnox lists those choices. Downloads are unzipped, the package is unpacked to see what it installs, and formats you did not choose are removed afterwards. HDX (AAX DSP) installers are optional in Sonnox settings. |
| Uninstall | Select items and click *Uninstall*. You see every file and folder first, with sizes. Ample removes the plugin bundles (every format and folder), the product's folder in /Applications/Ample Sound (configs, riffs, uninstaller) and its install records; libraries only when you tick the box. Default is the Trash of each drive, so it can be undone; *Delete permanently* frees space at once. Libraries are removed by the app itself first (it has access to your drives); only what fails goes to the admin step. A failed step shows the actual error message. Activation Manager is kept. Only plugin bundles, `XXX_Library` folders and product folders inside the brand's app folder can ever be removed. |
| Sizes | The *Size* column shows space used on this Mac (plugins plus library) and the download size. The install bar shows the total download for your selection. |
| Ample activation | *Activation Manager* opens `/Applications/Ample Sound/ActivationManager3.app`. |
| Sonnox downloads | Sonnox's download server refuses plain downloads, so the app downloads through a sonnox.com window the way their site does. If a download does not start, click *Sign in* on the Sonnox tab, sign in, close the window and retry. *Install from file* installs an installer you downloaded yourself. |
| Settings per brand | Formats, plugin folders and library folders are stored per brand in `settings.json` (`vendors.ample`, `vendors.sonnox`). A new brand gets its own block with defaults. |
| Download, install, delete | Each product installs as soon as its download finishes, and its installer is deleted right after a successful install (unless *Keep installers* is on). A product keeps its download slot until it is installed, so only a few installers are on disk at once. |
| One password | Installs: the app starts its own binary once as an administrator helper (`--root-worker`, one standard macOS password prompt) and sends each product's steps to it through a named pipe in a private folder as downloads finish. The helper only runs steps that pass the same safety checks (`batch::render_op`) and exits when the batch ends or the app quits. Uninstalls run as one script with one prompt. |

Where things are stored: `~/Library/Application Support/local.pluginmanager.app/`
(`settings.json`, `state.json`, and `work/last-install.log`, the log of the last install).

## Tested here vs. to confirm on your Mac

Tested here: the parser against your real account page (all 37 products), scanning, version
comparison, the choice-file format, the generated install script (run in `sh`), the whole app
compiling and starting, and the UI with simulated installs.

To confirm on your Mac, in this order:
1. **One plugin.** Select one instrument, untick *Libraries*, and install. Check that only
   AU + VST3 appear.
2. **One library.** I could not download a library zip from here, so the app detects its
   contents at install time. Install one small library (Ample China Xun is a good first one)
   and check the result. If it fails, send me `work/last-install.log` and the output of
   `unzip -l <the library zip>`.
3. **Sign-in capture.** Click *Check for updates* and check that the list refreshes.

## Project layout

```
crates/pm-core/        All logic, testable without a window
  src/ample/           Account page parser, Ample product knowledge
  src/scan.rs          Find installed bundles and versions
  src/status.rs        Installed vs latest, per product
  src/pkg.rs           Package choices, unpack, find bundles
  src/plan.rs          Turn a selection into install steps
  src/batch.rs         One-password install script, progress parsing
  src/library.rs       Library paths, inst.plist, zip contents
  src/download.rs      Resumable downloads
  src/sonnox.rs        Sonnox feed, catalog, matching installed plugins
src-tauri/             The app: commands, sign-in window, install runner
ui/                    Plain HTML/CSS/JS interface (no build step)
```

## Shortcuts

| Keys | Does |
|---|---|
| ⌘1 / ⌘2 | Ample Sound / Sonnox tab |
| ⌘F | Search |
| ⌘R | Check for updates |
| ⌘A | Select everything visible |
| ⌘, | Settings |
| Esc | Close menu, clear search, hide progress |
| Click / Shift-click a row | Select / select a range |
| ▸ | Show every installed file, version, size and location |

## Adding another brand

1. Add a module next to `ample/` and `sonnox.rs` that produces the product list (name, latest
   version, download URL) and matches installed bundles to it.
2. Add the brand id to `VENDORS` in `settings.rs` so it gets its own settings block.
3. Add a branch in `installer.rs::items_for` and a tab in `ui/`. Downloading, unpacking, format
   selection, custom folders and the one-password install already work for any `.pkg`.
