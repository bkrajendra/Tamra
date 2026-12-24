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

SHOWN = ("tracks", "pads", "zones", "inner-copper", "silkscreen", "soldermask")


def contents(glb):
    """Every part with its place and the box around each of its pieces, and how many triangles there are."""
    magic, version, length, size = struct.unpack("<4sIII", glb[:16])
    if (magic, version, length) != (b"glTF", 2, len(glb)):
        raise ValueError("not a whole GLB file")
    said = json.loads(glb[20 : 20 + size])

    def rounded(numbers):
        return tuple(round(n, 7) for n in numbers)

    def pieces(node):
        """The boxes of all below this node, each with the moves that lead to it."""
        move = (rounded(node.get("translation", ())), rounded(node.get("rotation", ())))
        for primitive in said["meshes"][node["mesh"]]["primitives"] if "mesh" in node else ():
            box = said["accessors"][primitive["attributes"]["POSITION"]]
            yield (move, rounded(box["min"]), rounded(box["max"]))
        for child in node.get("children", ()):
            for piece in pieces(said["nodes"][child]):
                yield (move, *piece)

    # Each part is a node of the board's own node, and so are copper, silkscreen and so on.
    root = said["nodes"][said["scenes"][said["scene"]]["nodes"][0]]
    parts = [said["nodes"][n] for n in root["children"]]
    parts = sorted((p.get("name", "") if "mesh" not in p else "", sorted(map(repr, pieces(p)))) for p in parts)
    corners = sum(said["accessors"][p["indices"]]["count"] for m in said["meshes"] for p in m["primitives"])
    return parts, corners // 3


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
            parts, triangles = contents(glb)
            names, wanted = ([name for name, _ in one if name] for one in (parts, expected[0]))
            differ = {"only Tamra": sorted(set(names) - set(wanted)), "only KiCad": sorted(set(wanted) - set(names))}
            detail = f"{len(names)} parts, {len(glb) / 1e6:.1f} MB, {seconds:.1f} s"
            check("has the parts that KiCad exports", names == wanted, detail if names == wanted else str(differ))
            other = [name or "the board itself" for name, _ in (p for p in parts if p not in expected[0])]
            check("each is in the same place and as large", parts == expected[0], f"not {other[:5]}" if other else "")
            check("has as many triangles", triangles == expected[1], f"{triangles} and {expected[1]} triangles")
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
