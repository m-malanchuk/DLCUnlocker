#!/usr/bin/env bash
set -Eeuo pipefail

readonly APP_ID="dlc-unlocker"
readonly DEFAULT_REPOSITORY="m-malanchuk/DLCUnlocker"
readonly RELEASE_ASSET="dlc-unlocker-linux-x86_64.tar.gz"
readonly LOCAL_BUNDLE_DIRECTORY="src-tauri/target/release/bundle/local"

fail() {
  printf 'DLC Unlocker installer: %s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'EOF'
Usage: install.sh [--repo OWNER/REPOSITORY | --archive PATH] [--check]

Install DLC Unlocker into the current user's home directory.

Options:
  --repo OWNER/REPOSITORY  Download the latest GitHub release and verify its SHA-256 sidecar.
  --archive PATH           Install a local release archive.
  --check                  Validate the release archive without installing it.
  -h, --help               Show this help.

When piped into Bash with no source option, the installer downloads the latest
public DLC Unlocker release. When run from a file, it looks for the built archive
in src-tauri/target/release/bundle/local/ relative to the project checkout.
The installer does not require sudo and does not install system packages.
EOF
}

download_file() {
  local url="$1"
  local target="$2"

  if command -v curl >/dev/null 2>&1; then
    curl --fail --location --silent --show-error --retry 2 "$url" --output "$target" \
      || fail "download failed: $url"
  elif command -v wget >/dev/null 2>&1; then
    wget --quiet --output-document="$target" "$url" \
      || fail "download failed: $url"
  else
    fail 'curl or wget is required to download a GitHub release.'
  fi
}

sha256_file() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{ print $1 }'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{ print $1 }'
  else
    fail 'sha256sum or shasum is required to verify release downloads.'
  fi
}

