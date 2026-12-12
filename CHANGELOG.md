# Changelog

User-facing changes per version, newest first. `## Unreleased` collects the next version. Under each version:
`### Highlights` (prose, optional), then `### New`, `### Improved`, `### Fixed`, `### Known issues`, each only when it
has content, with bullets `- **Topic:** what changed`.

## Unreleased

### Highlights

The first version: Ample Sound instruments, their sample libraries and Sonnox plug-ins, installed, updated and
uninstalled from one window.

### New

- **Ample Sound tab:** the products of your MyAmpleSound account, read after you sign in on amplesound.net, with
  installed and latest versions, formats, library state and release dates.
- **Sonnox tab:** every Sonnox product from Sonnox's public installer list, with variants (SuprEsser LL and HR,
  VoxDoubler's Thicken and Spread) grouped under their product.
- **Formats and folders:** AU, VST3, VST2 and AAX per brand, in the system folders, your user folders or custom
  folders.
- **Sample libraries:** found on any attached drive and linked to their plug-in; new libraries are unpacked straight
  onto the drive you choose, without a password.
- **Install:** each product installs as soon as its download finishes, with one password per batch, and its installer
  is deleted afterwards unless you keep installers.
- **Uninstall:** every file and folder listed with sizes first, moved to the Trash by default, libraries only when
  ticked.
- **Downloads:** each release holds the app for Apple silicon and Intel as one zip, with its checksum and a build
  provenance attestation.

### Known issues

- **Sonnox downloads:** Sonnox's server refuses plain downloads, so the app downloads through a hidden sonnox.com
  window; when one does not start, sign in to sonnox.com from the ⋯ menu and retry.
- **Library installer apps:** a library delivered as an installer app, not a package, is opened for you to click
  through.
- **Signing:** builds are signed ad hoc, so macOS asks for drive access again after every new build.
