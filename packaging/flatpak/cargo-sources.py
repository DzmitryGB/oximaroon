#!/usr/bin/env python3
"""Turn Cargo.lock into the flatpak-builder sources that vendor every crate, so the build runs offline.

    python3 cargo-sources.py ../../Cargo.lock > cargo-sources.json

Every package from crates.io becomes a source archive (the .crate file, checked against the
checksum in Cargo.lock) unpacked into cargo/vendor/<name>-<version>, with the .cargo-checksum.json
cargo wants, and one cargo/config.toml makes cargo read from there. Crates in the workspace (paths)
are skipped; git dependencies are not supported (there are none) and stop the script.
"""
import json
import sys
import tomllib

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def main(path):
    with open(path, "rb") as f:
        lock = tomllib.load(f)
    sources = []
    for pkg in sorted(lock["package"], key=lambda p: (p["name"], p["version"])):
        src = pkg.get("source")
        if src is None:
            continue                       # a crate of this workspace
        if src != REGISTRY:
            sys.exit(f"unsupported source for {pkg['name']} {pkg['version']}: {src}")
        name, version, checksum = pkg["name"], pkg["version"], pkg["checksum"]
        dest = f"cargo/vendor/{name}-{version}"
        sources.append({
            "type": "archive",
            "archive-type": "tar-gzip",
            "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
            "sha256": checksum,
            "strip-components": 1,
            "dest": dest,
        })
        sources.append({
            "type": "inline",
            "contents": json.dumps({"package": checksum, "files": {}}),
            "dest": dest,
            "dest-filename": ".cargo-checksum.json",
        })
    sources.append({
        "type": "inline",
        "contents": "[source.crates-io]\nreplace-with = \"vendored-sources\"\n\n"
                    "[source.vendored-sources]\ndirectory = \"cargo/vendor\"\n",
        "dest": "cargo",
        "dest-filename": "config.toml",
    })
    json.dump(sources, sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "../../Cargo.lock")