REPOSITORY=""
ARCHIVE_ARGUMENT=""
CHECK_ONLY=0
while (($#)); do
  case "$1" in
    --repo)
      (($# >= 2)) || fail '--repo requires OWNER/REPOSITORY.'
      REPOSITORY="$2"
      shift 2
      ;;
    --archive)
      (($# >= 2)) || fail '--archive requires a file path.'
      ARCHIVE_ARGUMENT="$2"
      shift 2
      ;;
    --check)
      CHECK_ONLY=1
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *) fail "unknown option: $1" ;;
  esac
done

[[ -z "$REPOSITORY" || -z "$ARCHIVE_ARGUMENT" ]] \
  || fail 'choose either --repo or --archive, not both.'

if [[ -z "$REPOSITORY" && -z "$ARCHIVE_ARGUMENT" ]]; then
  SCRIPT_SOURCE="${BASH_SOURCE[0]:-}"
  case "$SCRIPT_SOURCE" in
    ''|/dev/stdin|/dev/fd/*|/proc/self/fd/*) REPOSITORY="$DEFAULT_REPOSITORY" ;;
    *) SCRIPT_DIR="$(cd -- "$(dirname -- "$SCRIPT_SOURCE")" && pwd)" ;;
  esac
fi

[[ "$(uname -s)" == Linux ]] || fail 'this application supports Linux only.'
case "$(uname -m)" in
  x86_64|amd64) ;;
  *) fail 'this release is built for x86_64 Linux.' ;;
esac
[[ ${EUID:-$(id -u)} -ne 0 ]] || fail 'run this installer as your regular user; sudo is not needed.'
[[ -n "${HOME:-}" && "$HOME" == /* ]] || fail 'HOME must be set to an absolute path.'

for command_name in tar awk find install cp mv rm mkdir mktemp dirname grep sort tail chmod; do
  command -v "$command_name" >/dev/null 2>&1 || fail "required command not found: $command_name"
done

WORK_DIR="$(mktemp -d)"
BACKUP_DIR=""
INSTALL_COMPLETE=0
declare -a BACKUP_TARGETS=()
declare -a BACKUP_FILES=()
declare -a INSTALLED_TARGETS=()
BUNDLE_PATH=""
CHECKSUM_STATUS="not supplied for this local archive"

cleanup() {
  local status=$?
  trap - EXIT

  if (( INSTALL_COMPLETE == 0 )); then
    local target index
    for target in "${INSTALLED_TARGETS[@]}"; do
      rm -rf -- "$target" 2>/dev/null || true
    done
    for index in "${!BACKUP_TARGETS[@]}"; do
      if [[ -e "${BACKUP_FILES[$index]}" || -L "${BACKUP_FILES[$index]}" ]]; then
        mkdir -p -- "$(dirname -- "${BACKUP_TARGETS[$index]}")" || true
        mv -- "${BACKUP_FILES[$index]}" "${BACKUP_TARGETS[$index]}" 2>/dev/null || true
      fi
    done
  fi

  [[ -z "$BACKUP_DIR" ]] || rm -rf -- "$BACKUP_DIR"
  rm -rf -- "$WORK_DIR"
  exit "$status"
}
trap cleanup EXIT

if [[ -n "$REPOSITORY" ]]; then
  [[ "$REPOSITORY" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] \
    || fail 'repository must use the OWNER/REPOSITORY format.'
  command -v sha256sum >/dev/null 2>&1 || command -v shasum >/dev/null 2>&1 \
    || fail 'sha256sum or shasum is required to verify release downloads.'

  RELEASE_URL="https://github.com/${REPOSITORY}/releases/latest/download/${RELEASE_ASSET}"
  BUNDLE_PATH="$WORK_DIR/$RELEASE_ASSET"
  CHECKSUM_PATH="$WORK_DIR/${RELEASE_ASSET}.sha256"
  download_file "$RELEASE_URL" "$BUNDLE_PATH"
  download_file "${RELEASE_URL}.sha256" "$CHECKSUM_PATH"

  EXPECTED_CHECKSUM="$(awk 'NR == 1 { print $1; exit }' "$CHECKSUM_PATH")"
  [[ "$EXPECTED_CHECKSUM" =~ ^[[:xdigit:]]{64}$ ]] \
    || fail 'the release checksum file is missing or malformed.'
  ACTUAL_CHECKSUM="$(sha256_file "$BUNDLE_PATH")"
  [[ "${ACTUAL_CHECKSUM,,}" == "${EXPECTED_CHECKSUM,,}" ]] \
    || fail 'the release archive checksum does not match.'
  CHECKSUM_STATUS='verified against the GitHub release SHA-256 file'
elif [[ -n "$ARCHIVE_ARGUMENT" ]]; then
  BUNDLE_PATH="$ARCHIVE_ARGUMENT"
  [[ "$BUNDLE_PATH" == /* ]] || BUNDLE_PATH="$PWD/$BUNDLE_PATH"
else
  shopt -s nullglob
  LOCAL_CANDIDATES=("$SCRIPT_DIR/$LOCAL_BUNDLE_DIRECTORY"/dlc-unlocker-*-linux-x86_64.tar.gz)
  shopt -u nullglob
  ((${#LOCAL_CANDIDATES[@]} > 0)) \
    || fail "no local release archive found in $SCRIPT_DIR/$LOCAL_BUNDLE_DIRECTORY"
  BUNDLE_PATH="$(printf '%s\n' "${LOCAL_CANDIDATES[@]}" | sort -V | tail -n 1)"
fi

[[ -f "$BUNDLE_PATH" && -r "$BUNDLE_PATH" ]] || fail "release archive not found or unreadable: $BUNDLE_PATH"
[[ -s "$BUNDLE_PATH" ]] || fail 'release archive is empty.'

LOCAL_CHECKSUM_PATH="${BUNDLE_PATH}.sha256"
if [[ -z "$REPOSITORY" && -f "$LOCAL_CHECKSUM_PATH" ]]; then
  EXPECTED_CHECKSUM="$(awk 'NR == 1 { print $1; exit }' "$LOCAL_CHECKSUM_PATH")"
  [[ "$EXPECTED_CHECKSUM" =~ ^[[:xdigit:]]{64}$ ]] \
    || fail "local checksum file is malformed: $LOCAL_CHECKSUM_PATH"
  command -v sha256sum >/dev/null 2>&1 || command -v shasum >/dev/null 2>&1 \
    || fail 'sha256sum or shasum is required to verify this local archive.'
  ACTUAL_CHECKSUM="$(sha256_file "$BUNDLE_PATH")"
  [[ "${ACTUAL_CHECKSUM,,}" == "${EXPECTED_CHECKSUM,,}" ]] \
    || fail 'the local release archive checksum does not match.'
  CHECKSUM_STATUS='verified against the local SHA-256 file'
fi

ARCHIVE_LIST="$WORK_DIR/archive-files.txt"
tar -tzf "$BUNDLE_PATH" > "$ARCHIVE_LIST" \
  || fail 'the release archive is not a readable gzip-compressed tar file.'
while IFS= read -r member; do
  case "$member" in
    /*|../*|*/../*|*/..) fail 'release archive contains a path outside its root.' ;;
  esac
done < "$ARCHIVE_LIST"

tar -xzf "$BUNDLE_PATH" -C "$WORK_DIR" \
  || fail 'could not extract the release archive.'
PAYLOAD_DIR="$WORK_DIR"
BIN_SOURCE="$PAYLOAD_DIR/bin/dlc-unlocker"
RESOURCE_SOURCE="$PAYLOAD_DIR/lib/DLC Unlocker"
DESKTOP_SOURCE="$PAYLOAD_DIR/share/applications/dlc-unlocker.desktop"
ICON_SOURCE_DIR="$PAYLOAD_DIR/share/icons/hicolor"

[[ -x "$BIN_SOURCE" ]] || fail 'release archive does not contain the executable.'
[[ -d "$RESOURCE_SOURCE/SmokeAPI" ]] || fail 'release archive is missing SmokeAPI resources.'
[[ -d "$RESOURCE_SOURCE/creamlinux" ]] || fail 'release archive is missing CreamLinux resources.'
[[ -f "$DESKTOP_SOURCE" ]] || fail 'release archive is missing its desktop entry.'
[[ -f "$ICON_SOURCE_DIR/128x128/apps/dlc-unlocker.png" ]] \
  || fail 'release archive is missing its application icon.'

if command -v ldd >/dev/null 2>&1; then
  if ! LDD_OUTPUT="$(ldd "$BIN_SOURCE" 2>&1)"; then
    printf '%s\n' "$LDD_OUTPUT" >&2
    fail 'could not inspect the binary runtime dependencies.'
  fi
  MISSING_LIBRARIES="$(printf '%s\n' "$LDD_OUTPUT" | grep -E 'not found|version .* not found|Error loading shared library' || true)"
  if [[ -n "$MISSING_LIBRARIES" ]]; then
    if printf '%s\n' "$MISSING_LIBRARIES" | grep -qE 'GLIBC_2\.39.*not found'; then
      printf 'DLC Unlocker installer: this release requires GNU libc 2.39 or newer.\n' >&2
      printf '%s\n' "$MISSING_LIBRARIES" >&2
    else
      printf 'DLC Unlocker installer: required Linux runtime libraries are missing:\n%s\n' \
        "$MISSING_LIBRARIES" >&2
      printf 'Install the matching GTK 3 and WebKitGTK 4.1 runtime packages for your distribution, then retry.\n' >&2
    fi
    exit 1
  fi
else
  printf 'DLC Unlocker installer: warning: ldd is unavailable; runtime libraries could not be checked.\n' >&2
fi

if (( CHECK_ONLY == 1 )); then
  printf 'Release archive is valid: %s\n' "$BUNDLE_PATH"
  printf 'Checksum: %s\n' "$CHECKSUM_STATUS"
  printf 'Contains executable, SmokeAPI, CreamLinux, desktop entry, and icon.\n'
  exit 0
fi

LOCAL_PREFIX="$HOME/.local"
BIN_DIR="$LOCAL_PREFIX/bin"
LIB_DIR="$LOCAL_PREFIX/lib"
BIN_TARGET="$BIN_DIR/dlc-unlocker"
RESOURCE_TARGET="$LIB_DIR/DLC Unlocker"
DATA_HOME="${XDG_DATA_HOME:-$LOCAL_PREFIX/share}"
if [[ "$DATA_HOME" != /* ]]; then
  DATA_HOME="$LOCAL_PREFIX/share"
fi
APPLICATIONS_DIR="$DATA_HOME/applications"
DESKTOP_TARGET="$APPLICATIONS_DIR/dlc-unlocker.desktop"
ICON_THEME_DIR="$DATA_HOME/icons/hicolor"
DESKTOP_DIR=""
if command -v xdg-user-dir >/dev/null 2>&1; then
  DESKTOP_DIR="$(xdg-user-dir DESKTOP 2>/dev/null || true)"
fi
if [[ -z "$DESKTOP_DIR" && -d "$HOME/Desktop" ]]; then
  DESKTOP_DIR="$HOME/Desktop"
fi
DESKTOP_SHORTCUT=""
if [[ -n "$DESKTOP_DIR" && -d "$DESKTOP_DIR" ]]; then
  DESKTOP_SHORTCUT="$DESKTOP_DIR/DLC Unlocker.desktop"
fi

mkdir -p -- "$LOCAL_PREFIX"
BACKUP_DIR="$(mktemp -d "$LOCAL_PREFIX/.dlc-unlocker-backup.XXXXXX")"

backup_target() {
  local target="$1"
  if [[ -e "$target" || -L "$target" ]]; then
    local backup_file="$BACKUP_DIR/${#BACKUP_TARGETS[@]}"
    BACKUP_TARGETS+=("$target")
    BACKUP_FILES+=("$backup_file")
    mv -- "$target" "$backup_file"
  fi
}

install_targets() {
  local target source relative_target
  mkdir -p -- "$BIN_DIR" "$LIB_DIR" "$APPLICATIONS_DIR"

  backup_target "$BIN_TARGET"
  INSTALLED_TARGETS+=("$BIN_TARGET")
  install -m 755 -- "$BIN_SOURCE" "$BIN_TARGET"

  backup_target "$RESOURCE_TARGET"
  INSTALLED_TARGETS+=("$RESOURCE_TARGET")
  cp -a -- "$RESOURCE_SOURCE" "$LIB_DIR/"

  backup_target "$DESKTOP_TARGET"
  INSTALLED_TARGETS+=("$DESKTOP_TARGET")
  awk -v executable="$BIN_TARGET" '
    /^Exec=/ { printf "Exec=\"%s\"\n", executable; replaced=1; next }
    { print }
    END { if (!replaced) exit 2 }
  ' "$DESKTOP_SOURCE" > "$DESKTOP_TARGET" \
    || fail 'could not create the desktop entry.'
  chmod 644 -- "$DESKTOP_TARGET"

  if [[ -n "$DESKTOP_SHORTCUT" ]]; then
    backup_target "$DESKTOP_SHORTCUT"
    INSTALLED_TARGETS+=("$DESKTOP_SHORTCUT")
    install -m 755 -- "$DESKTOP_TARGET" "$DESKTOP_SHORTCUT"
    if command -v gio >/dev/null 2>&1; then
      gio set "$DESKTOP_SHORTCUT" metadata::trusted true >/dev/null 2>&1 || true
    fi
  fi

  while IFS= read -r -d '' source; do
    relative_target="${source#"$ICON_SOURCE_DIR"/}"
    target="$ICON_THEME_DIR/$relative_target"
    mkdir -p -- "$(dirname -- "$target")"
    backup_target "$target"
    INSTALLED_TARGETS+=("$target")
    install -m 644 -- "$source" "$target"
  done < <(find "$ICON_SOURCE_DIR" -type f -name "$APP_ID.png" -print0)
}

install_targets
if [[ -f "$ICON_THEME_DIR/index.theme" ]] && command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache --force --ignore-theme-index "$ICON_THEME_DIR" >/dev/null 2>&1 || true
fi

INSTALL_COMPLETE=1
printf 'Installed DLC Unlocker for this user.\n'
printf 'Run it with: %s\n' "$BIN_TARGET"
printf 'Desktop entry: %s\n' "$DESKTOP_TARGET"
if [[ -n "$DESKTOP_SHORTCUT" ]]; then
  printf 'Desktop shortcut: %s\n' "$DESKTOP_SHORTCUT"
fi
