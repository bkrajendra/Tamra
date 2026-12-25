#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Puts a built tamra into the archive that people download, and tries out what is in it.

    python3 scripts/package.py --platform <name> --program <tamra> --licences <file> --out <folder>

`--licences` is the list that cargo-about made of the crates in the program. The archive is unpacked
again, and the tamra in it has to show the test project. KiCad is not needed for that.
"""

import argparse
import hashlib
import http.cookiejar
import json
import pathlib
import re
import shutil
import subprocess
import tempfile
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent


def pack(platform, program, licences, out):
    version = subprocess.run([program, "--version"], check=True, capture_output=True, text=True).stdout.split()[1]
    name = f"tamra-v{version}-{platform}"
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        folder = pathlib.Path(work, name)
        folder.mkdir()
        shutil.copy2(program, folder)
        for file in ("LICENSE", "README.md"):
            shutil.copy2(ROOT / file, folder)
        web = (ROOT / "frontend/dist/licences.md").read_text(encoding="utf-8")
        crates = licences.read_text(encoding="utf-8")
        (folder / "THIRD-PARTY-LICENCES.md").write_text(f"{crates}\n{web}", encoding="utf-8")
        kind = "zip" if program.suffix == ".exe" else "gztar"
        archive = pathlib.Path(shutil.make_archive(str(out / name), kind, work, name))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_name(archive.name + ".sha256").write_bytes(f"{digest}  {archive.name}\n".encode())
    return archive


def try_out(archive, program_name, licences):
    # Tamra may still hold a file for a moment after it ended, which Windows does not let go.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        shutil.unpack_archive(archive, work)
        [program] = pathlib.Path(work).glob(f"*/{program_name}")
        command = [program, "serve", ROOT / "tests/fixtures/mixer"]
        tamra = subprocess.Popen(command, cwd=work, stderr=subprocess.PIPE, text=True, encoding="utf-8")
        try:
            address = next(found for line in tamra.stderr if (found := re.search(r"(http://\S+?)/\?token=\S+", line)))
            cookies = urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), cookies)
            page = opener.open(address[0], timeout=30).read().decode()
            scripts = re.findall(r'(?:src|href)="(/assets/[^"]+)"', page)
            assert scripts, "the page names no script"
            for script in scripts:
                assert opener.open(address[1] + script, timeout=30).read(), f"{script} is empty"
            assert opener.open(f"{address[1]}/crates.md", timeout=30).read() == licences.read_bytes(), "no licences"
            project = json.load(opener.open(f"{address[1]}/api/v1/project", timeout=30))
            assert project["name"] == "mixer" and len(project["board"]["items"]) > 1, project
        finally:
            tamra.kill()
            tamra.wait(30)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True)
    parser.add_argument("--program", required=True, type=pathlib.Path)
    parser.add_argument("--licences", required=True, type=pathlib.Path)
    parser.add_argument("--out", required=True, type=pathlib.Path)
    options = parser.parse_args()
    archive = pack(options.platform, options.program.resolve(), options.licences, options.out.resolve())
    try_out(archive, options.program.name, options.licences)
    print(f"{archive} works")


if __name__ == "__main__":
    main()
