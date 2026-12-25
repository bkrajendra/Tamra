#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Puts a built tamra into the files that people download, and tries out what is in them.

    python3 scripts/package.py --platform <name> --program <tamra> --out <folder>

The web interface has to be built, with cargo-about's list of the crates in frontend/dist/crates.md.
Everything is unpacked or installed again, and that tamra has to show the test project. KiCad is not
needed for that. This takes Python 3.12 or newer.

On macOS this makes Tamra.app. `--identity` names the certificate to sign it with. Apple then also
notarises it, for the account in APPLE_ID, APPLE_PASSWORD (an app-specific one) and APPLE_TEAM_ID.
"""

import argparse
import http.cookiejar
import json
import os
import pathlib
import plistlib
import re
import shutil
import subprocess
import tempfile
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIST = ROOT / "frontend/dist"
PACKAGING = ROOT / "packaging"


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, text=True, **options)


def add_papers(folder):
    for file in ("LICENSE", "README.md"):
        shutil.copy2(ROOT / file, folder)
    parts = [(DIST / name).read_text(encoding="utf-8") for name in ("crates.md", "licences.md")]
    (folder / "THIRD-PARTY-LICENCES.md").write_text("\n".join(parts), encoding="utf-8")


def archive_of(folder, out, kind):
    return pathlib.Path(shutil.make_archive(str(out / folder.name), kind, folder.parent, folder.name))


def for_linux(program, folder, out, _options):
    shutil.copy2(program, folder)
    shutil.copy2(PACKAGING / "icon.png", folder / "tamra.png")
    archive = archive_of(folder, out, "gztar")
    with tempfile.TemporaryDirectory() as work:
        shutil.unpack_archive(archive, work, filter="data")
        try_out(pathlib.Path(work, folder.name, "tamra"))


def for_windows(program, folder, out, options):
    shutil.copy2(program, folder)
    archive = archive_of(folder, out, "zip")
    # Tamra may still hold a file for a moment after it ended, which Windows does not let go.
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        shutil.unpack_archive(archive, work)
        try_out(pathlib.Path(work, folder.name, "tamra.exe"))

        run(options.iscc, f"/DVersion={options.version}", f"/DSource={folder}", f"/O{out}", PACKAGING / "windows.iss")
        installed = pathlib.Path(work, "installed")
        setup = out / f"{folder.name}-setup.exe"
        run(setup, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/TASKS=", f"/DIR={installed}")
        try_out(installed / "tamra.exe")
        run(installed / "unins000.exe", "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")


def for_macos(program, folder, out, options):
    app = folder / "Tamra.app"
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    shutil.copy2(program, contents / "MacOS")
    shutil.copy2(PACKAGING / "icon.icns", contents / "Resources")
    shutil.copy2(folder / "THIRD-PARTY-LICENCES.md", contents / "Resources")
    text = (PACKAGING / "Info.plist").read_text(encoding="utf-8").replace("@VERSION@", options.version)
    plistlib.loads(text.encode())
    (contents / "Info.plist").write_text(text, encoding="utf-8")

    signed = options.identity != "-"
    # Apple only notarises programs with the hardened runtime and a timestamp.
    sign = ["codesign", "--force", "--sign", options.identity, *(["--options", "runtime", "--timestamp"] if signed else [])]
    run(*sign, app)
    run("codesign", "--verify", "--strict", "--verbose=2", app)
    if signed:
        with tempfile.TemporaryDirectory() as work:
            packed = pathlib.Path(work, "Tamra.zip")
            run("ditto", "-c", "-k", "--keepParent", app, packed)
            notarise(packed, app)
        run("spctl", "--assess", "--type", "execute", "--verbose=2", app)

    archive = out / f"{folder.name}.tar.gz"
    # Not with Python, which would leave out what the signature needs.
    run("tar", "-czf", archive, "-C", folder.parent, folder.name, env={**os.environ, "COPYFILE_DISABLE": "1"})
    with tempfile.TemporaryDirectory() as work:
        run("tar", "-xzf", archive, "-C", work)
        unpacked = pathlib.Path(work, folder.name, "Tamra.app")
        run("codesign", "--verify", "--strict", unpacked)
        try_out(unpacked / "Contents/MacOS/tamra")

        image = out / f"{folder.name}.dmg"
        content = pathlib.Path(work, "image")
        content.mkdir()
        run("ditto", app, content / "Tamra.app")
        (content / "Applications").symlink_to("/Applications")
        run("hdiutil", "create", "-volname", "Tamra", "-srcfolder", content, "-format", "UDZO", "-ov", image)
        if signed:
            run("codesign", "--sign", options.identity, "--timestamp", image)
            notarise(image, image)


def notarise(sent, ticket_for):
    names = {"--apple-id": "APPLE_ID", "--password": "APPLE_PASSWORD", "--team-id": "APPLE_TEAM_ID"}
    account = [part for option, name in names.items() for part in (option, os.environ[name])]
    submit = ["xcrun", "notarytool", "submit", sent, *account, "--wait", "--timeout", "45m", "--output-format", "json"]
    answer = json.loads(run(*submit, stdout=subprocess.PIPE).stdout)
    if answer.get("status") != "Accepted":
        run("xcrun", "notarytool", "log", answer["id"], *account)
        raise SystemExit(f"Apple did not notarise {sent.name}: {answer.get('status')}")
    run("xcrun", "stapler", "staple", ticket_for)


def try_out(program):
    command = [program, "serve", ROOT / "tests/fixtures/mixer"]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as home:
        own = {"HOME": home, "USERPROFILE": home, "LOCALAPPDATA": home}
        tamra = subprocess.Popen(command, env={**os.environ, **own}, stderr=subprocess.PIPE, text=True, encoding="utf-8")
        try:
            address = next(found for line in tamra.stderr if (found := re.search(r"(http://\S+?)/\?token=\S+", line)))
            cookies = urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), cookies)
            read = lambda path: opener.open(address[1] + path, timeout=30).read()
            page = opener.open(address[0], timeout=30).read().decode()
            scripts = re.findall(r'(?:src|href)="(/assets/[^"]+)"', page)
            assert scripts, "the page names no script"
            for script in scripts:
                assert read(script), f"{script} is empty"
            assert read("/crates.md") == (DIST / "crates.md").read_bytes(), "no licences"
            sample = json.loads(read("/sample/project.json"))
            assert read(sample["scene"]["shown"]["asset"]), "no sample board"
            project = json.loads(read("/api/v1/project"))
            assert project["name"] == "mixer" and len(project["board"]["items"]) > 1, project
        finally:
            tamra.kill()
            tamra.wait(30)
    print(f"{program} works", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--platform", required=True)
    parser.add_argument("--program", required=True, type=pathlib.Path)
    parser.add_argument("--out", required=True, type=pathlib.Path)
    parser.add_argument("--identity", default="-", help="certificate for macOS; without one, the app only runs where it was made")
    parser.add_argument("--iscc", default=r"C:\Program Files (x86)\Inno Setup 6\ISCC.exe", help="Inno Setup's compiler, for Windows")
    options = parser.parse_args()
    program, out = options.program.resolve(), options.out.resolve()
    options.version = run(program, "--version", stdout=subprocess.PIPE).stdout.split()[1]
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        folder = pathlib.Path(work, f"tamra-v{options.version}-{options.platform}")
        folder.mkdir()
        add_papers(folder)
        system = options.platform.split("-")[0]
        {"linux": for_linux, "windows": for_windows, "macos": for_macos}[system](program, folder, out, options)
    print(*sorted(file.name for file in out.iterdir()), sep="\n")


if __name__ == "__main__":
    main()
