#!/usr/bin/env bash
# Build the website and copy it to the web server:  site/deploy.sh user@host
set -euo pipefail
host=${1:?usage: site/deploy.sh user@host}
cd "$(dirname "$0")/.."
python3 -I site/build.py
rsync -av --delete site/public/ "$host:/var/www/oximaroon/"
