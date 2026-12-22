#!/usr/bin/env python3
"""Collects the licences of every crate that goes into the `yai` binaries.

usage: third_party.py OUTPUT   (run at the repository root)
"""

import json
import pathlib
import subprocess
import sys


def main(output):
    metadata = json.loads(
        subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked"])
    )
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    root = next(i for i, p in packages.items() if p["name"] == "yai-cli")
    # What is linked in: everything reachable without dev-dependencies.
    seen, todo = set(), [root]
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])

    parts = ["Third-party software in Yai\n"]
    for package in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
        if package["source"] is None:
            continue
        folder = pathlib.Path(package["manifest_path"]).parent
        parts.append(
            f"\n{'=' * 72}\n{package['name']} {package['version']} ({package['license']})\n"
        )
        for file in sorted(folder.iterdir()):
            upper = file.name.upper()
            if file.is_file() and upper.startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
                parts.append(f"\n--- {file.name}\n{file.read_text(errors='replace')}")
    pathlib.Path(output).write_text("".join(parts), encoding="utf-8")


if __name__ == "__main__":
    main(*sys.argv[1:])
