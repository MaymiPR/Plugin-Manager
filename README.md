<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/branding/pluginmanager-banner-dark.svg">
    <img src="docs/branding/pluginmanager-banner-light.svg" alt="Plugin Manager: Ample Sound and Sonnox plug-ins, installed and kept up to date on macOS" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/MaymiPR/Plugin-Manager/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/MaymiPR/Plugin-Manager?color=B86E00&label=release"></a>
  <a href="https://github.com/MaymiPR/Plugin-Manager/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/MaymiPR/Plugin-Manager/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Platform: macOS 13+" src="https://img.shields.io/badge/platform-macOS%2013%2B-1C1E26">
  <img alt="Brands: Ample Sound, Sonnox" src="https://img.shields.io/badge/brands-Ample%20Sound%20%7C%20Sonnox-1C1E26">
  <img alt="Formats: AU, VST3, VST2, AAX" src="https://img.shields.io/badge/formats-AU%20%7C%20VST3%20%7C%20VST2%20%7C%20AAX-1C1E26">
  <a href="LICENSE"><img alt="License: AGPL v3" src="https://img.shields.io/badge/license-AGPL--3.0-B86E00"></a>
  <a href="https://claude.com/claude-code"><img alt="Built with Claude Code" src="https://img.shields.io/badge/built%20with-Claude%20Code-D97757?logo=claude&logoColor=white"></a>
</p>

# Plugin Manager

A macOS app that installs, updates and uninstalls two brands' plug-ins from one window, in the formats and folders
you choose: Ample Sound's virtual instruments (guitars, basses, Chinese and other world instruments) with their sample
libraries, and Sonnox's Oxford and Toolbox effect plug-ins.

<p align="center">
  <img
    src="docs/screenshots/hero.png"
    alt="The Ample Sound tab: each instrument with its installed formats, latest version, plug-in and library status and
    release date, three of them selected above the install bar"
    width="100%">
</p>

| Brand | Products come from | Installs |
|---|---|---|
| **Ample Sound** | your MyAmpleSound account, read after you sign in on amplesound.net | instruments in AU, VST3, VST2 or AAX, the standalone app, and the sample libraries, onto any drive |
| **Sonnox** | Sonnox's public installer list; licences stay in iLok License Manager | plug-ins in AU, VST3 or AAX, with Pro Tools HDX versions if you want them |

> Plugin Manager is an independent project. It is not affiliated with, endorsed by or sponsored by Ample Sound or
> Sonnox. It downloads their installers from their own servers and includes none of their files. Activation stays
> with Ample's Activation Manager and iLok License Manager.

## How it was built

