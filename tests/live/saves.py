#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks that Tamra follows saved files, with real KiCad 11 and no bridge, on a copy.

    python3 tests/live/saves.py --tamra <tamra> --mcp <kicad-ai-mcp> --project <folder>

The project needs what bridge.py needs. KiCad itself saves the files here, driven by kicad-ai-mcp
with its viewer support off, so that Tamra only has the files to go by.
"""

import argparse
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

from bridge import Mcp, Tamra, assets, check, digest, drawn, failures, move


class Watch:
    """Every state of the view, as a browser would see it."""

    def __init__(self, tamra):
        self.tamra, self.seen, self.going = tamra, [], True
        self.thread = threading.Thread(target=self._run, daemon=True)
        self.thread.start()

    def _run(self):
        while self.going:
            self.seen.append(self.tamra.view())
            time.sleep(0.03)

    def end(self):
        self.going = False
        self.thread.join(10)
        return self.seen


def current(view, kind):
    return view[kind]["status"]["state"] == "ready" and view[kind]["update"]["state"] == "current"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tamra", required=True)
    parser.add_argument("--mcp", required=True)
    parser.add_argument("--project", required=True, type=pathlib.Path)
    options = parser.parse_args()

    work = pathlib.Path(tempfile.mkdtemp(prefix="tamra-saves-")).resolve()
    (work / "tmp").mkdir()
    env = {**os.environ, "TAMRA_VIEWERS_DIR": str(work / "viewers")}
    env.pop("THINGSVU_VIEWER", None)
    own = {**env, **dict.fromkeys(("TMPDIR", "TEMP", "TMP"), str(work / "tmp"))}
    original = digest(options.project)
    project = work / "project"
    shutil.copytree(options.project, project, ignore=shutil.ignore_patterns("~*.lck", ".git"))
    root = next(p.with_suffix("") for p in project.glob("*.kicad_pro"))
    board_file = pathlib.Path(f"{root}.kicad_pcb")
    started = []
    try:
        mcp = Mcp(options.mcp, env, viewer=False)
        started.append(mcp)
        # KiCad may write the files in its own format on the first save.
        sheets = mcp.call("session_open", schematic_path=f"{root}.kicad_sch")["session_id"]
        mcp.call("sch_save", session=sheets)
        tamra = Tamra(options.tamra, project, own)
        started.append(tamra)
        first, seconds = tamra.wait(drawn, 120)
        both = current(first, "schematic") and current(first, "board")
        check("the project is drawn", both, f"{seconds:.1f} s")

        def details(view, kind):
            return json.load(tamra.opener.open(f"{tamra.address}/api/v1/details/{view[kind]['details']}", timeout=10))

        held = details(first, "board")
        check("the board's properties are read", held["sizeMm"] and held["parts"], f"{len(held['parts'])} parts")
        count = sum(len(s["parts"]) for s in details(first, "schematic")["sheets"].values())
        check("the sheets' properties are read", count > 0, f"{count} parts")

        # KiCad saves the board.
        board = mcp.call("pcb_open", pcb_path=str(board_file))["session_id"]
        parts = mcp.call("pcb_list_footprints", session=board)["footprints"]
        part = next(p["reference"] for p in parts if not p["locked"] and p["reference"])
        move(mcp, board, part, 1.0, "saves-test-1")
        time.sleep(1)
        check("nothing shows before it is saved", tamra.view()["board"] == first["board"])
        mcp.call("pcb_save", session=board)
        after, seconds = tamra.wait(lambda v: current(v, "board") and v["board"]["snapshot"] != first["board"]["snapshot"])
        was, now = assets(first, "board"), assets(after, "board")
        changed = [i for i in now if now[i] != was.get(i)]
        check("a board saved by KiCad shows", bool(changed), f"{part}, {seconds:.1f} s; layers: {', '.join(changed)}")
        check("the sheets stay", after["schematic"] == first["schematic"])
        at = {p["id"]: p["atMm"][0] for p in details(first, "board")["parts"] if p["reference"] == part}
        to = {p["id"]: p["atMm"][0] for p in details(after, "board")["parts"] if p["reference"] == part}
        check("its position follows", all(abs(to[i] - at[i] - 1.0) < 0.001 for i in at), f"{at} to {to}")
        mcp.call("pcb_close", session=board)

        # KiCad saves a sheet below the first.
        listed = mcp.call("sch_list_symbols", session=sheets, sheet="all")
        listed = listed["symbols"] if isinstance(listed, dict) else listed
        symbol = next(s for s in listed if s["sheet_path"] != "/" and re.match(r"[RC]\d", s["reference"]))
        edits = [{"reference": symbol["reference"], "fields": {"Value": "TAMRA"}}]
        plan = mcp.call("sch_set_fields_plan", session=sheets, edits=edits)
        mcp.call("sch_apply_plan", session=sheets, plan_id=plan["plan_id"], confirm=True, idempotency_key="saves-test-2")
        mcp.call("sch_save", session=sheets)
        before = after
        after, seconds = tamra.wait(
            lambda v: current(v, "schematic") and assets(v, "schematic") != assets(before, "schematic")
        )
        old = assets(before, "schematic")
        changed = [i["name"] for i in after["schematic"]["items"] if i["asset"] != old[i["id"]]]
        check("a sheet saved by KiCad shows, and only that one", len(changed) == 1, f"{seconds:.1f} s; {changed}")
        check("the board stays", after["board"] == before["board"])
        mcp.call("session_close", session=sheets)

        # A slow save: the board arrives in pieces, with a stop halfway.
        whole = board_file.read_bytes()
        newer = whole.replace(b"(thickness 1.6)", b"(thickness 1.2)", 1)
        watch = Watch(tamra)
        with open(board_file, "wb") as f:
            for i in range(10):
                f.write(newer[i * len(newer) // 10 : (i + 1) * len(newer) // 10])
                f.flush()
                time.sleep(3 if i == 4 else 0.1)
        after, seconds = tamra.wait(
            lambda v: current(v, "board") and (newer == whole or v["board"]["snapshot"] != before["board"]["snapshot"])
        )
        seen = watch.end()
        snapshots = {v["board"]["snapshot"] for v in seen} - {before["board"]["snapshot"], after["board"]["snapshot"]}
        check("a slow save never shows half a file", not snapshots, f"{len(seen)} looks, shown {seconds:.1f} s after the end")
        ready = all(v["board"]["status"]["state"] == "ready" for v in seen)
        check("the last good drawing stays meanwhile", ready)
        stale = [v["board"]["update"].get("message") for v in seen if v["board"]["update"]["state"] == "stale"]
        check("and is marked as out of date", bool(stale), stale[0] if stale else "")
        check("the original project is untouched", digest(options.project) == original)
    finally:
        for p in started:
            if p.process.poll() is None:
                try:
                    p.end() if isinstance(p, Mcp) else p.process.kill()
                    p.process.wait(30)
                except (OSError, ValueError, subprocess.TimeoutExpired):
                    p.process.kill()
        shutil.rmtree(work, ignore_errors=True)
    print(f"{len(failures)} failed" if failures else "all passed")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())
