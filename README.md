# Plugin Manager

A macOS app that installs, updates and uninstalls your Ample Sound instruments, their sample
libraries, and your Sonnox plugins from one window.

![macOS 13+](https://img.shields.io/badge/macOS-13%2B-black)
![Rust + Tauri 2](https://img.shields.io/badge/Rust-Tauri%202-orange)
![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)

![The Ample Sound tab: each instrument with its installed formats, latest version, plugin and library status, and release date. Three instruments are selected and the Install / Update button is active.](docs/images/ample-tab.png)

## Features

- **Everything you own in one list.** Ample Sound products come from your MyAmpleSound account,
  Sonnox products from Sonnox's public installer list. Each brand has its own tab.
- **Out-of-date detection.** Compares installed plugin versions with the latest release and flags
  missing formats, updates and unlinked libraries.
- **Pick your formats.** Install only AU and VST3 (the default), or add VST2 or AAX. Formats you
  did not choose are left out or removed after installing.
- **Libraries on an external drive.** Finds `XXX_Library` folders on any attached drive, shows
  their version, and installs new ones straight onto the drive you choose, no password needed.
- **One password per batch.** Each product installs as soon as its download finishes, and its
  installer is deleted afterwards to save space.
- **Clean uninstall.** Shows every file and folder with sizes before removing anything, and
  moves them to the Trash by default.

Click ▸ on any row to see each installed file, its version and its folder:

![Ample Guitar M expanded: the AU and VST3 plugin bundles with versions and folders, and the library on the Music SSD drive, each with a Show button.](docs/images/product-details.png)

The Sonnox tab works the same way, with licences handled by iLok:

![The Sonnox tab listing Oxford and Toolbox plugins with installed formats, latest version, and status such as Update available, Up to date and Missing formats.](docs/images/sonnox-tab.png)

## Quick start

You need macOS 13 or later. In Terminal, from the project folder:

```sh
bash build.sh
```

The script installs anything missing (Apple command line tools, Rust, the Tauri CLI), builds the
app, copies it to `/Applications` and opens it. The first build takes 10 to 20 minutes; later
builds are quick. If it fails, the full output is in `build.log`.

When macOS asks whether Plugin Manager may access a removable volume, click **Allow** so it can
find libraries on external drives. The app does not need Full Disk Access.

## Usage

1. **Sign in.** On the Ample Sound tab, click **Sign in to Ample Sound** and sign in on
   amplesound.net in the window that opens. The app reads your account page and closes the
   window. Your password is only typed into Ample's site. The Sonnox tab needs no account to
   list products.
2. **Choose settings.** Open **Settings** (⌘,) to pick formats, where plugins go, and where new
   libraries go. Each brand has its own settings.
3. **Select.** Tick products, or click **Select needed** to pick everything that needs action.
   Use the filter chips (**Needs action**, **Installed**, **Not installed**) and search to narrow
   the list.
4. **Install.** Choose **Plugins**, **Libraries** or both, then click **Install / Update**. macOS
   asks for your password once. Progress shows in a panel you can hide and reopen.

<img src="docs/images/install-progress.png" alt="The install progress panel: two downloads finished, a third at 58 of 141 MB, and the first product installing." width="520">

Other actions:

- **Uninstall:** select products and click **Uninstall**. Tick the library box to remove sample
  libraries too.
- **Link a found library:** a library shown as *Found, not linked* has a **Link** button that
  points the plugin at it.
- **Open Activation Manager**, **Import saved account page**, and **Sign in to sonnox.com** are
  in the ⋯ menu on each tab.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| ⌘1 / ⌘2 | Ample Sound / Sonnox tab |
| ⌘F | Search |
| ⌘R | Check for updates |
| ⌘A | Select everything visible |
| ⌘, | Settings |
| Esc | Close menu, clear search, hide progress |
| Shift-click a row | Select a range |

## Configuration

<img src="docs/images/settings-ample.png" alt="Ample Sound settings: formats to install (AU and VST3 ticked), where plugins go (system folders selected), and the sample library folder set to /Volumes/Music SSD." width="450" align="right">

Settings are per brand:

- **Formats to install:** AU, VST3, VST2, AAX. Ample can also install its standalone app;
  Sonnox can add Pro Tools HDX (AAX DSP) versions.
- **Where plugins go:** system folders (recommended), your user folders, or custom folders.
- **Sample libraries (Ample):** the folder new libraries go in, plus extra folders to search.
  Pick a whole drive to use Ample's own `Applications/Ample Sound/<instrument>` layout on it.

**General** holds the download folder, how many downloads run at once, *Keep installers*, and
*Check drive access*.

Settings, cached account data and the last install log live in
`~/Library/Application Support/local.pluginmanager.app/`.

<br clear="right">

For what happens behind each step (sign-in, format choices, library placement, the password
helper, uninstall safety checks), see [docs/how-it-works.md](docs/how-it-works.md).

## Contributing

Build steps, tests, the project layout and how to add another brand are in
[docs/development.md](docs/development.md). Run `cargo test --workspace` before sending changes.

## License

[GPL-3.0](LICENSE). Not affiliated with Ample Sound or Sonnox. Product licences are still
handled by Ample's Activation Manager and iLok License Manager.
