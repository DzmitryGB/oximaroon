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

## Hosting it on a Debian machine

The pages are plain files, so any web server will do. These steps use Caddy, which gets and renews the
HTTPS certificate by itself.

1. **DNS.** At the registrar, point `oximaroon.org` and `www.oximaroon.org` at the machine's public address
   (A record, and AAAA if it has a public IPv6 address). A home connection with a changing address needs a
   dynamic DNS updater (many registrars have one).
2. **Reach the machine.** On the router, forward TCP ports 80 and 443 to it. If the provider shares one public
   address between customers (CGNAT), forwarding cannot work: use a tunnel, or host the files elsewhere.
3. **Install Caddy.** `sudo apt install caddy`, then copy `site/deploy/Caddyfile` to `/etc/caddy/Caddyfile` and run
   `sudo systemctl reload caddy`. If something else (for example a reverse proxy in front of other services)
   already uses ports 80 and 443, add the two blocks of that file to its configuration instead.
4. **A folder for the files.** `sudo mkdir -p /var/www/oximaroon && sudo chown "$USER" /var/www/oximaroon`.
5. **Publish.** From a checkout: `site/deploy.sh user@host` builds the site and copies it with rsync. Run it again
   after every release.

Keep the web server apart from anything private on the same machine: give it its own container or user, mount
nothing but the site folder, and let the firewall allow only ports 80 and 443 from outside.
