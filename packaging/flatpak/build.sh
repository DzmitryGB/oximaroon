#!/usr/bin/env bash
# Build the Flatpak from the working tree.
#   packaging/flatpak/build.sh              builds (in ~/.cache/oximaroon-flatpak) and writes target/flatpak/oximaroon.flatpak
#   INSTALL=1 packaging/flatpak/build.sh    also installs it for this user: flatpak run io.github.DzmitryGB.oximaroon
#   LAUNCHER_NAME="Oximaroon (Flatpak)" INSTALL=1 packaging/flatpak/build.sh
#                                           gives the launcher another name, to tell it from a native install
#                                           (for your own testing; the published bundle keeps the plain name)
# Needs flatpak and flatpak-builder, and these from Flathub (the first run offers to fetch them):
#   org.kde.Platform//6.11  org.kde.Sdk//6.11  org.freedesktop.Sdk.Extension.rust-stable//25.08
set -euo pipefail
cd "$(dirname "$0")"
id=io.github.DzmitryGB.oximaroon
out=../../target/flatpak
# flatpak-builder needs hardlinks and a real Linux filesystem, so its working area (build tree, repo,
# state) lives under the cache directory, not under target/ (which can be on NTFS). Only the finished
# bundle is written to target/flatpak.
work="${FLATPAK_WORK:-${XDG_CACHE_HOME:-$HOME/.cache}/oximaroon-flatpak}"
mkdir -p "$work" "$out"
python3 cargo-sources.py ../../Cargo.lock > cargo-sources.json
manifest="$id.yml"
if [ -n "${LAUNCHER_NAME:-}" ]; then
  # A copy of the manifest with one more build step, which renames the launcher.
  manifest=".$id.named.yml"
  trap 'rm -f "$manifest"' EXIT
  LAUNCHER_NAME=$LAUNCHER_NAME python3 - "$id.yml" "$manifest" "$id" <<'PY'
import os, sys
src, dst, app = sys.argv[1:4]
name = os.environ["LAUNCHER_NAME"].replace("/", "\\/").replace("&", "\\&")
out = []
for line in open(src):
    out.append(line)
    if "/app/share/applications/" in line and line.lstrip().startswith("- install"):
        out.append(f"      - sed -i 's/^Name=.*/Name={name}/' /app/share/applications/{app}.desktop\n")
open(dst, "w").write("".join(out))
PY
fi
flatpak-builder --force-clean --user --install-deps-from=flathub \
  --repo="$work/repo" --state-dir="$work/state" ${INSTALL:+--install} "$work/build" "$manifest"
flatpak build-bundle "$work/repo" "$out/oximaroon.flatpak" "$id"
echo "built $out/oximaroon.flatpak"
