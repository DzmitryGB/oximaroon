# Packaging

## Debian package

```
packaging/deb/build.sh                         # builds the app, then target/deb/oximaroon_<version>_amd64.deb
sudo apt install ./target/deb/oximaroon_*.deb  # apt pulls in Qt 6 and the QML modules
```

Options: `VERSION=0.3.0-1` for a release version, `MAINTAINER="Name <address>"` for the Maintainer
field (the default is the project owner), `NO_BUILD=1` to package the existing release binary.

The package installs the stripped binary, the desktop entry, the icon, a MIME type for `.oxm`
documents, the licences, a list of the Rust crates compiled in (`THIRD-PARTY.txt`) and a
changelog. Library dependencies come from `dpkg-shlibdeps`; the QML modules and Qt's platform
plugin are loaded at run time, so the script lists them by hand (the list follows the imports in
`crates/oxi-app/qml`). Qt must be 6.5 or newer; building on Debian 13 makes the library
dependencies `>= 6.8`, so the package suits Debian 13 and Ubuntu 25.04 or later (Ubuntu 24.04 LTS
ships Qt 6.4).

`oximaroon file.oxm` opens a document, which is how the file manager opens `.oxm` files. On a
Wayland session that also has an X display the app asks Qt for X11 unless `QT_QPA_PLATFORM` is
set, so that the desktop's own title bar is used. Native Wayland works too (`QT_QPA_PLATFORM=wayland`): it
once stalled the window because of the splash window, so the app starts without the splash there.

## Tarball

```
packaging/tarball/build.sh                     # target/tarball/oximaroon-<version>-linux-x86_64.tar.xz
```

Options: `VERSION=0.3.0` for the version in the name, `NO_BUILD=1` to package the existing release binary.

The tarball holds the stripped binary in `bin/`, the launcher (`./oximaroon`, which checks that the Qt it
would load is 6.5 or newer and starts the app on X11 unless `QT_QPA_PLATFORM` is set), the user guide, the
licences and `THIRD-PARTY.txt`. It links the system's Qt dynamically, so it only runs where Qt 6.5 or newer
and the QML modules are installed (`INSTALL.txt` lists the Debian packages); Debian and Ubuntu users should
prefer the `.deb`, which pulls them in.

## Flatpak

*Status: builds and starts on the KDE 6.11 runtime (Qt 6.11.3), in the sandbox with a software renderer. Not yet checked: Open and Save through the file chooser portal, the clipboard, a clean machine, and Flathub's linter. flatpak-builder needs a real Linux filesystem, so `build.sh` works in `~/.cache/oximaroon-flatpak` (override with `FLATPAK_WORK`) and writes only the bundle to `target/flatpak/`.*

```
sudo apt install flatpak flatpak-builder       # once; then add the Flathub remote:
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
packaging/flatpak/build.sh                     # builds target/flatpak/oximaroon.flatpak
INSTALL=1 packaging/flatpak/build.sh           # the same, and installs it for this user
flatpak run io.github.DzmitryGB.oximaroon
```

The first build fetches `org.kde.Platform` and `org.kde.Sdk` 6.11 (Qt comes with the runtime, so
nothing is bundled) and `org.freedesktop.Sdk.Extension.rust-stable` 25.08, about 2 GB, and then
downloads the 387 crates. The build itself runs offline: `cargo-sources.py` turns `Cargo.lock` into
`cargo-sources.json` (not kept in git), which lists every crate with its checksum.

- **App id:** `io.github.DzmitryGB.oximaroon`, the form Flathub accepts for a GitHub project. A
  `com.oximaroon` id would need the domain first.
- **Permissions:** the X11 socket (the app draws through X11 even on Wayland sessions, see above),
  shared IPC and GPU access for the window, `QT_QPA_PLATFORM=xcb` and no session manager (otherwise Qt
  tries Wayland first and prints "Failed to create wl_display"). Read and write access to the
  Downloads, Documents, Pictures and Desktop folders, because a file dragged in from a file manager
  arrives as a plain path that the sandbox must be able to see. Anywhere else, Open and Save go through
  the file chooser portal, which gives the app only the files that were picked.
- **For Flathub itself:** the metainfo needs screenshots and a real release entry (the date in it
  is a placeholder), and the manifest source should become a git tag instead of `type: dir`.

## Making it available through apt

What is needed, in order:

1. **A contact for the Maintainer field.** An address people can write to. The build script puts the
   project owner there by default (`MAINTAINER` overrides it); a project address would be better if the
   package is ever published widely.
2. **A signing key.** Create a GPG key just for the repository, keep the private half secret (an
   Actions secret, never in git), and publish the public half as a keyring file.
3. **Somewhere to serve static files over HTTPS.** GitHub Pages on this repository works and is
   free; the `.deb` files can also be attached to GitHub Releases.
4. **The repository index.** The simplest layout is a flat repository: one directory holding the
   `.deb` files plus `Packages.gz`, `Release`, `InRelease` and `Release.gpg`, made with
   `apt-ftparchive packages . | gzip > Packages.gz`, `apt-ftparchive release . > Release` and
   `gpg --clearsign`/`--detach-sign`. `reprepro` or `aptly` give a proper `dists/` tree if several
   suites or old versions are needed.
5. **A release job.** On a version tag, in a `debian:trixie` container (so the binary links against
   Debian's own Qt, which is what the package's dependencies say; the CI app job uses another Qt),
   run the tests, build the package, sign the index and publish it. Releases need proper versions
   (`0.3.0-1`, not the `~git` development ones).
6. **Instructions for users:**
   ```
   curl -fsSL https://dzmitrygb.github.io/oximaroon/apt/oximaroon.gpg | sudo tee /usr/share/keyrings/oximaroon.gpg >/dev/null
   echo "deb [signed-by=/usr/share/keyrings/oximaroon.gpg] https://dzmitrygb.github.io/oximaroon/apt ./" | sudo tee /etc/apt/sources.list.d/oximaroon.list
   sudo apt update && sudo apt install oximaroon
   ```

Not needed for that, and much more work: getting into Debian's own archive requires a source
package that builds offline with every Rust crate packaged separately (hundreds), an ITP bug and a
sponsor. An Ubuntu PPA needs a source package with the crates vendored. Both can come later.

`THIRD-PARTY.txt` is made by `scripts/third-party.py`: every crate compiled in, with its licence and
the full text of the licence, copyright and notice files from its package (long identical texts such
as Apache-2.0 are written once and referred to; a `LICENSES/` directory counts too). Eight crates
ship no licence file at all. For the ones under MIT the script writes the standard MIT text with the
authors from the manifest. `alloc-stdlib` (BSD-3-Clause) gets the text of the LICENSE file in its
upstream repository, kept in `scripts/licences/`. Only amd64 is built.
