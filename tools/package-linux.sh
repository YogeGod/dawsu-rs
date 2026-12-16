#!/usr/bin/env bash
set -euo pipefail

# Packages a Linux release archive (`dawsu-v<version>-linux-<arch>.tar.gz`) containing
# the `dawsu` executable, 512x512 desktop icon (`dawsu.png`), `.desktop` entry, and helper script.

usage() {
  cat <<'EOF'
Usage: tools/package-linux.sh [--version <semver>] [--arch <x64|arm64>] [--binary <path>] [--out-dir <path>]
EOF
}

VERSION=""
ARCH=""
BINARY=""
OUT_DIR=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version)
      VERSION="${2:?missing value for --version}"
      shift 2
      ;;
    --arch)
      ARCH="${2:?missing value for --arch}"
      shift 2
      ;;
    --binary)
      BINARY="${2:?missing value for --binary}"
      shift 2
      ;;
    --out-dir)
      OUT_DIR="${2:?missing value for --out-dir}"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

CARGO_VERSION="$(awk '
  /^\[workspace\.package\]/ { in_ws=1; next }
  /^\[/ { in_ws=0 }
  in_ws && /^version[[:space:]]*=/ {
    gsub(/^version[[:space:]]*=[[:space:]]*"/, "")
    gsub(/".*$/, "")
    print
    exit
  }
' "$REPO_ROOT/Cargo.toml")"

if [ -z "$CARGO_VERSION" ]; then
  echo "Could not read [workspace.package] version from $REPO_ROOT/Cargo.toml" >&2
  exit 1
fi

if [ -z "$VERSION" ]; then
  VERSION="$CARGO_VERSION"
else
  VERSION="${VERSION#v}"
  VERSION="${VERSION#V}"
  if [ "$VERSION" != "$CARGO_VERSION" ]; then
    echo "Version mismatch: --version $VERSION but Cargo.toml has $CARGO_VERSION" >&2
    exit 1
  fi
fi

if ! printf '%s' "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$'; then
  echo "Invalid release version string: '$VERSION'" >&2
  exit 1
fi

if [ -z "$ARCH" ]; then
  case "$(uname -m)" in
    x86_64|amd64) ARCH="x64" ;;
    aarch64|arm64) ARCH="arm64" ;;
    *)
      echo "Unsupported Linux architecture: $(uname -m)" >&2
      exit 1
      ;;
  esac
fi

if [ -z "$BINARY" ]; then
  BINARY="$REPO_ROOT/target/release/dawsu-native"
fi
if [ ! -f "$BINARY" ]; then
  echo "Built binary not found at $BINARY" >&2
  exit 1
fi
# A GUI Test Helper test build carries DAWSU_TEST_HELPER_MARKER. Never package one.
if LC_ALL=C grep -aqF DAWSU_TEST_HELPER_MARKER "$BINARY"; then
  echo "Refusing to package $BINARY: it is a test build (DAWSU_TEST_HELPER_MARKER found). Build the release without extra features." >&2
  exit 1
fi

ICON_PNG="$REPO_ROOT/apps/native/icons/icon.png"
if [ ! -f "$ICON_PNG" ]; then
  echo "App icon PNG not found at $ICON_PNG" >&2
  exit 1
fi

if [ -z "$OUT_DIR" ]; then
  OUT_DIR="$REPO_ROOT/dist/release"
fi
mkdir -p "$OUT_DIR"

PKG_STEM="dawsu-v${VERSION}-linux-${ARCH}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

STAGE_DIR="$WORK_DIR/$PKG_STEM"
mkdir -p "$STAGE_DIR"

cp "$BINARY" "$STAGE_DIR/dawsu"
chmod 755 "$STAGE_DIR/dawsu"

cp "$ICON_PNG" "$STAGE_DIR/dawsu.png"
chmod 644 "$STAGE_DIR/dawsu.png"

cat > "$STAGE_DIR/dawsu.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=dawsu!
GenericName=osu! Hitsound Editor
Comment=Hitsound editor and beatmap audio workstation for osu!
Exec=dawsu %f
Icon=dawsu
Terminal=false
Categories=AudioVideo;Audio;Music;
StartupNotify=true
StartupWMClass=dawsu!
EOF

cat > "$STAGE_DIR/install-desktop.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

# Installs the `dawsu!` binary, icon, and FreeDesktop `.desktop` launcher into `$XDG_DATA_HOME` / `~/.local`.

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN_DIR="${HOME}/.local/bin"
ICON_DIR="${DATA_HOME}/icons/hicolor/512x512/apps"
APP_DIR="${DATA_HOME}/applications"

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR"
cp "$HERE/dawsu" "$BIN_DIR/dawsu"
chmod 755 "$BIN_DIR/dawsu"
cp "$HERE/dawsu.png" "$ICON_DIR/dawsu.png"
escaped_bin="${BIN_DIR//\\/\\\\}"
escaped_bin="${escaped_bin//\"/\\\"}"
{
  while IFS= read -r line; do
    case "$line" in
      Exec=*)
        printf 'Exec="%s/dawsu" %%f\n' "$escaped_bin"
        ;;
      *)
        printf '%s\n' "$line"
        ;;
    esac
  done < "$HERE/dawsu.desktop"
} > "$APP_DIR/dawsu.desktop"
chmod 644 "$APP_DIR/dawsu.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

echo "Installed dawsu! to $BIN_DIR/dawsu and launcher to $APP_DIR/dawsu.desktop"
EOF
chmod 755 "$STAGE_DIR/install-desktop.sh"

for doc in LICENSE README.md PRIVACY.md THIRD-PARTY-NOTICES.md; do
  if [ ! -f "$REPO_ROOT/$doc" ]; then
    echo "Missing required release file: $doc" >&2
    exit 1
  fi
  cp "$REPO_ROOT/$doc" "$STAGE_DIR/$doc"
done

ARCHIVE_PATH="$OUT_DIR/${PKG_STEM}.tar.gz"
rm -f "$ARCHIVE_PATH"
tar -C "$WORK_DIR" --sort=name -czf "$ARCHIVE_PATH" "$PKG_STEM"

echo "Built Linux release archive: $ARCHIVE_PATH"
