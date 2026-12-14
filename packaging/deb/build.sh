#!/usr/bin/env bash
# Build the Debian package: target/deb/oximaroon_<version>_amd64.deb
#
#   packaging/deb/build.sh                          build the app, then the package
#   VERSION=0.1.0-1 packaging/deb/build.sh          a release version (default: 0.1.0~git<date>.<commit>-1)
#   MAINTAINER="Name <mail>" packaging/deb/build.sh the Maintainer field (default: a placeholder)
#   NO_BUILD=1 packaging/deb/build.sh               package the existing target/release binary
#
# The package depends on the system's Qt 6 (6.5 or newer: the app uses QtCore's Settings), so build
# it on the oldest system you mean to support: Debian 13 "trixie" has Qt 6.8. dpkg-shlibdeps works out
# the library dependencies from the binary; the QML modules and the Qt platform plugin are loaded at
# run time, so they are listed by hand below.
set -euo pipefail
cd "$(dirname "$0")/../.."
src=packaging/deb

version=${VERSION:-0.1.0~git$(date -u +%Y%m%d).$(git rev-parse --short HEAD 2>/dev/null || echo local)-1}
maintainer=${MAINTAINER:-Oximaroon maintainers <maintainer@example.invalid>}
arch=$(dpkg --print-architecture)
out=target/deb
mkdir -p "$out"

[ -n "${NO_BUILD:-}" ] || cargo build --release -p oxi-app
bin=target/release/oximaroon
[ -x "$bin" ] || { echo "no $bin; build first" >&2; exit 2; }

root=$(mktemp -d)           # on a filesystem that keeps modes (the work tree may not)
trap 'rm -rf "$root"' EXIT
pkg=$root/pkg

install -d -m 755 "$pkg/DEBIAN" "$pkg/usr/bin" "$pkg/usr/share/applications" \
  "$pkg/usr/share/icons/hicolor/scalable/apps" "$pkg/usr/share/mime/packages" \
  "$pkg/usr/share/doc/oximaroon"
install -m 755 "$bin" "$pkg/usr/bin/oximaroon"
strip --strip-unneeded "$pkg/usr/bin/oximaroon"
install -m 644 $src/oximaroon.desktop "$pkg/usr/share/applications/oximaroon.desktop"
install -m 644 assets/logo/xi.svg "$pkg/usr/share/icons/hicolor/scalable/apps/oximaroon.svg"
install -m 644 $src/oximaroon.xml "$pkg/usr/share/mime/packages/oximaroon.xml"
install -m 644 $src/copyright "$pkg/usr/share/doc/oximaroon/copyright"
install -m 644 LICENSE-MIT LICENSE-APACHE "$pkg/usr/share/doc/oximaroon/"
install -m 644 README.md "$pkg/usr/share/doc/oximaroon/README.md"
install -m 644 docs/user-guide.md docs/known-limitations.md "$pkg/usr/share/doc/oximaroon/"

# The changelog Debian policy asks for.
{
  echo "oximaroon ($version) unstable; urgency=low"
  echo
  echo "  * Build of commit $(git rev-parse --short HEAD 2>/dev/null || echo unknown)."
  echo
  echo " -- $maintainer  $(date -R)"
} | gzip -9n > "$pkg/usr/share/doc/oximaroon/changelog.Debian.gz"
chmod 644 "$pkg/usr/share/doc/oximaroon/changelog.Debian.gz"

# The Rust crates compiled into the binary, with versions and licences.
{
  echo "Rust crates compiled into /usr/bin/oximaroon (name version, licence):"
  echo
  cargo tree -p oxi-app --edges normal --prefix none --format '{p}|{l}' --locked \
    | grep -v "(/" | sed 's/ (\*)//; s/|/ , /' | sort -u
} > "$pkg/usr/share/doc/oximaroon/THIRD-PARTY.txt"
chmod 644 "$pkg/usr/share/doc/oximaroon/THIRD-PARTY.txt"

# Library dependencies from the binary itself.
mkdir -p "$root/work/debian"
printf 'Source: oximaroon\n\nPackage: oximaroon\nArchitecture: any\n' > "$root/work/debian/control"
shlibs=$(cd "$root/work" && dpkg-shlibdeps -O -e"$pkg/usr/bin/oximaroon" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
[ -n "$shlibs" ] || { echo "dpkg-shlibdeps found nothing" >&2; exit 1; }

qml="qml6-module-qtcore (>= 6.5), qml6-module-qtquick (>= 6.5), qml6-module-qtquick-controls (>= 6.5), qml6-module-qtquick-dialogs (>= 6.5), qml6-module-qtquick-layouts (>= 6.5), qml6-module-qtquick-shapes (>= 6.5), qml6-module-qtquick-templates (>= 6.5), qml6-module-qtquick-window (>= 6.5), qml6-module-qtqml-workerscript (>= 6.5)"
size=$(du -sk --exclude=DEBIAN "$pkg" | cut -f1)
cat > "$pkg/DEBIAN/control" <<CTL
Package: oximaroon
Version: $version
Architecture: $arch
Maintainer: $maintainer
Installed-Size: $size
Depends: $shlibs, qt6-qpa-plugins, libxcb-cursor0, $qml
Recommends: fonts-dejavu-core | fonts-liberation2 | fonts-noto-core
Section: graphics
Priority: optional
Homepage: https://github.com/DzmitryGB/oximaroon
Description: Fast 2D vector editor
 Oximaroon draws shapes, Bezier paths and text, with fills, gradients,
 transparency, groups, layers and boolean operations. It imports SVG and PDF
 and exports SVG, PNG and PDF, and renders on the CPU, so it needs no GPU.
 .
 Documents are saved as readable JSON (.oxm files), and unsaved work is
 recovered after a crash.
CTL

deb=$out/oximaroon_${version}_${arch}.deb
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$deb" >/dev/null
echo "$deb"
dpkg-deb --info "$deb" | sed -n 's/^ \(Package\|Version\|Architecture\|Installed-Size\|Depends\):/\1:/p' | cut -c1-200
ls -la "$deb" | awk '{printf "size: %.1f MB\n", $5/1e6}'
