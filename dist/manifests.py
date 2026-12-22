#!/usr/bin/env python3
"""Writes the Homebrew, Scoop and winget manifests of a release.

usage: manifests.py VERSION SHA256SUMS OUTPUT_DIR
"""

import json
import pathlib
import sys

REPO = "https://github.com/andreiseabra/yai"
ID = "AndreiSeabra.Yai"
ABOUT = "Local-first AI coding agent"


def main(version, sums_file, output):
    sums = {}
    for line in pathlib.Path(sums_file).read_text().splitlines():
        digest, name = line.split()
        sums[name] = digest

    def url(name):
        return f"{REPO}/releases/download/v{version}/{name}"

    def asset(target):
        name = f"yai-{target}" + (".exe" if "windows" in target else "")
        return url(name), sums[name], name

    def brew(target):
        link, digest, name = asset(target)
        return (
            f'      url "{link}"\n'
            f'      sha256 "{digest}"\n'
            f'      def install\n        bin.install "{name}" => "yai"\n      end\n'
        )

    out = pathlib.Path(output)
    out.mkdir(parents=True, exist_ok=True)

    (out / "yai.rb").write_text(
        "class Yai < Formula\n"
        f'  desc "{ABOUT}"\n'
        f'  homepage "{REPO}"\n'
        f'  version "{version}"\n'
        '  license any_of: ["MIT", "Apache-2.0"]\n\n'
        "  on_macos do\n"
        "    depends_on arch: :arm64\n"
        "    on_arm do\n" + brew("aarch64-apple-darwin") + "    end\n  end\n\n"
        "  on_linux do\n"
        "    on_intel do\n" + brew("x86_64-unknown-linux-gnu") + "    end\n"
        "    on_arm do\n" + brew("aarch64-unknown-linux-gnu") + "    end\n  end\n\n"
        "  test do\n"
        '    assert_match version.to_s, shell_output("#{bin}/yai --version")\n'
        "  end\nend\n"
    )

    windows = {"64bit": "x86_64-pc-windows-msvc", "arm64": "aarch64-pc-windows-msvc"}
    scoop = {
        "version": version,
        "description": ABOUT,
        "homepage": REPO,
        "license": "MIT|Apache-2.0",
        "architecture": {
            arch: {"url": asset(t)[0] + "#/yai.exe", "hash": asset(t)[1]}
            for arch, t in windows.items()
        },
        "bin": "yai.exe",
    }
    (out / "yai.json").write_text(json.dumps(scoop, indent=2) + "\n")

    head = f'PackageIdentifier: {ID}\nPackageVersion: "{version}"\n'
    (out / f"{ID}.yaml").write_text(
        head + "DefaultLocale: en-US\nManifestType: version\nManifestVersion: 1.6.0\n"
    )
    (out / f"{ID}.locale.en-US.yaml").write_text(
        head + "PackageLocale: en-US\nPublisher: Andrei Seabra\nPackageName: Yai\n"
        f"License: MIT OR Apache-2.0\nShortDescription: {ABOUT}\nPackageUrl: {REPO}\n"
        "ManifestType: defaultLocale\nManifestVersion: 1.6.0\n"
    )
    installers = "".join(
        f"  - Architecture: {arch}\n"
        f"    InstallerUrl: {asset(t)[0]}\n"
        f"    InstallerSha256: {asset(t)[1].upper()}\n"
        for arch, t in (("x64", windows["64bit"]), ("arm64", windows["arm64"]))
    )
    (out / f"{ID}.installer.yaml").write_text(
        head + "InstallerType: portable\nCommands:\n  - yai\nInstallers:\n" + installers
        + "ManifestType: installer\nManifestVersion: 1.6.0\n"
    )


if __name__ == "__main__":
    main(*sys.argv[1:])
