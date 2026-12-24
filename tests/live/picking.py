#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks nets, links and places against what real KiCad draws and says. Only reads the project.

    python3 tests/live/picking.py --tamra <tamra> --project <folder>

The project needs a schematic and a routed board that agree with each other.
"""

import argparse
import json
import os
import pathlib
import re
import shutil
import sys
import tempfile

from bridge import Tamra, check, digest, drawn, failures

NUMBER = r"-?\d+(?:\.\d+)?"


def places(svg):
    """Every pair of numbers in the drawing's shapes, in hundredths of a millimetre."""
    shapes = " ".join(re.findall(r'\b(?:d|points)="([^"]*)"', svg))
    pairs = re.findall(rf"({NUMBER})[ ,]+({NUMBER})", shapes)
    return {(round(float(x) * 100), round(float(y) * 100)) for x, y in pairs}


def drawn_share(points, svg):
    known = places(svg)
    near = [(i, j) for i in (-1, 0, 1) for j in (-1, 0, 1)]
    hit = sum(any((round(x * 100) + i, round(y * 100) + j) in known for i, j in near) for x, y in points)
    return hit / max(1, len(points))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tamra", required=True)
    parser.add_argument("--project", required=True, type=pathlib.Path)
    options = parser.parse_args()
    work = pathlib.Path(tempfile.mkdtemp(prefix="tamra-picking-")).resolve()
    own = {**os.environ, "TAMRA_VIEWERS_DIR": str(work / "viewers")}
    own.update(dict.fromkeys(("TMPDIR", "TEMP", "TMP"), str(work)))
    original = digest(options.project)
    tamra = Tamra(options.tamra, options.project, own)
    try:
        view, seconds = tamra.wait(drawn, 120)
        ready = all(view[kind]["status"]["state"] == "ready" for kind in ("schematic", "board"))
        check("the project is drawn", ready, f"{seconds:.1f} s")

        def read(path):
            return tamra.opener.open(f"{tamra.address}/api/v1/{path}", timeout=30).read().decode()

        # The names of the nets come a little after the drawings.
        details = lambda v, kind: json.loads(read(f"details/{v[kind]['details']}"))
        view, seconds = tamra.wait(lambda v: details(v, "schematic")["nets"], 60)
        check("the nets are named after that", True, f"{seconds:.1f} s")
        schematic, board = details(view, "schematic"), details(view, "board")

        sheets = [i for i in view["schematic"]["items"] if i["asset"]]
        layers = [i for i in view["board"]["items"] if i["asset"]]
        check("every drawing says what it covers", all(i["viewBox"] for i in sheets + layers))
        check("the layers cover the same area", len({tuple(i["viewBox"]) for i in layers}) == 1, layers[0]["viewBox"])

        for sheet in sheets:
            ends = [p for w in schematic["sheets"][sheet["id"]]["wires"] for p in w["ends"]]
            if ends:
                share = drawn_share(ends, read(f"assets/{sheet['asset']}"))
                check(f"wires of {sheet['name']} are where KiCad draws them", share > 0.8, f"{share:.0%} of {len(ends)} ends")
        for layer in layers:
            ends = [p for t in board["tracks"] if t["layer"] == layer["id"] for p in t["points"][:: len(t["points"]) - 1]]
            if ends:
                share = drawn_share(ends, read(f"assets/{layer['asset']}"))
                check(f"tracks on {layer['id']} are where KiCad draws them", share > 0.99, f"{share:.0%} of {len(ends)} ends")

        held = schematic["sheets"].values()
        check("KiCad named the schematic's nets", schematic["nets"], f"{len(schematic['nets'])} nets")
        wires = [w for s in held for w in s["wires"]]
        named = sum(w["net"] is not None for w in wires)
        check("wires have nets", named > 0.95 * len(wires), f"{named} of {len(wires)}")

        symbols = {}
        for part in (p for s in held for p in s["parts"]):
            symbols.setdefault(part["links"][0], []).append(part)
        linked = [(f, symbols.get(f["links"][0], [])) for f in board["parts"] if f["links"]]
        check("each footprint has one symbol", linked and all(len(s) == 1 for _, s in linked), f"{len(linked)} footprints")
        check("with the same reference", all(s and s[0]["reference"] == f["reference"] for f, s in linked))

        name = lambda document, pin: None if pin["net"] is None else document["nets"][pin["net"]]
        of_pad = {(f["reference"], p["number"]): name(board, p) for f in board["parts"] for p in f["pins"] if p["number"]}
        pins = [(p["reference"], n["number"], name(schematic, n)) for s in held for p in s["parts"] for n in p["pins"]]
        both = [(r, n, net, of_pad[r, n]) for r, n, net in pins if (r, n) in of_pad]
        differ = [b for b in both if b[2] != b[3]]
        check("pins and pads are on nets of the same name", both and not differ, f"{len(both)} pins; {differ[:5]}")
        check("the project is untouched", digest(options.project) == original)
    finally:
        tamra.process.kill()
        tamra.process.wait(30)
        shutil.rmtree(work, ignore_errors=True)
    print(f"{len(failures)} failed" if failures else "all passed")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())
