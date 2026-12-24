#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that Tamra's ERC and DRC find what KiCad finds in the project itself.

    python3 tests/live/checks.py --tamra <tamra> --kicad-cli <kicad-cli> --project <folder>

Both work on copies, so the project is only read.
"""

import argparse
import collections
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import urllib.request

from bridge import Tamra, check, digest, drawn, failures


def counted(violations):
    return collections.Counter((v["type"], v["description"]) for v in violations)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tamra", required=True)
    parser.add_argument("--kicad-cli", required=True)
    parser.add_argument("--project", required=True, type=pathlib.Path)
    options = parser.parse_args()
    work = pathlib.Path(tempfile.mkdtemp(prefix="tamra-checks-")).resolve()
    (work / "tmp").mkdir()
    own = {**os.environ, "TAMRA_VIEWERS_DIR": str(work / "viewers")}
    own.update(dict.fromkeys(("TMPDIR", "TEMP", "TMP"), str(work / "tmp")))
    original = digest(options.project)
    # A whole copy, with the project's libraries in it.
    whole = work / "whole"
    shutil.copytree(options.project, whole, ignore=shutil.ignore_patterns("~*.lck", ".git"))
    root = next(p.with_suffix("") for p in whole.glob("*.kicad_pro"))
    tamra = Tamra(options.tamra, options.project, own)
    try:
        view, _ = tamra.wait(drawn, 120)
        names = {s["id"] for s in view["schematic"]["items"]}
        for kind, args in (("schematic", ["sch", "erc"]), ("board", ["pcb", "drc", "--schematic-parity"])):
            check(f"{args[1]}: nothing is claimed before it ran", view[kind]["check"]["state"] == "notRun")
            source = f"{root}.kicad_{'sch' if kind == 'schematic' else 'pcb'}"
            report = work / f"{kind}.json"
            command = [options.kicad_cli, *args, "--format", "json", "--severity-all", "--output", str(report), source]
            subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
            said = json.loads(report.read_text(encoding="utf-8"))
            lists = [s["violations"] for s in said.get("sheets", [])]
            lists += [said.get(k, []) for k in ("violations", "unconnected_items", "schematic_parity")]
            expected = counted(v for one in lists for v in one)

            tamra.opener.open(urllib.request.Request(f"{tamra.address}/api/v1/checks/{kind}", method="POST"), timeout=10)
            after, seconds = tamra.wait(lambda v: v[kind]["check"]["state"] in ("done", "failed"), 600)
            result = after[kind]["check"]
            if result["state"] == "failed":
                check(f"{args[1]}: ran", False, result["message"])
                continue
            address = f"{tamra.address}/api/v1/details/{result['findings']}"
            found = json.load(tamra.opener.open(address, timeout=30))["findings"]
            got = collections.Counter((f["rule"], f["message"]) for f in found)
            differ = {"only Tamra": list((got - expected).items())[:5], "only KiCad": list((expected - got).items())[:5]}
            detail = f"{len(found)} findings, {result['errors']} errors, {seconds:.1f} s"
            check(f"{args[1]}: finds what KiCad finds", got == expected, detail if got == expected else f"{detail}; {differ}")
            check(f"{args[1]}: is of the design that is shown", result["current"])
            if kind == "schematic":
                check("erc: every finding is on a known sheet", {f["sheet"] for f in found} <= names)
        check("the project is untouched", digest(options.project) == original)
    finally:
        tamra.process.kill()
        tamra.process.wait(30)
        shutil.rmtree(work, ignore_errors=True)
    print(f"{len(failures)} failed" if failures else "all passed")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())