Plugin Manager is made with Claude (Anthropic's AI): the code, the tests and this documentation. What it installs
and removes is tried on the maintainer's own Mac with the brands' real installers.

## Features

- **Everything you own in one list.** One tab per brand, Ample's instruments grouped by family, with filters for
  what needs action, what is installed and what is not.
- **Out of date at a glance.** Installed versions are read from the plug-ins themselves and compared with the latest
  release; missing formats, updates and unlinked libraries are flagged.
- **Your formats, your folders.** AU and VST3 by default, VST2 and AAX if you want them; in the system folders, your
  user folders or folders you pick. Formats you did not choose are left out or removed afterwards.
- **Every file of a product in one row.** Open a row to see each installed bundle and library with its version and
  folder.

  <img
    src="docs/screenshots/ample-details.png"
    alt="Ample Guitar M opened: its AU and VST3 bundles with version 4.1.0 and their folders, and its library on the
    Samples drive, each with a Show button"
    width="100%">

- **Libraries on an external drive.** Libraries already on an attached drive are found and linked to their
  plug-in. New ones are unpacked straight onto the drive you choose, without a password.
- **One password per batch.** Each product installs as soon as its download finishes, and its installer is deleted
  afterwards to save space.
- **Sonnox variants counted once.** SuprEsser LL and HR, and VoxDoubler's Thicken and Spread, count under their
  product.

  <img src="docs/screenshots/sonnox.png" alt="The Sonnox tab: Oxford and Toolbox plug-ins with installed formats, latest version and status such as Update available, Up to date and Missing formats" width="100%">

- **A clean uninstall.** Every file and folder is listed with its size first, and moved to the Trash by default.

## Quick start

On a Mac with macOS 13 or later, Apple silicon or Intel:

1. Download `PluginManager-<version>-macOS.zip` from the
   [latest release](https://github.com/MaymiPR/Plugin-Manager/releases/latest), unzip it and drag **Plugin Manager**
   to Applications.
2. Open it. The app is not notarized by Apple, so macOS blocks the first launch: close the message, click **Open
   Anyway** in System Settings > Privacy & Security, and confirm. On macOS 13 and 14, Control-click the app and
   choose **Open** instead.
3. When macOS asks whether Plugin Manager may access files on a removable volume, click **Allow**, so it can find
   libraries on external drives. It needs no Full Disk Access.

Check: Plugin Manager opens, and its Sonnox tab lists Sonnox's products.

Each release lists SHA-256 checksums in `SHA256SUMS.txt`, and its zip carries a GitHub build provenance attestation
(`gh attestation verify <file> --repo MaymiPR/Plugin-Manager`), so a download can be checked.

To build it yourself instead: clone the repository and run `bash build.sh` in it. The script installs what is missing
(Apple's command line tools, Rust, the Tauri CLI), builds the app, copies it to `/Applications` and opens it; the
[build guide](docs/BUILDING.md) has the details.

## Usage

1. **Sign in.** On the Ample Sound tab, click **Sign in to Ample Sound** and sign in on amplesound.net in the window
   that opens. The app reads your account page and closes the window; your password is typed only into Ample's site.
   The Sonnox tab needs no sign-in.
2. **Choose settings.** **Settings** (⌘,) holds the formats, the plug-in folders and the library folder, per brand.
3. **Select.** Tick products, or click **Select needed** for everything that needs action. Shift-click selects a
   range.
4. **Install.** Choose **Plugins**, **Libraries** or both, then **Install / Update**. macOS asks for your password
   once; the progress panel can be hidden and reopened.

   <img src="docs/screenshots/pluginmanager-progress.png" alt="The install progress panel: two downloads finished, a third at 58 of 141 MB, and the first product installing" width="520">

More:

- **Uninstall:** select products and click **Uninstall**. Tick the library box to remove the sample libraries too.
- **Link a library:** a library marked *Found, not linked* has a **Link** button that points its plug-in at it.
- **The ⋯ menu** on each tab: **Open Activation Manager**, **Import saved account page** (when signing in through
  the window does not work), **Sign in to sonnox.com** (when a Sonnox download does not start).

| Keys | Action |
|---|---|
| ⌘1, ⌘2 | Ample Sound tab, Sonnox tab |
| ⌘F | Search |
| ⌘R | Check for updates |
| ⌘A | Select everything shown |
| ⌘, | Settings |
| Esc | Close a menu, clear the search, hide the progress panel |

## Configuration

<img src="docs/screenshots/pluginmanager-settings.png" alt="Ample Sound settings: AU and VST3 ticked, plug-ins in the system folders, and new libraries going to /Volumes/Samples" width="420" align="right">

Each brand has its own settings:

- **Formats to install:** AU, VST3, VST2, AAX; Ample's standalone app; Sonnox's Pro Tools HDX versions.
- **Where plug-ins go:** the system folders (recommended), your user folders, or custom folders.
- **Sample libraries (Ample):** the folder new libraries go in, and more folders to search. A whole drive gives
  Ample's own layout, `Applications/Ample Sound/<instrument>` on that drive.

**General** holds the download folder, the number of downloads at once, **Keep installers** and **Check drive
access**.

Settings, the cached product lists and the last install log are in
`~/Library/Application Support/local.pluginmanager.app/`. What happens behind each step is in
[docs/how-it-works.md](docs/how-it-works.md).

<br clear="right">

## Building from source

Rust 1.82 or later and the Tauri CLI 2, on macOS 13 or later; `build.sh` installs both. The steps by hand, the tests
and the workflows are in the [build guide](docs/BUILDING.md).

## Contributing

Found a bug? Open an [issue](https://github.com/MaymiPR/Plugin-Manager/issues/new) with the product, its version and
your macOS version, and attach `work/last-install.log` from the data folder when an install failed. To change the
code, read [CONTRIBUTING.md](CONTRIBUTING.md) for the tests, the local check, the repository layout and the release
steps. Changes per version are in [CHANGELOG.md](CHANGELOG.md).

## Security

Plugin Manager installs and removes software with administrator rights. A way to make it touch files outside what it
allows is a security bug. Please report it privately, as described in [SECURITY.md](SECURITY.md), not in a public
issue.

## License

Plugin Manager is open source under the [GNU Affero General Public License v3](LICENSE). It is built with
[Tauri](https://tauri.app) (MIT or Apache-2.0).

Ample Sound, Sonnox, Oxford and iLok are names of their owners and are used only to say which products the app
installs.
