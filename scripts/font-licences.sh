#!/usr/bin/env bash
# Put the licences of the fonts built into the app (crates/oxi-text/fonts) into a folder, for the
# packages: the OFL and the Apache licence both ask to travel with the fonts.
#
#   scripts/font-licences.sh DIR
set -euo pipefail
dest=${1:?usage: font-licences.sh DIR}
here=$(dirname "$0")/..
fonts=$here/crates/oxi-text/fonts
install -d -m 755 "$dest"
for d in "$fonts"/*/; do
    name=$(basename "$d")
    found=
    for f in "$d"copyright "$d"OFL.txt; do
        [ -f "$f" ] || continue
        install -m 644 "$f" "$dest/$name.txt"
        found=1
    done
    [ -n "$found" ] || { echo "no licence file for the $name fonts" >&2; exit 1; }
done
# Roboto's notice points at the Apache licence rather than quoting it.
install -m 644 "$here/LICENSE-APACHE" "$dest/Apache-2.0.txt"
