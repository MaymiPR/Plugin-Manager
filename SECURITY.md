# Security

Plugin Manager installs and removes software with administrator rights: it starts its own binary once per install as
an administrator helper, which runs the steps the app sends it. It also reads account pages and installer feeds from
the network and unpacks the packages it downloads. A way to make it install, change or remove something outside the
folders its checks allow (`batch::is_removable`, `batch::is_install_target`), to make the helper run a command that
did not pass `batch::render_op`, or to make it run something from the content of a page, a feed or a download, is a
security bug.

Please report one privately with GitHub's **Report a vulnerability** button (Security tab > Advisories), not in a
public issue. Include the app's version, the macOS version and the steps that trigger it. Leave out your account
details and the contents of your account page.

Fixes go into the next release; only the latest release is supported.

Every release lists its files in `SHA256SUMS.txt` and carries a GitHub build provenance attestation
(`gh attestation verify <file> --repo MaymiPR/Plugin-Manager`). The releases of this repository are the only download
location of the project.

The app never asks for your Ample Sound or Sonnox password: you sign in on the brand's own site, in a window the app
opens. The sign-in window's session stays on the Mac, and `state.json` in
`~/Library/Application Support/local.pluginmanager.app/` holds your account's product list: neither is ever attached
to an issue.
