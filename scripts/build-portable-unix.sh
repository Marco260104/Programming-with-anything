#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p dist
staging="$(mktemp -d)"
trap 'rm -rf -- "$staging"' EXIT

case "$(uname -s)" in
  Darwin)
    export MACOSX_DEPLOYMENT_TARGET=13.0
    version="$(cargo metadata --no-deps --locked --format-version 1 |
      python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')"
    app="$staging/Programming with anything.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$staging/AppIcon.iconset"
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
      rustup target add "$target"
      cargo build --release --locked --target "$target" --target-dir target
    done
    lipo -create target/{aarch64,x86_64}-apple-darwin/release/programming-with-anything \
      -output "$app/Contents/MacOS/programming-with-anything"
    architectures=" $(lipo -archs "$app/Contents/MacOS/programming-with-anything") "
    if [[ "$architectures" != *" arm64 "* || "$architectures" != *" x86_64 "* ]]; then
      printf 'The macOS bundle does not contain both architectures.\n' >&2
      exit 1
    fi
    for size in 16 32 128 256 512; do
      sips -z "$size" "$size" assets/icon.png --out "$staging/AppIcon.iconset/icon_${size}x${size}.png" >/dev/null
      double=$((size * 2))
      sips -z "$double" "$double" assets/icon.png --out "$staging/AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns -o "$app/Contents/Resources/AppIcon.icns" "$staging/AppIcon.iconset"
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Programming with anything</string>
  <key>CFBundleDisplayName</key><string>Programming with anything</string>
  <key>CFBundleIdentifier</key><string>io.github.marco260104.programming-with-anything</string>
  <key>CFBundleExecutable</key><string>programming-with-anything</string>
  <key>CFBundleIconFile</key><string>AppIcon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
    cp LICENSE NOTICE THIRD-PARTY-NOTICES.txt docs/licenses/REA-MIT.txt "$app/Contents/Resources"
    plutil -lint "$app/Contents/Info.plist"
    # Ad hoc signing keeps the universal binary runnable on Apple silicon.
    # Public distribution still needs Developer ID and Apple notarization.
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    ditto -c -k --keepParent "$app" dist/Programming-with-anything-Portable-macOS-universal.zip
    ;;
  Linux)
    case "$(uname -m)" in
      x86_64) arch=x64 ;;
      aarch64) arch=arm64 ;;
      *) printf 'Unsupported Linux architecture: %s\n' "$(uname -m)" >&2; exit 1 ;;
    esac
    name="Programming-with-anything-Portable-Linux-$arch"
    install -d "$staging/$name"
    cargo build --release --locked --target-dir target
    install -m 755 target/release/programming-with-anything "$staging/$name/"
    install -m 755 target/release/programming-with-anything "dist/programming-with-anything-linux-$arch"
    cp LICENSE NOTICE THIRD-PARTY-NOTICES.txt docs/licenses/REA-MIT.txt "$staging/$name/"
    tar -C "$staging" -czf "dist/$name.tar.gz" "$name"
    tar -tzf "dist/$name.tar.gz"
    ;;
  *) printf 'This packaging script requires macOS or Linux.\n' >&2; exit 1 ;;
esac
