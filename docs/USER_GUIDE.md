# User Guide

## Start with a Steam library

Open DLC Unlocker from the application menu. The app scans Steam locations it can discover. If the library is not found, choose its Steam folder in the sidebar and refresh the game list.

Only entries that Steam identifies as games are shown. Proton tools, Steam Linux Runtime entries, Steamworks Common Redistributables, and similar tools are filtered out.

## Add a local game

Choose **Add local game**, select the folder containing the game files, and enter a display name. The display name is independent from the Steam catalog title.

To load the Steam DLC catalog and Steam installation status for this game, link the local card to its Steam game using the Steam search field in the editor. The linked AppID can be changed or removed for local cards.

Choose the runtime and integration for the game:

| Runtime | Default integration | Other available choice |
| --- | --- | --- |
| Native Linux | CreamLinux | Smoke |
| Proton | Smoke | CreamLinux is unavailable |

Steam-discovered cards are already linked to their Steam AppID. Their identity link cannot be changed.

## Understand DLC statuses

Each DLC may show more than one status because Steam installation and integration activation are separate facts:

- **Official** means Steam's local manifests or depot metadata indicate that Steam installed the DLC.
- **CreamAPI** or **Smoke** means the selected integration's configuration activates the DLC.
- **Not Activated** means the selected integration's configuration does not activate the DLC.

For example, a DLC can be both **Official** and **Not Activated**. SmokeAPI controls DLC activation through its configuration, including DLC installed through Steam. CreamLinux does not add an override for an officially installed DLC, but an existing override can be turned off.

These statuses do not inspect the DLC's content files and do not query account ownership. Steam catalog results are used for DLC names and IDs, not as proof of purchase or file presence.

## Change DLC settings

Use the switch beside a DLC to turn it on or off in the selected integration. The change is written immediately to that integration's configuration and takes effect the next time the game starts. **Enable all** applies the integration's bulk-enable behavior to eligible DLCs. Use the status filter and sort control to narrow the list.

When an integration needs to replace or add game files, the application preserves recoverable originals and rejects conflicting backups. Native CreamLinux may add its launch command to the Steam game options; Steam must be closed before that operation. Do not remove the generated backup files while the integration is in use.

The game title opens its Steam Store page. Clicking a DLC title opens that DLC's Steam Store page in the system browser.

## Catalog, cache, and settings

Game and DLC titles come from Steam's public Store catalog. Successful catalog responses are cached locally for 24 hours; cached data remains visible if Steam cannot be reached.

The app stores its library choices, game-card edits, integration selection, and catalog cache in a local SQLite database. It does not ask for Steam credentials. Theme and language choices are stored locally by the interface.

## Compatibility limits

- The application is Linux-only and the current release build targets x86_64 GNU/Linux.
- Proton support uses SmokeAPI. CreamLinux is for Native Linux games only.
- Native SmokeAPI can be selected, but support is unverified unless the project has compatibility information for that game.
- Steam metadata and integration configs are the sources for the displayed statuses; DLC file presence is not checked.
- Non-Steam launchers and games managed by them are outside the supported scope. A local folder can be added manually, but linking it to Steam is required for Steam's DLC catalog and installation status.

