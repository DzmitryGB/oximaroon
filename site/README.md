# The website

`site/` builds the static website for oximaroon.org: a hand-written landing page (`index.html`, `style.css`,
`template.html`) plus the repository's own Markdown (the user guide, the agent guide, the known limitations
and the changelog) turned into pages with the same header and footer. There are no scripts and no outside
requests. Only the Python standard library is needed.

```
python3 site/build.py                  # writes site/public/
python3 site/tools/art.py              # redraws site/img/*.png with Oximaroon itself (needs target/release/oximaroon)
python3 -m http.server -d site/public  # look at it on http://localhost:8000
```

`site/build.py` reads the version from `Cargo.toml`, so the download links follow a release: build the packages,
publish the GitHub release, then rebuild and deploy. The three screenshots come from `docs/screenshots/`.

## Publishing

`site/deploy.sh user@host` builds the site and copies `site/public/` with rsync to `/var/www/oximaroon/` on the
host. How that folder is served is up to the host's web server; the site is plain files and needs nothing else.
