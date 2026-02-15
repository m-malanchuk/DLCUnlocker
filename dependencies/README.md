# Bundled integration files

This directory contains the upstream files used by the optional DLC configuration actions.
The application does not modify these bundled copies; it copies the required files into a
selected game's installation directory after showing a change preview.

## CreamLinux

- Upstream: <https://github.com/anticitizn/creamlinux>
- Release: [2.2.0](https://github.com/anticitizn/creamlinux/releases/tag/2.2.0)
- License: MIT (`creamlinux/LICENSE`)
- Files used: `cream.sh`, `cream_api.ini`, `lib32Creamlinux.so`, `lib64Creamlinux.so`
- Local release archive SHA-256: `2df7a3ab374051f3776268399755822cca127fbaec9d6023423699a134c43821`

The upstream release did not publish an archive checksum; the digest above was calculated
locally and is recorded for reference, not as an upstream signature.

## Smoke

- Upstream: <https://github.com/acidicoala/smoke>
- Release: [5.0.1](https://github.com/acidicoala/smoke/releases/tag/v5.0.1)
- License: public domain under the SQLite Blessing (`SmokeAPI/LICENSE.md`)
- Files used: `smoke32.dll`, `smoke64.dll`, `libsmoke32.so`, `libsmoke64.so`, `smoke.config.zon`
- Release archive SHA-256: `67e30c66096eabe06767cc0ae7a9109ba9fb3ba7045723aeb8d54658fe65d961`
- GitHub build-provenance attestation verified before extracting the Linux libraries.
- Native Linux library SHA-256 values: `libsmoke32.so` `cce89c1714cb3c88e0810053584aaeea1b19bf6d65be7d54987ce0bb471486d9`; `libsmoke64.so` `188c4ec7760db42a1c1050e8502c49466ea6c2a23930d555fa610f2ca211638a`.

Smoke v5 names its Windows proxy files `smoke32.dll` and `smoke64.dll`; the app chooses one
based on the selected game's `steam_api.dll` or `steam_api64.dll`. Native Linux uses
`libsmoke32.so` or `libsmoke64.so`, selected from the ELF class of `libsteam_api.so`.

Keep the directory names `creamlinux` and `SmokeAPI`: the application resolves releases from
these paths. The original game DLL is preserved beside the Smoke proxy with the upstream
`_o.dll` suffix. DLC override settings are written to `smoke.config.zon` next to that proxy.
