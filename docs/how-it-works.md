# How Plugin Manager works

Reference for what the app does behind each button. For setup and everyday use, see the
[README](../README.md).

## Ample Sound

**Account data.** The app parses your MyAmpleSound account page: owned product codes, the Mac
`.pkg` and library `.zip` link for each, and release dates from *My Updates*. Versions come from
file names (`ACX_4_1_0_Installer_...pkg`) because the link text is sometimes wrong. Personal
details on the page are never read.

**Sign-in.** *Sign in* opens amplesound.net in a window and you sign in there. When your account
page loads, the app reads it and closes the window, so your password is only typed into Ample's
own site. *Check for updates* refreshes in the background with the saved session and shows the
window again only if Ample asks you to sign in. As a fallback, save the MyAmpleSound page in a
browser (File > Save Page As) and use *Import saved account page* in the ⋯ menu.

**Installed versions.** Plugin bundles are scanned in the system, user and custom folders, and
`CFBundleShortVersionString` is read from each `Info.plist`. Ample bundles are matched by bundle
id `com.amplesound.<CODE>`.

**Format choice.** Ample's `.pkg` has one choice per format (`installAU`, `installVST`,
`installVST3`, `installAAX`, `installRectanglesVST3`). The app passes a choices file to
`installer -applyChoiceChangesXML`. Ample locks VST3, so when you do not want VST3 the app
deletes it after installing, unless you already had it.

**Plugin folders.** *System* runs Ample's package as-is. *User* and *Custom* unpack the package
(`pkgutil --expand-full`), let it install only its support files, and copy each bundle to your
folder. Logic and GarageBand only load AU from the Components folders.

**Library location.** Read from
`/Applications/Ample Sound/<CODE>/Configs/com.amplesound.<CODE>.inst.plist` (`InstDir`,
`SampleVersion`), the file Ample's installer creates.

**Installing libraries.** Apple's installer refuses to install onto an external drive when it is
started from a background helper ("Authorization is required"). So the app does what the library
package would do, as you and without a password:

1. Unzip the download in a hidden `.plugin-manager-staging` folder inside your library folder.
2. Unpack the package there with `pkgutil --expand-full`. Nothing is installed.
3. Move the `XXX_Library` folder into the library folder and point the plugin at it.

Everything stays on that drive, and each intermediate file is deleted as soon as the next step
has it. If the library folder setting is a whole drive (for example `/Volumes/Music SSD`),
libraries go in `Applications/Ample Sound/<CODE>` on it, the same layout as Ample's installer.
A zip holding a plain `XXX_Library` folder is moved into place directly. A zip holding an
installer app is opened for you.

**Finding libraries on other drives.** The app searches every attached drive (`/Volumes/*`,
network shares and hidden mounts skipped), the folders you add in Settings and the default
library folder. The search is breadth first, up to six folders deep, with a cap on folders visited per
drive, and looks for `<CODE>_Library` folders. A library the plugin is not using shows
*Found, not linked*; *Link* points the plugin at it (no password needed). Installing an Ample
plugin links an already-present library automatically.

**Library version.** Read from inside the library folder (a file with "version" in its name, or
a plist or JSON with a version key), plus `SampleVersion` from the plugin's config.

**Library updates.** The app remembers which library `.zip` it installed. A different file name
on your account page means Ample published a new library. Libraries installed before this app
show as *Installed*; use *mark current* if you know they are the latest.

**Activation.** *Open Activation Manager* (⋯ menu) opens
`/Applications/Ample Sound/ActivationManager3.app`.

## Sonnox

**Product list.** Comes from the public feed behind sonnox.com/installer-database
(`sonnox-installers.sonnox.workers.dev`): every product's latest macOS version, formats, release
date and `.pkg.zip` link.

**Matching installed plugins.** By name. Variants (SuprEsser LL, SuprEsser HR) fall under their
main product. Plugins shipped under other names (VoxDoubler's Thicken and Spread) are matched by
a built-in list or by bundle id. Anything still unrecognised can be filed with *Part of…*;
Settings > Sonnox lists those choices.

**Downloads.** Sonnox's server refuses plain downloads, so the app downloads through a hidden
sonnox.com window the way their site does. If a download does not start, use *Sign in to
sonnox.com* in the ⋯ menu, then retry. *Install from file* installs an installer you downloaded
yourself.

**Installing.** Downloads are unzipped, the package is unpacked to see what it installs, and
formats you did not choose are removed afterwards. HDX (AAX DSP) installers are optional in
Sonnox settings. Licences are handled by iLok License Manager, not by this app.

## Installing and uninstalling

**Download, install, delete.** Each product installs as soon as its download finishes, and its
installer is deleted right after a successful install (unless *Keep installers* is on). A product
keeps its download slot until it is installed, so only a few installers are on disk at once.
Downloads resume if interrupted.

**One password.** The app starts its own binary once as an administrator helper
(`--root-worker`, one standard macOS password prompt) and sends each product's steps to it
through a named pipe in a private folder as downloads finish. The helper only runs steps that
pass the same safety checks (`batch::render_op`) and exits when the batch ends or the app quits.
Uninstalls run as one script with one prompt.

**macOS privacy.** The administrator helper may not read your Downloads folder or external
drives, so every installer is first moved (same disk, instant) into the app's own folder in
`~/Library/Application Support/local.pluginmanager.app/work`. Your own files (*Install from
file*) are copied, never moved.

**Drive access.** The first scan of an external drive makes macOS ask whether Plugin Manager may
access it: click Allow. If access was refused, the Ample tab shows a warning naming the drive,
and Settings > General > *Check drive access* shows what the app can read. The reason texts
macOS requires before it will ask are in `src-tauri/Info.plist`. `build.sh` resets the old
decision so each new build asks again.

**Uninstall.** Select items and click *Uninstall*. You see every file and folder first, with
sizes. For Ample this means the plugin bundles (every format and folder), the product's folder in
`/Applications/Ample Sound` (configs, riffs, uninstaller) and its install records; libraries only
when you tick the box. By default items go to the Trash of their drive, so it can be undone;
*Delete permanently* frees space at once. The app removes libraries itself first (it has access
to your drives), and only what fails goes to the admin step. Activation Manager is kept. Only
plugin bundles, `XXX_Library` folders and product folders inside the brand's app folder can ever
be removed.

**Sizes.** The *Size* column shows space used on this Mac (plugins plus library) and the download
size. The install bar shows the total download for your selection.

## Files

Everything lives in `~/Library/Application Support/local.pluginmanager.app/`:

| File | Holds |
|---|---|
| `settings.json` | Settings, one block per brand (`vendors.ample`, `vendors.sonnox`) plus shared download settings |
| `state.json` | Cached account data, the Sonnox feed and what the app installed |
| `work/last-install.log` | Log of the last install, useful when something fails |
