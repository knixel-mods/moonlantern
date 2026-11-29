#!/usr/bin/env python3
"""Write THIRD-PARTY-LICENSES.txt: every library compiled into the Linux build, with its
licence and the licence/notice files it ships. Run from the app folder:
    python3 -I packaging/gen-third-party.py
"""
import json
import os
import subprocess
import sys

TARGET = "x86_64-unknown-linux-gnu"
OUT = "THIRD-PARTY-LICENSES.txt"
NAMES = ("license", "licence", "copying", "notice", "copyright", "unlicense")


def main():
    cargo = os.path.expanduser("~/.cargo/bin/cargo")
    meta = json.loads(subprocess.check_output(
        [cargo, "metadata", "--format-version", "1", "--filter-platform", TARGET], text=True))
    # Only what the normal (non-test) build uses.
    tree = subprocess.check_output(
        [cargo, "tree", "-e", "normal,build", "--target", TARGET, "--prefix", "none", "--format", "{p}"],
        text=True)
    used = set()
    for line in tree.splitlines():
        parts = line.replace(" (*)", "").split()
        if len(parts) >= 2:
            used.add((parts[0], parts[1].lstrip("v")))
    root = meta["resolve"]["root"]
    pkgs = sorted(
        (p for p in meta["packages"] if (p["name"], p["version"]) in used and p["id"] != root),
        key=lambda p: (p["name"].lower(), p["version"]))

    out = [
        "MoonLantern includes the following open-source libraries.",
        "Each is listed with its licence, followed by the licence and notice files it ships.",
        "",
    ]
    for p in pkgs:
        out.append(f"  {p['name']} {p['version']}  —  {p.get('license') or p.get('license_file') or 'see below'}")
    out.append("")
    for p in pkgs:
        d = os.path.dirname(p["manifest_path"])
        files = sorted(f for f in os.listdir(d)
                       if os.path.isfile(os.path.join(d, f)) and f.lower().startswith(NAMES))
        out.append("=" * 78)
        out.append(f"{p['name']} {p['version']}")
        out.append(f"Licence: {p.get('license') or 'see file'}")
        if p.get("repository"):
            out.append(f"Source: {p['repository']}")
        out.append("=" * 78)
        if not files:
            out.append("(No licence file is shipped with this package; its licence is the one named above.)")
        for f in files:
            with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                out.append(f"--- {f} ---")
                out.append(fh.read().rstrip())
        out.append("")
    with open(OUT, "w", encoding="utf-8") as fh:
        fh.write("\n".join(out) + "\n")
    print(f"{OUT}: {len(pkgs)} libraries", file=sys.stderr)


if __name__ == "__main__":
    main()
