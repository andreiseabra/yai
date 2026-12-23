#!/usr/bin/env python3
"""Collects the licences of what goes into the binaries Yai distributes.

usage: third_party.py OUTPUT                                  the `yai` CLI
       third_party.py OUTPUT --desktop --target T --npm FILE  the desktop app
(run at the repository root)
"""

import argparse
import json
import pathlib
import subprocess

NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "OFL")
RULE = "=" * 72

# Files of the app that no package manager knows about.
ASSETS = [
    ("Yai (MIT OR Apache-2.0)", ["LICENSE-MIT", "LICENSE-APACHE"]),
    ("Geist font (OFL-1.1)", ["design-system/fontes/geist/OFL.txt"]),
    ("Newsreader font (OFL-1.1)", ["design-system/fontes/newsreader/OFL.txt"]),
    ("JetBrains Mono font (OFL-1.1)", ["design-system/fontes/jetbrains-mono/OFL.txt"]),
    ("Lucide icons (ISC)", ["packages/ui/icons/LICENSE"]),
    ("vscicons file icons (MIT)", ["packages/ui/icons/files/LICENSE", "packages/ui/icons/files/NOTICE"]),
]


def texts(folder):
    return [
        f"\n--- {file.name}\n{file.read_text(encoding='utf-8', errors='replace')}"
        for file in sorted(folder.iterdir())
        if file.is_file() and file.name.upper().startswith(NAMES)
    ]


def main(output, desktop, target, npm):
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    if target:
        command += ["--filter-platform", target]
    metadata = json.loads(subprocess.check_output(command))
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    roots = {"yai-desktop", "yai-server"} if desktop else {"yai-cli"}
    # What is linked in: everything reachable without dev-dependencies.
    seen, todo = set(), [i for i, p in packages.items() if p["name"] in roots and p["source"] is None]
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])

    parts = ["Third-party software in Yai\n"]
    if desktop:
        for title, files in ASSETS:
            parts.append(f"\n{RULE}\n{title}\n")
            parts += [f"\n{pathlib.Path(f).read_text(encoding='utf-8')}" for f in files]
        for folder in map(pathlib.Path, json.loads(pathlib.Path(npm).read_text(encoding="utf-8"))):
            package = json.loads((folder / "package.json").read_text(encoding="utf-8"))
            parts.append(
                f"\n{RULE}\nnpm: {package['name']} {package['version']} ({package.get('license')})\n"
            )
            found = texts(folder)
            if not found:
                print(f"third_party: no licence file in npm package {package['name']}")
            parts += found

    crates = sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"]))
    bare = {}
    for package in crates:
        if package["source"] is None:
            continue
        folder = pathlib.Path(package["manifest_path"]).parent
        parts.append(f"\n{RULE}\ncrate: {package['name']} {package['version']} ({package['license']})\n")
        if "MPL" in (package["license"] or ""):
            # MPL-2.0 §3.2: say where the source of these files is.
            parts.append(
                "Used unchanged. Source: "
                f"https://crates.io/crates/{package['name']}/{package['version']}\n"
            )
        found = texts(folder)
        if not found:
            authors = ", ".join(package["authors"]) or "its authors"
            parts.append(f"No licence file in the package. Copyright (c) {authors}.\n")
            bare[package["name"]] = package["license"]
        parts += found
    if bare:
        # One copy of each standard text, for the crates that ship none.
        parts.append(f"\n{RULE}\nStandard licence texts\n")
        for name, marker in (
            ("Apache-2.0", "TERMS AND CONDITIONS FOR USE, REPRODUCTION"),
            ("MIT", "Permission is hereby granted, free of charge"),
            ("MPL-2.0", "Mozilla Public License Version 2.0"),
        ):
            if any(name in (licence or "") for licence in bare.values()):
                text = next((t for t in parts if marker in t), None)
                if text is None:
                    raise SystemExit(f"third_party: no copy of the {name} text to include")
                # The text only: whose it is was said under each crate.
                lines = [l for l in text.splitlines() if not l.startswith("Copyright (c)")]
                parts.append("\n" + "\n".join(lines) + "\n")
        print(f"third_party: no licence file in {len(bare)} crates: {bare}")
    path = pathlib.Path(output)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(parts), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("output")
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--target")
    parser.add_argument("--npm")
    main(**vars(parser.parse_args()))
