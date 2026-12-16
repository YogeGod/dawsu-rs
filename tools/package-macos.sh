#!/usr/bin/env bash
set -euo pipefail

# Packages a macOS `.app` bundle (`dawsu!.app`) and compressed `.tar.gz` archive.
# Builds `AppIcon.icns` from `apps/native/icons/icon.png` via `sips` + `iconutil`.

usage() {
  cat <<'EOF'
Usage: tools/package-macos.sh [--version <semver>] [--arch <arm64|x64>] [--binary <path>] [--out-dir <path>]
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
    arm64|aarch64) ARCH="arm64" ;;
    x86_64|amd64) ARCH="x64" ;;
    *)
      echo "Unsupported macOS architecture: $(uname -m)" >&2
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

BUNDLE_NAME="dawsu!.app"
PKG_STEM="dawsu-v${VERSION}-macos-${ARCH}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

STAGE_DIR="$WORK_DIR/$PKG_STEM"
APP_DIR="$STAGE_DIR/$BUNDLE_NAME"
ICONSET_DIR="$WORK_DIR/AppIcon.iconset"

mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$ICONSET_DIR"

cp "$BINARY" "$APP_DIR/Contents/MacOS/dawsu"
chmod 755 "$APP_DIR/Contents/MacOS/dawsu"

SHORT_VERSION="${VERSION%%-*}"
SHORT_VERSION="${SHORT_VERSION%%+*}"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>dawsu!</string>
  <key>CFBundleDisplayName</key>
  <string>dawsu!</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.yogegod.dawsu</string>
  <key>CFBundleExecutable</key>
  <string>dawsu</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleShortVersionString</key>
  <string>${SHORT_VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>osu! beatmap</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>osu</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key>
      <string>osu! beatmap archive</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>osz</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
EOF

make_icon_png() {
  local px="$1"
  local name="$2"
  sips -z "$px" "$px" "$ICON_PNG" --out "$ICONSET_DIR/$name" >/dev/null
}

make_icon_png 16 icon_16x16.png
make_icon_png 32 icon_16x16@2x.png
make_icon_png 32 icon_32x32.png
make_icon_png 64 icon_32x32@2x.png
make_icon_png 128 icon_128x128.png
make_icon_png 256 icon_128x128@2x.png
make_icon_png 256 icon_256x256.png
make_icon_png 512 icon_256x256@2x.png
make_icon_png 512 icon_512x512.png
make_icon_png 1024 icon_512x512@2x.png

iconutil -c icns "$ICONSET_DIR" -o "$APP_DIR/Contents/Resources/AppIcon.icns"
if [ ! -s "$APP_DIR/Contents/Resources/AppIcon.icns" ]; then
  echo "iconutil failed to produce AppIcon.icns" >&2
  exit 1
fi

for doc in LICENSE README.md PRIVACY.md THIRD-PARTY-NOTICES.md; do
  if [ ! -f "$REPO_ROOT/$doc" ]; then
    echo "Missing required release file: $doc" >&2
    exit 1
  fi
  cp "$REPO_ROOT/$doc" "$STAGE_DIR/$doc"
done

if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP_DIR"
fi

ARCHIVE_PATH="$OUT_DIR/${PKG_STEM}.tar.gz"
rm -f "$ARCHIVE_PATH"
COPYFILE_DISABLE=1 tar -C "$WORK_DIR" -czf "$ARCHIVE_PATH" "$PKG_STEM"

echo "Built macOS release archive: $ARCHIVE_PATH"
