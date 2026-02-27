# DLC Unlocker

DLC Unlocker is a Linux desktop application for managing CreamLinux and SmokeAPI DLC settings for Steam games.

## Features

- Scans installed Steam libraries and hides Steam runtimes, redistributables, and other non-game tools.
- Lets you add a local game folder and optionally link it to a Steam game.
- Shows Steam-reported installation and selected-integration activation as separate DLC statuses.
- Supports CreamLinux for native Linux games and SmokeAPI for Proton; SmokeAPI can also be selected for native games.
- Provides per-DLC switches, status filters, sorting, Steam Store links, six themes, and twelve interface languages.

## Installation

The installer places the application in the current user's `~/.local` directories. It does not need `sudo` or install system packages.

From a project checkout that contains the built release archive, run:

```bash
./install.sh
```

To install a downloaded archive, run:

```bash
./install.sh --archive /path/to/dlc-unlocker-linux-x86_64.tar.gz
```

The installer also supports downloading a latest public GitHub release. The repository must publish `dlc-unlocker-linux-x86_64.tar.gz` and its SHA-256 sidecar as release assets:

```bash
./install.sh --repo owner/repository
```

This workspace has no Git remote configured, so it does not yet include a repository-specific `curl | bash` command. The installer accepts `--repo OWNER/REPOSITORY`; the exact one-line command can be added after these files and release assets are published to the repository.

The installer checks the downloaded archive checksum and available runtime libraries, then adds a launcher to the application menu and, when a Desktop directory is available, to the desktop. `--check` validates an archive without installing it. Installation is per-user and does not modify the SQLite database or game files.

### Portable AppImage

A separate x86_64 AppImage was built for version 1.0.0: `DLC Unlocker_1.0.0_amd64.AppImage` (110.94 MiB). It bundles GTK 3, WebKitGTK 4.1, JavaScriptCore, and the runtime libraries detected by the Tauri bundler. This build artifact is currently local to the project checkout and has not been uploaded as a GitHub release asset.

After downloading the AppImage, make it executable and launch it:

```bash
chmod +x "DLC Unlocker_1.0.0_amd64.AppImage"
./"DLC Unlocker_1.0.0_amd64.AppImage"
```

AppImage needs a working FUSE setup on the host. If it reports a FUSE error, follow the [AppImage FUSE troubleshooting guide](https://docs.appimage.org/user-guide/troubleshooting/fuse.html).

## Requirements and compatibility

- Linux x86_64 with GNU libc 2.39 or newer for the current release build.
- For the tar archive, GTK 3 and WebKitGTK 4.1 runtime libraries are required from the distribution. The AppImage bundles these libraries.
- The host supplies GNU libc and graphics drivers; the AppImage does not include them.
- A Steam installation for automatic library discovery. Local game folders can also be added manually.

The installer is package-manager independent and does not reject a distribution by name. It reports missing shared libraries before installation. The current binary has only been built and checked on Arch Linux. Ubuntu 24.04+, Debian 13+, and current Fedora releases are plausible candidates because their package repositories provide WebKitGTK 4.1 and their glibc meets the current binary's minimum; they are not yet tested support claims ([Ubuntu package](https://packages.ubuntu.com/noble/libs/libwebkit2gtk-4.1-0), [Debian packages](https://packages.debian.org/trixie/libwebkit2gtk-4.1-0), [Fedora package](https://packages.fedoraproject.org/pkgs/webkitgtk/webkit2gtk4.1/)). Tauri documents Linux WebKitGTK requirements in its [system prerequisites](https://v2.tauri.app/start/prerequisites/) and [webview version guide](https://v2.tauri.app/reference/webview-versions/).

## Use

Open **DLC Unlocker** from the application menu. Select a Steam library or add a local game folder, choose a game, then use its DLC switches to change the selected integration's configuration. Restart the game for changes to take effect.

See the [user guide](docs/USER_GUIDE.md) for status meanings, integration behavior, and limitations.

## Scope and limitations

- The application manages Steam games only. It does not discover games from Heroic, Legendary, Lutris, or other launchers.
- `Official` reflects Steam's local installation metadata. It does not verify DLC file presence or account ownership.
- Steam Store catalog data provides DLC names and IDs; it does not prove a purchase or local file presence.
- Compatibility not explicitly verified by the project remains unverified.

