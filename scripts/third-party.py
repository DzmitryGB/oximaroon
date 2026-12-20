#!/usr/bin/env python3
"""Write the third-party notices: every Rust crate compiled into the app, with its licence and the
full text of the licence, copyright and notice files from its package.

    scripts/third-party.py > THIRD-PARTY.txt

The crates are the ones oxi-app links on Linux (normal dependencies, so build tools and test
helpers are left out). Long licence texts that are identical (the Apache and MPL texts) are
written once and referred to afterwards; short ones, which carry each crate's own copyright line,
are always written in full. Needs the crates downloaded (cargo fetch), as for a build.
"""
import json
import os
import subprocess
import sys

NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE", "PATENTS")
LONG = 3000

# For the few crates whose package has no licence file: the standard MIT text, with the authors the
# crate's manifest names as the copyright holders.
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the
following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial
portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO
EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN
AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE
OR OTHER DEALINGS IN THE SOFTWARE."""


def main():
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked",
         "--filter-platform", "x86_64-unknown-linux-gnu"]))
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(i for i, p in pkgs.items() if p["name"] == "oxi-app")
    seen, todo = set(), [root]
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                todo.append(d["pkg"])
    crates = sorted((pkgs[i] for i in seen if pkgs[i]["source"] is not None),
                    key=lambda p: (p["name"], p["version"]))

    out = []
    out.append("Third-party software in Oximaroon\n")
    out.append("Oximaroon itself is licensed under either the MIT licence or the Apache License 2.0\n"
               "(see LICENSE-MIT and LICENSE-APACHE). It uses the Qt 6 libraries under the GNU LGPL\n"
               "version 3, as shared libraries from the system (the .deb) or from the KDE runtime (the\n"
               "Flatpak); their licence texts come with Qt. The Rust crates below are compiled into the\n"
               "program. Each is listed with its licence and the licence and copyright files of its\n"
               "package.\n")
    first = {}
    missing = []
    for p in crates:
        out.append("=" * 78)
        out.append(f"{p['name']} {p['version']}")
        out.append(f"Licence: {p['license'] or p.get('license_file') or 'not stated'}")
        if p.get("repository"):
            out.append(f"Source: {p['repository']}")
        authors = ", ".join(a.split("<")[0].strip() for a in p.get("authors") or [])
        if authors:
            out.append(f"Authors: {authors}")
        out.append("")
        d = os.path.dirname(p["manifest_path"])
        files = sorted(f for f in os.listdir(d)
                       if f.upper().startswith(NAMES) and os.path.isfile(os.path.join(d, f)))
        # Some crates keep their texts in a LICENSES/ directory (the REUSE layout).
        lic_dir = os.path.join(d, "LICENSES")
        if os.path.isdir(lic_dir):
            files += [os.path.join("LICENSES", f) for f in sorted(os.listdir(lic_dir))
                      if os.path.isfile(os.path.join(lic_dir, f))]
        if p.get("license_file") and p["license_file"] not in files and \
                os.path.isfile(os.path.join(d, p["license_file"])):
            files.append(p["license_file"])
        shipped = os.path.join(os.path.dirname(os.path.abspath(__file__)), "licences", p["name"] + ".txt")
        if not files and os.path.isfile(shipped):
            # The package has no licence file, so use the text from its upstream repository, kept in
            # scripts/licences/ (fetched from the repository's licence file).
            out.append(f"(the package has no licence file; this is the licence text from its upstream repository, {p.get('repository')})")
            with open(shipped, encoding="utf-8") as fh:
                out.append(fh.read().strip() + "\n")
        elif not files:
            missing.append(p["name"])
            lic = p["license"] or ""
            out.append("(the package has no licence file; the licence above is from its manifest)")
            if "MIT" in lic:
                out.append(f"MIT licence. Copyright (c) {authors or 'the authors of ' + p['name']}\n\n{MIT}\n")
            else:
                out.append("")
        for f in files:
            with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                text = fh.read().strip()
            out.append(f"--- {f}")
            if len(text) > LONG and text in first:
                out.append(f"(the same text as in {first[text]})\n")
                continue
            if len(text) > LONG:
                first[text] = f"{p['name']} {p['version']}, {f}"
            out.append(text + "\n")
    sys.stdout.write("\n".join(out) + "\n")
    print(f"{len(crates)} crates; no licence file in: {', '.join(missing) or 'none'}", file=sys.stderr)


if __name__ == "__main__":
    main()
