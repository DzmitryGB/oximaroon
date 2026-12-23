#!/usr/bin/env bash
# Build the release tarball: target/tarball/oximaroon-<version>-linux-<arch>.tar.xz
#
#   packaging/tarball/build.sh                  build the app, then the tarball
#   VERSION=0.2.0 packaging/tarball/build.sh    the version in the name (default: 0.2.0~git<date>.<commit>)
#   NO_BUILD=1 packaging/tarball/build.sh       package the existing target/release binary
#
# The binary links the system's Qt 6 (6.5 or newer) dynamically, so the tarball runs only where that
# is installed; scripts/oximaroon.sh says so plainly when it is not. Debian and Ubuntu users should
# prefer the .deb, which pulls Qt in.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=${VERSION:-0.2.0~git$(date -u +%Y%m%d).$(git rev-parse --short HEAD 2>/dev/null || echo local)}
arch=$(uname -m)
name=oximaroon-$version-linux-$arch
out=target/tarball
mkdir -p "$out"

[ -n "${NO_BUILD:-}" ] || cargo build --release -p oxi-app
bin=target/release/oximaroon
[ -x "$bin" ] || { echo "no $bin; build first" >&2; exit 2; }

root=$(mktemp -d)           # on a filesystem that keeps modes (the work tree may not)
trap 'rm -rf "$root"' EXIT
pkg=$root/$name
install -d -m 755 "$pkg/bin" "$pkg/scripts" "$pkg/docs"
install -m 755 "$bin" "$pkg/bin/oximaroon"
strip --strip-unneeded "$pkg/bin/oximaroon"
install -m 755 scripts/oximaroon.sh "$pkg/scripts/oximaroon.sh"
ln -s scripts/oximaroon.sh "$pkg/oximaroon"
install -m 644 README.md LICENSE-MIT LICENSE-APACHE "$pkg/"
install -m 644 docs/user-guide.md docs/known-limitations.md "$pkg/docs/"
install -m 644 assets/logo/xi.svg "$pkg/oximaroon.svg"
scripts/third-party.py > "$pkg/THIRD-PARTY.txt"
chmod 644 "$pkg/THIRD-PARTY.txt"
scripts/font-licences.sh "$pkg/font-licences"
cat > "$pkg/INSTALL.txt" <<TXT
Oximaroon $version

Run ./oximaroon (it starts bin/oximaroon through scripts/oximaroon.sh).
Needs Qt 6.5 or newer: on Debian 13 or Ubuntu 25.04+,
  sudo apt install qt6-qpa-plugins qml6-module-qtquick-controls qml6-module-qtquick-dialogs \\
    qml6-module-qtquick-layouts qml6-module-qtquick-shapes qml6-module-qtquick-templates \\
    qml6-module-qtquick-window qml6-module-qtqml-workerscript libxcb-cursor0
or install the .deb from the same release page, which pulls these in.
Guide: docs/user-guide.md. Licences: LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY.txt, font-licences/.
TXT

tar -C "$root" --owner=0 --group=0 -cJf "$out/$name.tar.xz" "$name"
echo "$out/$name.tar.xz"
ls -la "$out/$name.tar.xz" | awk '{printf "size: %.1f MB\n", $5/1e6}'
