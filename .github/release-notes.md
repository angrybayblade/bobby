## Install

**Command line and web app** (macOS, Linux, Windows): download your platform's `bobby-<version>-<os>-<arch>` archive, or run `bobby update` if you have Bobby already.

**Desktop app** (macOS 11 or later, Apple Silicon and Intel): download `Bobby-<version>-macos-universal.zip`, unzip it and move `Bobby.app` to Applications. It carries its own server, so it works without the command line installed; if a Bobby is already running, it uses that one.

The app isn't signed with an Apple Developer ID yet, so macOS stops it the first time with "Bobby can't be opened". Allow it once, either way:

- **System Settings › Privacy & Security**, scroll to *"Bobby" was blocked*, and click **Open Anyway**.
- Or in a terminal: `xattr -dr com.apple.quarantine /Applications/Bobby.app`

Every file here is in `SHA256SUMS`, and each has signed build provenance: `gh attestation verify <file> --repo angrybayblade/bobby`.
