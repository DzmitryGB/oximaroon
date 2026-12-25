#!/usr/bin/env bash
# Build the website and copy it to the web server:  site/deploy.sh user@host
# Uses rsync when it is installed, else tar over ssh (which replaces the folder's contents).
set -euo pipefail
host=${1:?usage: site/deploy.sh user@host}
cd "$(dirname "$0")/.."
python3 -I site/build.py
if command -v rsync >/dev/null; then
  rsync -av --delete site/public/ "$host:/var/www/oximaroon/"
else
  tar -C site/public -cf - . | ssh "$host" 'find /var/www/oximaroon -mindepth 1 -delete && tar -C /var/www/oximaroon -xf -'
fi
