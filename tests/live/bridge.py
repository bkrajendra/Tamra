#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks the viewer bridge with real KiCad 11: tamra and kicad-ai-mcp together, on a copy.

    python3 tests/live/bridge.py --tamra <tamra> --mcp <kicad-ai-mcp> --project <folder>

The project needs a board with an unlocked footprint and a part on a sheet below the first. It is
copied to a temporary folder first, and only the copy is changed.
"""

import argparse
import hashlib
import http.cookiejar
import json
import os
import pathlib
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

failures = []


def check(what, ok, detail=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what}{f': {detail}' if detail else ''}", flush=True)
    if not ok:
        failures.append(what)


class Lines:
    """A process whose output lines are read in the background."""

    def __init__(self, command, env, stream):
        pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
        pipes[stream] = subprocess.PIPE
        self.process = subprocess.Popen(command, env=env, **pipes)
        self.lines = queue.Queue()
        threading.Thread(target=self._read, args=(getattr(self.process, stream),), daemon=True).start()

    def _read(self, stream):
        for line in stream:
            self.lines.put(line.decode("utf-8", "replace"))


class Tamra(Lines):
    def __init__(self, program, project, env):
        # Kept beside the test's other files, so that the copies it opens do not become the user's recent projects.
        env = {**env, "TAMRA_RECENT_FILE": str(pathlib.Path(env["TAMRA_VIEWERS_DIR"]).parent / "recent.json")}
        super().__init__([program, "serve", str(project)], env, "stderr")
        while not (found := re.search(r"(http://\S+?)/\?token=\S+", line := self.lines.get(timeout=30))):
            pass
        self.address = found.group(1)
        cookies = urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), cookies)
        self.opener.open(found.group(0), timeout=10).read()

    def view(self):
        return json.load(self.opener.open(f"{self.address}/api/v1/project", timeout=10))

    def wait(self, wanted, seconds=60):
        """The view once `wanted` holds, and how long that took."""
        start = time.monotonic()
        while time.monotonic() - start < seconds:
            view = self.view()
            if wanted(view):
                return view, time.monotonic() - start
            time.sleep(0.05)
        raise SystemExit(f"timed out; last view: {json.dumps(summary(view))}")


def summary(view):
    parts = {k: {f: view[k][f] for f in ("status", "update", "unsaved")} for k in ("schematic", "board")}
    return {**parts, "live": view["live"]}


class Mcp(Lines):
    def __init__(self, program, env, viewer=True):
        super().__init__([program, *(["--viewer"] if viewer else []), "--no-log-file"], env, "stdout")
        self.next = 0
        self.request(
            "initialize",
            {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "tamra-live-test", "version": "0"},
            },
        )
        self.write({"method": "notifications/initialized"})

    def write(self, message):
        self.process.stdin.write((json.dumps({"jsonrpc": "2.0", **message}) + "\n").encode())
        self.process.stdin.flush()

    def request(self, method, params):
        self.next += 1
        self.write({"id": self.next, "method": method, "params": params})
        while True:
            answer = json.loads(self.lines.get(timeout=300))
            if answer.get("id") == self.next:
                return answer

    def call(self, tool, **arguments):
        answer = self.request("tools/call", {"name": tool, "arguments": arguments})
        envelope = answer.get("result", {}).get("structuredContent")
        if not envelope or not envelope["ok"]:
            raise SystemExit(f"{tool} failed: {json.dumps(answer)[:1500]}")
        return envelope["result"]

    def end(self):
        """Closes its input, so that it stops the KiCad servers it started. Killed, it cannot."""
        self.process.stdin.close()
        self.process.wait(30)


def drawn(view):
    return all(view[k]["status"]["state"] in ("ready", "absent") for k in ("schematic", "board"))


def shows(kind, unsaved):
    return lambda v: v[kind]["unsaved"] is unsaved and v[kind]["update"]["state"] == "current"


def same(one, other, kind):
    """Whether a view shows the same. The names of the nets come after the drawings, with new details."""
    return all(one[kind][f] == other[kind][f] for f in one[kind] if f != "details")


def assets(view, kind):
    return {i["id"]: i["asset"] for i in view[kind]["items"]}


def digest(folder):
    kinds = (".kicad_pcb", ".kicad_sch", ".kicad_pro")
    return {f: hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(folder.rglob("*")) if f.suffix in kinds}


def move(mcp, board, reference, by, key):
    plan = mcp.call("pcb_move_plan", session=board, moves=[{"reference": reference, "dx_mm": by, "dy_mm": 0}])
    start = time.monotonic()
    applied = mcp.call("pcb_apply_plan", session=board, plan_id=plan["plan_id"], confirm=True, idempotency_key=key)
    return applied, time.monotonic() - start


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tamra", required=True)
    parser.add_argument("--mcp", required=True)
    parser.add_argument("--project", required=True, type=pathlib.Path)
    parser.add_argument("--keep", action="store_true", help="leave the temporary folder")
    options = parser.parse_args()

    work = pathlib.Path(tempfile.mkdtemp(prefix="tamra-live-")).resolve()
    env = {**os.environ, "TAMRA_VIEWERS_DIR": str(work / "viewers")}
    env.pop("THINGSVU_VIEWER", None)
    # What a stopped Tamra leaves behind goes with the folder.
    (work / "tmp").mkdir()
    own = {**env, **dict.fromkeys(("TMPDIR", "TEMP", "TMP"), str(work / "tmp"))}
    original = digest(options.project)
    project = work / "project"
    shutil.copytree(options.project, project, ignore=shutil.ignore_patterns("~*.lck", ".git"))
    root = next(p.with_suffix("") for p in project.glob("*.kicad_pro"))
    started = []
    try:
        tamra = Tamra(options.tamra, project, own)
        started.append(tamra)
        first, _ = tamra.wait(drawn, 120)
        mcp = Mcp(options.mcp, env)
        started.append(mcp)

        board = mcp.call("pcb_open", pcb_path=str(root) + ".kicad_pcb")["session_id"]
        _, seconds = tamra.wait(lambda v: v["live"]["connection"] == "connected", 20)
        check("the viewer attaches", True, f"{seconds:.1f} s after opening")
        parts = mcp.call("pcb_list_footprints", session=board)["footprints"]
        part = next(p["reference"] for p in parts if not p["locked"] and p["reference"])

        # An unsaved board edit.
        saved = digest(project)
        applied, took = move(mcp, board, part, 1.0, "live-test-1")
        check("the move is verified", applied.get("verified") is True, f"{part}, {took:.2f} s")
        moved, seconds = tamra.wait(shows("board", True))
        changed = [i for i, a in assets(moved, "board").items() if a != assets(first, "board").get(i)]
        check("an unsaved board edit shows", bool(changed), f"{seconds:.1f} s; layers redrawn: {', '.join(changed)}")
        check("the layers it does not touch stay", len(changed) < len(moved["board"]["items"]))
        check("the sheets stay", same(moved, first, "schematic"))
        check("the files are not written", digest(project) == saved)
        activity = moved["live"]["activity"][0]
        check("it is listed", (activity["status"], activity["kept"]) == ("verified", "unsaved"), activity["summary"])
        mcp.call("pcb_save", session=board)
        after, seconds = tamra.wait(shows("board", False))
        kept = after["live"]["activity"][0]["kept"]
        check("saving is noticed", kept == "saved", f"{seconds:.1f} s")
        check("the drawing is the same once saved", assets(after, "board") == assets(moved, "board"))

        # A viewer that dies during an apply.
        plan = mcp.call("pcb_move_plan", session=board, moves=[{"reference": part, "dx_mm": -1.0, "dy_mm": 0}])
        threading.Timer(0.05, tamra.process.kill).start()
        start = time.monotonic()
        applied = mcp.call(
            "pcb_apply_plan", session=board, plan_id=plan["plan_id"], confirm=True, idempotency_key="live-test-2"
        )
        check(
            "stopping the viewer midway changes nothing",
            applied.get("verified") is True,
            f"{time.monotonic() - start:.2f} s, against {took:.2f} s before",
        )
        tamra.process.wait()
        tamra = Tamra(options.tamra, project, own)
        started.append(tamra)
        tamra.wait(shows("board", True), 60)
        check("a viewer started later gets the unsaved board", True)
        mcp.call("pcb_close", session=board, discard_unsaved=True)
        back, _ = tamra.wait(lambda v: shows("board", False)(v) and drawn(v))
        check("dropped changes go away", assets(back, "board") == assets(after, "board"))

        # A sheet below the first. KiCad may write the files in its own format on the first save, and
        # refuses the edit while they are not saved.
        sheets = mcp.call("session_open", schematic_path=str(root) + ".kicad_sch")["session_id"]
        mcp.call("sch_save", session=sheets)
        # Started now, it draws the files as KiCad wrote them, and is told of the edit without waiting to be found.
        tamra.process.kill()
        tamra.process.wait()
        tamra = Tamra(options.tamra, project, own)
        started.append(tamra)
        before = assets(tamra.wait(drawn, 120)[0], "schematic")
        listed = mcp.call("sch_list_symbols", session=sheets, sheet="all")
        listed = listed["symbols"] if isinstance(listed, dict) else listed
        part = next(s for s in listed if s["sheet_path"] != "/" and re.match(r"[RC]\d", s["reference"]))
        edits = [{"reference": part["reference"], "fields": {"Value": "TAMRA"}}]
        plan = mcp.call("sch_set_fields_plan", session=sheets, edits=edits)
        mcp.call(
            "sch_apply_plan", session=sheets, plan_id=plan["plan_id"], confirm=True, idempotency_key="live-test-4"
        )
        mcp.call("sch_save", session=sheets)
        after, seconds = tamra.wait(lambda v: shows("schematic", False)(v) and assets(v, "schematic") != before)
        changed = [i["name"] for i in after["schematic"]["items"] if i["asset"] != before[i["id"]]]
        detail = f"{seconds:.1f} s; redrawn: {', '.join(changed)}"
        check("an edit of a lower sheet shows, and only there", len(changed) == 1, detail)
        mcp.call("session_close", session=sheets)

        # The first sheet shows before saving.
        small = work / "small"
        small.mkdir()
        sheet = small / "small.kicad_sch"
        demo = mcp.call("session_open", schematic_path=str(sheet), create=True)["session_id"]
        mcp.call("sch_create_demo_circuit", session=demo, apply=True, confirm=True, idempotency_key="live-test-3")
        mcp.call("sch_save", session=demo)
        tamra = Tamra(options.tamra, sheet, own)
        started.append(tamra)
        first, _ = tamra.wait(lambda v: drawn(v) and v["live"]["connection"] == "connected")
        saved = digest(small)
        mcp.call("sch_set_field", session=demo, symbol="R1", field="value", text="4k7", confirm=True)
        after, seconds = tamra.wait(shows("schematic", True))
        differs = assets(after, "schematic") != assets(first, "schematic")
        check("an unsaved edit of the first sheet shows", differs and digest(small) == saved, f"{seconds:.1f} s")

        mcp.end()
        tamra.wait(lambda v: v["live"]["connection"] == "none" and shows("schematic", False)(v))
        check("the viewer returns to the files when the server ends", True)
        check("the original project is untouched", digest(options.project) == original)
    finally:
        for p in started:
            if p.process.poll() is None:
                try:
                    p.end() if isinstance(p, Mcp) else p.process.kill()
                    p.process.wait(30)
                except (OSError, ValueError, subprocess.TimeoutExpired):
                    p.process.kill()
        if options.keep:
            print(f"kept {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)
    print(f"{len(failures)} failed" if failures else "all passed")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())
