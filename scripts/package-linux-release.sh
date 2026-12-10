#!/usr/bin/env bash
set -euo pipefail

bundle_dir=${1:?Usage: package-linux-release.sh APPIMAGE_BUNDLE_DIR OUTPUT_DIR}
output_dir=${2:?Usage: package-linux-release.sh APPIMAGE_BUNDLE_DIR OUTPUT_DIR}
project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
app_dir="$bundle_dir/DLC Unlocker.AppDir/usr"
archive=dlc-unlocker-linux-x86_64.tar.gz
shopt -s nullglob
appimages=("$bundle_dir"/'DLC Unlocker_'*_amd64.AppImage)
if (( ${#appimages[@]} != 1 )); then
  printf 'Expected one x86-64 DLC Unlocker AppImage in %s.\n' "$bundle_dir" >&2
  exit 1
fi

payload="$(mktemp -d)"
trap 'rm -rf -- "$payload"' EXIT
mkdir -p -- "$output_dir" "$payload/lib"
install -Dm755 -- "$app_dir/bin/dlc-unlocker" "$payload/bin/dlc-unlocker"
cp -a -- "$app_dir/lib/DLC Unlocker" "$payload/lib/"
install -Dm644 -- "$app_dir/share/applications/DLC Unlocker.desktop" \
  "$payload/share/applications/dlc-unlocker.desktop"
for icon in "$app_dir"/share/icons/hicolor/*/apps/dlc-unlocker.png; do
  install -Dm644 -- "$icon" "$payload/${icon#"$app_dir/"}"
done

tar -czf "$output_dir/$archive" -C "$payload" .
(
  cd -- "$output_dir"
  sha256sum "$archive" > "$archive.sha256"
)
bash "$project_dir/install.sh" --archive "$output_dir/$archive" --check

install -m755 -- "$project_dir/install.sh" "$output_dir/install.sh"
install -m755 -- "${appimages[0]}" "$output_dir/dlc-unlocker-linux-x86_64.AppImage"
(
  cd -- "$output_dir"
  sha256sum dlc-unlocker-linux-x86_64.AppImage > dlc-unlocker-linux-x86_64.AppImage.sha256
)
