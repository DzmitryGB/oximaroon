#!/usr/bin/env bash
# Build the Flatpak from the working tree.
#   packaging/flatpak/build.sh              builds into target/flatpak and writes target/flatpak/oximaroon.flatpak
#   INSTALL=1 packaging/flatpak/build.sh    also installs it for this user: flatpak run io.github.DzmitryGB.oximaroon
# Needs flatpak and flatpak-builder, and these from Flathub (the first run offers to fetch them):
#   org.kde.Platform//6.11  org.kde.Sdk//6.11  org.freedesktop.Sdk.Extension.rust-stable//25.08
set -euo pipefail
cd "$(dirname "$0")"
id=io.github.DzmitryGB.oximaroon
out=../../target/flatpak
python3 cargo-sources.py ../../Cargo.lock > cargo-sources.json
flatpak-builder --force-clean --user --install-deps-from=flathub \
  --repo="$out/repo" --state-dir="$out/state" ${INSTALL:+--install} "$out/build" "$id.yml"
flatpak build-bundle "$out/repo" "$out/oximaroon.flatpak" "$id"
echo "built $out/oximaroon.flatpak"
