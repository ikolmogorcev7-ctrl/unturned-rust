"""Exercise the headless binary with a numeric map and an actual loopback peer.

No assets, GPU, fixed port or existing save required. Run against a release host.
"""
import argparse
import hashlib
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def profile(n):
    def spawn(i):
        # The first item is within reach. Other items fall outside the pickup volume.
        pos = [0, 0.82, -2] if not i else [6 + i % 128, 2 + i % 10, i // 128]
        return dict(kind=13, position=pos, yaw=0, quality=47, fill_percent=62)
    shape = dict(half=[0.18]*3, center=[0, 0.18, 0], pivot=[0]*3, height=0.18)
    return dict(schema=1, hands=dict(page=2, size=[5, 3]), nearby=dict(page=8, size=[8, 16]),
                catalog=[dict(definition=dict(id=13, size=[1, 1]), usable=True,
                              equip_ticks=11, ground=shape)],
                items=[], shortcuts=[None]*8, spawns=[spawn(i) for i in range(n)])


def run(command, *args):
    return json.loads(subprocess.check_output([*command, *args], timeout=300))


def loopback(command, journal):
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as peer:
        peer.bind(("127.0.0.1", 0))
        peer.settimeout(8)
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as reserve:
            reserve.bind(("127.0.0.1", 0))
            server = reserve.getsockname()
        args = [*command, "--peer", f"127.0.0.1:{peer.getsockname()[1]}",
                "--listen", f"127.0.0.1:{server[1]}", "--ticks", "155",
                "--checkpoint", journal]
        with subprocess.Popen(args, stdout=subprocess.PIPE) as proc:
            try:
                def receive(min_tick):
                    while True:
                        packet, sender = peer.recvfrom(1500)
                        assert len(packet) <= 1200 and sender == server
                        frame = json.loads(packet)
                        assert frame["version"] == 1
                        if frame["snapshot"]["tick"] >= min_tick:
                            return frame["snapshot"]

                state = receive(1)
                item = state["ground"]["sample"]
                revision = state["revision"]
                assert item["quality"] == 47 and item["fill_percent"] == 62
                for action, rev, ok, count, earliest in [
                    ("nearby", 0, True, 0, 1), ("nearby", 0, False, 0, 10),
                    ("drop", 1, True, 1, 20), ("nearby", 2, True, 0, 120)
                ]:
                    state = receive(max(earliest, state["tick"] + 1))
                    before = state["revision"]
                    tick = state["tick"] + 5
                    ground = dict(id=item["id"], revision=revision+rev, action=action)
                    data = json.dumps(dict(version=1, tick=tick, command=dict(ground=ground))).encode()
                    for _ in range(2):
                        peer.sendto(data, server)
                    state = receive(tick)
                    result = state["ground"]
                    assert result["last_request"] == [tick, item["id"], ok], state
                    assert result["count"] == count and state["revision"] == before+int(ok), state
                    if count:
                        assert all(result["sample"][k] == item[k] for k in ("id", "kind", "quality", "fill_percent"))
                final = json.loads(proc.communicate(timeout=10)[0])
                assert proc.returncode == 0 and final["tick"] == 155
            finally:
                if proc.poll() is None:
                    proc.kill()
    resumed = [run(command, "--resume", journal, "--workers", str(w), "--ticks", "1")
               for w in [1, 2, 4, 8]]
    assert all(s == resumed[0] for s in resumed)
    assert resumed[0]["revision"] == revision + 3 and resumed[0]["ground"] == final["ground"]
    return dict(ticks=final["tick"], commands=4, replay=resumed[0]["tick"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", type=Path)
    parser.add_argument("--ticks", type=int, default=216000)
    parser.add_argument("--items", type=int, default=4096)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        path = Path(temp) / "rules.json"
        command = [args.host.resolve(strict=True), "--rules", path]
        path.write_text(json.dumps(profile(1)), encoding="utf-8")
        result = loopback(command, Path(temp) / "session.json")
        path.write_text(json.dumps(profile(args.items)), encoding="utf-8")
        reference = None
        delays = {}
        for workers in [1, 2, 4, 8]:
            start = time.perf_counter()
            snap = run(command, "--workers", str(workers), "--ticks", str(args.ticks))
            delays[workers] = round(time.perf_counter()-start, 4)
            assert snap["ground"]["count"] == args.items and snap["tick"] == args.ticks
            if reference is None:
                reference = snap
            assert snap == reference
        print(json.dumps(dict(loopback=result, items=args.items, ticks=args.ticks, seconds=delays,
                              snapshot_sha256=hashlib.sha256(json.dumps(reference).encode()).hexdigest())))


if __name__ == "__main__":
    main()
