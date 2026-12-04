#!/usr/bin/env bash
#
# Copy this module into a fcitx5-android source tree.
#
# Usage:
#   scripts/bootstrap.sh /path/to/fcitx5-android
#
set -euo pipefail

if [ "$#" -ne 1 ]; then
    echo "usage: $0 /path/to/fcitx5-android" >&2
    exit 1
fi

TARGET="$(cd "$1" && pwd)"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$TARGET/plugin/goviet"

if [ ! -f "$TARGET/settings.gradle.kts" ] || [ ! -d "$TARGET/lib/fcitx5" ]; then
    echo "error: '$TARGET' does not look like a fcitx5-android checkout" >&2
    echo "       (expected settings.gradle.kts and lib/fcitx5)" >&2
    exit 1
fi

echo "source : $ROOT"
echo "target : $DEST"

mkdir -p "$DEST"

for entry in build.gradle.kts proguard-rules.pro src engine README.md LICENSE docs scripts; do
    [ -e "$ROOT/$entry" ] || continue
    rm -rf "$DEST/$entry"
    if [ "$entry" = "engine" ]; then
        # engine/target can be hundreds of megabytes; never copy it.
        tar -C "$ROOT" --exclude='engine/target' -cf - "$entry" |
            tar -C "$DEST" -xf -
    else
        cp -a "$ROOT/$entry" "$DEST/"
    fi
done

if ! grep -qE '^[[:space:]]*include\(":plugin:goviet"\)' "$TARGET/settings.gradle.kts"; then
    printf '\ninclude(":plugin:goviet")\n' >> "$TARGET/settings.gradle.kts"
    echo "added :plugin:goviet to settings.gradle.kts"
else
    echo ":plugin:goviet is already present in settings.gradle.kts"
fi

cat <<'EOF'

Next steps:

  1. Install the Rust Android targets (once):
       rustup target add aarch64-linux-android armv7-linux-androideabi \
                         i686-linux-android x86_64-linux-android

  2. Build the plugin:
       ./gradlew :plugin:goviet:assembleDebug

  3. Install plugin/goviet/build/outputs/apk/debug/*.apk, then enable
     GoViet in Fcitx5 for Android.
EOF
