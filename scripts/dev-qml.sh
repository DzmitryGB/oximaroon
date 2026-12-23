#!/usr/bin/env bash
# Run the app (or any command) with its QML read from crates/oxi-app/qml on disk, so editing a .qml
# file needs no rebuild: save, then start again (or run a scenario again). Rust changes still need
# `cargo build --release -p oxi-app`, and so does a new .qml file (add it to build.rs as well).
#
#   scripts/dev-qml.sh                          start the app
#   scripts/dev-qml.sh scripts/scenarios.sh radial     run a scenario against the QML on disk
#
# The program is the release build from target/release, built once with this feature (it only reads
# OXIMAROON_QML_DIR; without that variable it uses the QML built into it, as always).
set -euo pipefail
cd "$(dirname "$0")/.."
here=$PWD
root=$here/target/qml-dev
mod=$root/com/oximaroon/app
mkdir -p "$mod"
ln -sfn "$here/crates/oxi-app/qml" "$mod/qml"
# The module's file list, as the build writes it (without the "prefer" line that points at the
# built-in copy), so the types come from the files on disk.
{
  echo "module com.oximaroon.app"
  echo "optional plugin com_oximaroon_app"      # the program's own types (Backend and the like)
  echo "classname com_oximaroon_app_plugin"
  for f in crates/oxi-app/qml/*.qml; do
    n=$(basename "$f" .qml)
    [ "$n" = main ] && continue
    if [ "$n" = Theme ]; then echo "singleton Theme 1.0 qml/Theme.qml"; else echo "$n 1.0 qml/$n.qml"; fi
  done
} > "$mod/qmldir"
export QML_IMPORT_PATH=$root OXIMAROON_QML_DIR=$mod/qml
if [ $# -eq 0 ]; then set -- scripts/oximaroon.sh; fi
exec "$@"
