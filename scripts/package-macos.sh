#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

export MACOSX_DEPLOYMENT_TARGET=13.0

cargo build -p aether-app --release

bundle_root="$ROOT/target/package/Aether.app"
contents="$bundle_root/Contents"
macos="$contents/MacOS"
resources="$contents/Resources"

rm -rf "$bundle_root"
mkdir -p "$macos" "$resources"

cp "$ROOT/target/release/aether-app" "$macos/aether-app"
cp "$ROOT/packaging/macos/Info.plist" "$contents/Info.plist"
cp "$ROOT/packaging/macos/Aether.icns" "$resources/Aether.icns"
cp "$ROOT/LICENSE" "$resources/LICENSE"
cp "$ROOT/THIRD_PARTY_NOTICES.md" "$resources/THIRD_PARTY_NOTICES.md"

if ! otool -l "$macos/aether-app" | grep -Eq '13\.0'; then
  echo "binary does not advertise macOS 13.0 minimum" >&2
  exit 1
fi

codesign --force --deep --sign - "$bundle_root"

printf '%s\n' "$bundle_root"
