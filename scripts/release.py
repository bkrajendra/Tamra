#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Adds to the files of a release what Tamra's updater reads: latest.json and its signature.

    python3 scripts/release.py --version <x.y.z> --dist <folder> --key <minisign's secret key>

The password of the key comes from UPDATE_KEY_PASSWORD. The signature has to fit one of the keys in
crates/tamra/src/fetch.rs, because Tamra trusts no other.
"""

import argparse
import hashlib
import json
import os
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
ARCHIVES = {"linux-x64": "tar.gz", "linux-arm64": "tar.gz", "macos-universal": "tar.gz", "windows-x64": "zip"}


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def trusted_keys():
    source = (ROOT / "crates/tamra/src/fetch.rs").read_text(encoding="utf-8")
    keys = re.search(r"const KEYS: &\[&str\] = &\[(.*?)\];", source, re.DOTALL)[1]
    return re.findall(r'"([^"]+)"', keys)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", required=True)
    parser.add_argument("--dist", required=True, type=pathlib.Path)
    parser.add_argument("--key", required=True, type=pathlib.Path)
    options = parser.parse_args()
    names = {platform: f"tamra-v{options.version}-{platform}.{kind}" for platform, kind in ARCHIVES.items()}
    files = {platform: {"name": name, "sha256": digest(options.dist / name)} for platform, name in names.items()}
    latest = options.dist / "latest.json"
    latest.write_text(json.dumps({"version": options.version, "files": files}, indent=2) + "\n", encoding="utf-8")

    # Named here, because minisign 2 gives signatures of its newer kind of key another ending.
    files = ["-m", str(latest), "-x", f"{latest}.minisig"]
    sign = ["minisign", "-S", "-s", str(options.key), *files, "-t", f"Tamra {options.version}"]
    subprocess.run(sign, check=True, text=True, input=os.environ["UPDATE_KEY_PASSWORD"] + "\n", stdout=subprocess.DEVNULL)
    checks = (["minisign", "-V", "-q", "-P", key, *files] for key in trusted_keys())
    if not any(subprocess.run(check, stderr=subprocess.DEVNULL).returncode == 0 for check in checks):
        raise SystemExit("Tamra would not trust this signature: its key is not in crates/tamra/src/fetch.rs")

    sums = [f"{digest(file)}  {file.name}\n" for file in sorted(options.dist.iterdir()) if file.name != "SHA256SUMS.txt"]
    (options.dist / "SHA256SUMS.txt").write_text("".join(sums), encoding="utf-8")
    print("".join(sums), end="")


if __name__ == "__main__":
    main()
