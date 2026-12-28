#!/usr/bin/env python3
"""Writes the licences of everything linked into Tinta Partitura, for the packages to ship.

    third-party.py OUT.txt [TARGET-TRIPLE]

It asks `cargo metadata` which crates the program is built from (build and dev
dependencies of no program code left out) and copies the licence files each one carries,
printing identical texts once. Run it from anywhere inside the checkout.
"""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAMES = ("licen", "copying", "notice", "unlicense", "ofl", "ufl", "copyright")
NOTES = {
    "jpeg-encoder": "This software is based in part on the work of the Independent JPEG Group.",
}


def linked(target):
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    if target:
        command += ["--filter-platform", target]
    meta = json.loads(subprocess.check_output(command, cwd=ROOT))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, todo = set(), list(meta["workspace_members"])
    while todo:
        package = todo.pop()
        if package not in seen:
            seen.add(package)
            todo += [d["pkg"] for d in nodes[package]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    ours = set(meta["workspace_members"])
    return sorted((packages[i] for i in seen - ours), key=lambda p: (p["name"], p["version"]))


def licence_files(package):
    """The crate's own licence files, and those beside the fonts it carries."""
    crate = pathlib.Path(package["manifest_path"]).parent
    found = [f for f in crate.iterdir() if f.is_file() and f.name.lower().startswith(NAMES)]
    fonts = crate / "fonts"
    if fonts.is_dir():
        found += [f for f in fonts.iterdir() if f.suffix == ".txt"]
    declared = package.get("license_file")
    if declared and (crate / declared).is_file():
        found.append(crate / declared)
    return sorted(set(found))


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    packages = linked(sys.argv[2] if len(sys.argv) == 3 else None)
    lines = [
        "Third-party software in Tinta Partitura",
        "",
        "The program is built from these libraries. Each keeps its own licence; its source is",
        "published at the address shown (crates.io keeps the exact version).",
        "",
    ]
    texts = {}
    for package in packages:
        name = f"{package['name']} {package['version']}"
        where = package.get("repository") or f"https://crates.io/crates/{package['name']}/{package['version']}"
        lines.append(f"- {name}: {package.get('license') or 'see its licence file'}, {where}")
        files = licence_files(package)
        if not files:
            authors = ", ".join(a.split(" <")[0] for a in package.get("authors", [])) or "its authors"
            lines.append(f"  (no licence file in the crate; copyright {authors})")
        if package["name"] in NOTES:
            lines.append(f"  {NOTES[package['name']]}")
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(text, []).append(f"{name} ({file.name})")
    # Some crates name a licence and ship no copy of it: the two common ones are always here.
    for file in ("LICENSE-MIT", "LICENSE-APACHE"):
        texts.setdefault((ROOT / file).read_text(encoding="utf-8").strip(), []).append(f"Tinta Partitura ({file})")
    for text, users in texts.items():
        lines += ["", "=" * 78, *users, "-" * 78, text]
    pathlib.Path(sys.argv[1]).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
