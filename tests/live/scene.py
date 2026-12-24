#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that the board in 3D holds what KiCad exports from the project itself.

    python3 tests/live/scene.py --tamra <tamra> --kicad-cli <kicad-cli> --project <folder>

Both work on copies, so the project is only read.
"""

import argparse
import json
import os
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile
import urllib.request

from bridge import Tamra, check, digest, drawn, failures

SHOWN = ("tracks", "pads", "zones", "silkscreen", "soldermask")


def contents(glb):
    """The names of the parts, and how many triangles there are."""
    magic, version, length, size = struct.unpack("<4sIII", glb[:16])
    if (magic, version, length) != (b"glTF", 2, len(glb)):
        raise ValueError("not a whole GLB file")
    said = json.loads(glb[20 : 20 + size])
    # Each part is a node of the board's own node.
    root = said["nodes"][said["scenes"][said["scene"]]["nodes"][0]]
    names = sorted(said["nodes"][n].get("name", "") for n in root["children"] if "mesh" not in said["nodes"][n])
    corners = sum(said["accessors"][p["indices"]]["count"] for m in said["meshes"] for p in m["primitives"])
    return names, corners // 3


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tamra", required=True)
    parser.add_argument("--kicad-cli", required=True)
    parser.add_argument("--project", required=True, type=pathlib.Path)
    options = parser.parse_args()
    work = pathlib.Path(tempfile.mkdtemp(prefix="tamra-scene-")).resolve()
    (work / "tmp").mkdir()
    own = {**os.environ, "TAMRA_VIEWERS_DIR": str(work / "viewers")}
    own.update(dict.fromkeys(("TMPDIR", "TEMP", "TMP"), str(work / "tmp")))
    original = digest(options.project)
    # A whole copy, with the project's own models in it.
    whole = work / "whole"
    shutil.copytree(options.project, whole, ignore=shutil.ignore_patterns("~*.lck", ".git"))
    board = next(p.with_suffix(".kicad_pcb") for p in whole.glob("*.kicad_pro"))
    tamra = Tamra(options.tamra, options.project, own)
    try:
        view, _ = tamra.wait(drawn, 120)
        check("nothing is made before it is asked for", not view["scene"].get("shown") and not view["scene"]["making"])
        made = work / "kicad.glb"
        command = [options.kicad_cli, "pcb", "export", "glb", "--force", "--subst-models"]
        command += [f"--include-{what}" for what in SHOWN]
        subprocess.run([*command, "--output", str(made), str(board)], check=True, stdout=subprocess.DEVNULL)
        expected = contents(made.read_bytes())

        tamra.opener.open(urllib.request.Request(f"{tamra.address}/api/v1/scene", method="POST"), timeout=10)
        after, seconds = tamra.wait(lambda v: v["scene"].get("shown") or v["scene"].get("failed"), 600)
        shown = after["scene"].get("shown")
        if shown:
            glb = tamra.opener.open(f"{tamra.address}/api/v1/scene/{shown['asset']}", timeout=60).read()
            names, triangles = contents(glb)
            differ = {"only Tamra": sorted(set(names) - set(expected[0])), "only KiCad": sorted(set(expected[0]) - set(names))}
            detail = f"{len(names)} parts, {len(glb) / 1e6:.1f} MB, {seconds:.1f} s"
            check("has the parts that KiCad exports", names == expected[0], detail if names == expected[0] else str(differ))
            check("has the same shapes", triangles == expected[1], f"{triangles} and {expected[1]} triangles")
            check("is of the board that is shown", shown["current"])
            print("models that KiCad did not find:", shown["missingModels"] or "none")
        else:
            check("was made", False, after["scene"]["failed"]["message"])
        check("the project is untouched", digest(options.project) == original)
    finally:
        tamra.process.kill()
        tamra.process.wait(30)
        shutil.rmtree(work, ignore_errors=True)
    print(f"{len(failures)} failed" if failures else "all passed")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())
