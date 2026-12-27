#!/usr/bin/env bash
# Redraw the pictures used by the documentation and the website.
#
#   scripts/screenshots.sh           the app screenshots (docs/screenshots) and the site's drawings
#   scripts/screenshots.sh app       only the app screenshots
#   scripts/screenshots.sh art       only the drawings made for the site
#
# The app screenshots come from the `docshots` scenario (see scripts/scenarios.sh): the app runs without a
# window, draws a small document, opens the context menu and the colour wheel and saves what it shows.
# They show the window's contents only, without the desktop's title bar. `ai-agent.png` is not made here.
# Needs the release build: cargo build --release -p oxi-app. Run the site build afterwards (site/build.py).
set -euo pipefail
cd "$(dirname "$0")/.."
what=${1:-all}
case "$what" in all|app|art) ;; *) echo "usage: $0 [all|app|art]" >&2; exit 2 ;; esac

if [ "$what" != art ]; then
  rm -f target/sc-docshots-*.png          # so an old picture is never mistaken for a new one
  scripts/scenarios.sh docshots
  for f in menu wheel; do
    [ -s "target/sc-docshots-$f.png" ] || { echo "no picture was made: rebuild the app first (cargo build --release -p oxi-app)" >&2; exit 1; }
  done
  cp target/sc-docshots-menu.png docs/screenshots/context-menu.png
  cp target/sc-docshots-wheel.png docs/screenshots/colour-wheel.png
  echo "docs/screenshots: context-menu.png, colour-wheel.png"
fi
if [ "$what" != app ]; then
  python3 -I site/tools/art.py
  echo "site/img: redrawn"
fi
