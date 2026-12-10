# DLC Unlocker

DLC Unlocker is a Linux desktop application for managing DLC settings for Steam games with [CreamLinux](https://github.com/anticitizn/creamlinux) and [Smoke](https://github.com/acidicoala/smoke).

## Features

- Scans installed Steam libraries and hides Steam runtimes, redistributables, and other non-game tools.
- Lets you add a local game folder and optionally link it to a Steam game.
- Shows Steam-reported installation and selected-integration activation as separate DLC statuses.
- Supports CreamLinux for native Linux games and SmokeAPI for Proton; SmokeAPI can also be selected for native games.
- Provides per-DLC switches, status filters, sorting, Steam Store links, six themes, and twelve interface languages.

## Installation

Download and install the latest public release in one command:

```bash
curl -fsSL https://github.com/m-malanchuk/DLCUnlocker/releases/latest/download/install.sh | bash
```

### Portable AppImage

[Download the Linux x86-64 AppImage](https://github.com/m-malanchuk/DLCUnlocker/releases/latest/download/dlc-unlocker-linux-x86_64.AppImage), then run:

```bash
chmod +x dlc-unlocker-linux-x86_64.AppImage
./dlc-unlocker-linux-x86_64.AppImage
```

If you see a FUSE error, follow the [AppImage FUSE troubleshooting guide](https://docs.appimage.org/user-guide/troubleshooting/fuse.html).

## Requirements

- Linux x86-64 with GNU libc 2.39 or newer.
- GTK 3 and WebKitGTK 4.1 for the script-based installation. The AppImage bundles them.
- Steam for automatic library discovery. You can also add local game folders manually.

## Use

Open **DLC Unlocker** from the application menu. Select a Steam library or add a local game folder, choose a game, then use its DLC switches to change the selected integration's configuration. Restart the game for changes to take effect.

See the [user guide](docs/USER_GUIDE.md) for status meanings, integration behavior, and limitations.

## Scope and limitations

- The application manages Steam games only. It does not discover games from Heroic, Legendary, Lutris, or other launchers.
- `Official` reflects Steam's local installation metadata. It does not verify DLC file presence or account ownership.
- Steam Store catalog data provides DLC names and IDs; it does not prove a purchase or local file presence.
- Compatibility not explicitly verified by the project remains unverified.
