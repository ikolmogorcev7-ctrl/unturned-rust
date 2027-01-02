"""Cross a real region seam with a late missing or damaged file on loopback."""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
import time

import group_regions as region
import group_resume as qa
from group_resume import check


def fixture(root):
    region.inputs(root)
    index = root / "index.json"
    manifest = json.loads(index.read_bytes())
    key = dict(x=35, y=32)
    path = root / "35-32.json"
    body = json.dumps(dict(schema=1, key=key, colliders=[])).encode()
    path.write_bytes(body)
    manifest["regions"].append(dict(key=key, sha256=list(hashlib.sha256(body).digest())))
    index.write_bytes(json.dumps(manifest).encode())
    return path


def launch(host, root, group, slot, start, end, fault=None, interval=600):
    command = [host, "--rules", root / "rules.json", "--regions", root / "index.json",
               "--ticks", str(end - start), "--workers", "1", "--checkpoint", slot,
               "--checkpoint-interval", str(interval)]
    if start:
        command += ["--resume", slot]
    with qa.seats(set()) as pairs:
        # Single player drives the same route as the second seat in a group.
        flags = qa.endpoints(pairs, region.ORDER)
        if not group:
            flags = flags[:4]
            pairs = pairs[:1]
        with qa.child([*command, *flags]) as (proc, output):
            deadline = time.monotonic() + 10
            guest = {region.GUEST: pairs[-1]}
            now = start
            if fault:
                frame = qa.receive(guest, now + 1, end, deadline, proc)[region.GUEST]
                now = qa.number(frame["tick"])
                check(now < 21, "too late to change the file before lookahead")
                fault()
            if end > 20:
                # A rejected tick must not be published. Require the previous one.
                last = end if not fault else end - 1
                _, final = region.drive(guest, proc, deadline, now, last)
                check(final[region.GUEST]["tick"] == last, "incomplete approach")
            proc.wait(timeout=qa.remaining(deadline))
    return proc.returncode, output["stdout"], output["stderr"].decode("utf8", errors="replace")


def exercise(host, group, missing):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        cell = fixture(root)
        correct = cell.read_bytes()
        slot = root / "save.json"
        status, out, err = launch(host, root, group, slot, 0, 12)
        check(status == 0 and out, err)
        original = slot.read_bytes()

        def inject():
            if missing:
                cell.rename(root / "hidden")
            else:
                cell.write_bytes(correct + b" ")

        status, out, err = launch(host, root, group, slot, 12, 35, inject)
        check(slot.read_bytes() == original, "published after a rejected step")
        check(status == 1 and not out, f"unexpected status {status}, stdout {out!r}")
        for required in ("Tick 35", "35-32.json", "Region IO Stats { reads: 2,",
                         "Region worker Work { requests: 2, failures: 1, attempted_files: 3,",
                         "read_files: 2," if missing else "read_files: 3,",
                         "NotFound" if missing else "bad region digest"):
            check(required in err, f"missing {required!r} in {err}")
        cell.write_bytes(correct)
        status, out, err = launch(host, root, group, slot, 12, 35)
        check(status == 0 and out, err)
        restored = json.loads(slot.read_bytes())["session"]["state"]
        game = restored["game"] if group else restored
        check(game["world"]["tick"] == 35, "retry did not publish tick 35")
        return {"players": 2 if group else 1, "fault": "missing" if missing else "digest",
                "last_good": 34, "rejected": 35, "retry": 35}


def overlapping_checkpoint(host, group, occupied):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        cell = fixture(root)
        slot = root / "save.json"
        other = b"occupied by a different file"

        def interrupt():
            cell.rename(root / "hidden")
            if occupied:
                with slot.open("xb") as stream:
                    stream.write(other)

        status, out, err = launch(host, root, group, slot, 0, 35, interrupt, interval=30)
        check(status == 1 and not out, f"unexpected status {status}, stdout {out!r}")
        for required in ("Tick 35", "NotFound", "35-32.json", "failures: 1"):
            check(required in err, f"missing {required!r} in {err}")
        if occupied:
            check(slot.read_bytes() == other, "overwrote the concurrent file")
        else:
            image = json.loads(slot.read_bytes())["session"]["state"]
            game = image["game"] if group else image
            check(game["world"]["tick"] == 30, "last complete checkpoint was lost")
        check(("Previous checkpoint failed:" in err) == occupied,
              f"incorrect checkpoint diagnostic in {err}")
        return {"players": 2 if group else 1, "checkpoint": "occupied" if occupied else 30,
                "rejected": 35, "diagnostics": 2 if occupied else 1}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", type=Path)
    parser.add_argument("--overlap", action="store_true",
                        help="fail a step after the interval writer has started")
    args = parser.parse_args()
    exe = args.host.resolve(strict=True)
    case = overlapping_checkpoint if args.overlap else exercise
    print(json.dumps([case(exe, g, m) for g in (False, True) for m in (False, True)]))
