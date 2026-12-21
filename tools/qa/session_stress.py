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


WIRE_VERSION = 2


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
                        assert frame["version"] == WIRE_VERSION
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
                    data = json.dumps(dict(version=WIRE_VERSION, tick=tick, command=dict(ground=ground))).encode()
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


def competition(command, players=8):
    """Simultaneous requests in reverse order, discarded replies and replayed inputs."""
    from contextlib import ExitStack
    with ExitStack() as stack:
        def bind():
            peer = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
            peer.bind(("127.0.0.1", 0))
            peer.settimeout(8)
            return peer

        peers = [bind() for _ in range(players)]
        pins = [bind() for _ in peers]
        addresses = [s.getsockname() for s in pins]
        args = [*command, "--ticks", "170", "--workers", "4"]
        for i, peer in enumerate(peers):
            local = "127.0.0.1:%s" % addresses[i][1]
            remote = "127.0.0.1:%s" % peer.getsockname()[1]
            args += ["--extra-seat", local + "=" + remote] if i else ["--listen", local, "--peer", remote]
        for s in pins:
            s.close()

        def read(i, minimum):
            while True:
                data, source = peers[i].recvfrom(1500)
                assert len(data) <= 1200 and source == addresses[i]
                doc = json.loads(data)
                assert doc["version"] == WIRE_VERSION
                if doc["snapshot"]["tick"] >= minimum:
                    return doc["snapshot"]

        with subprocess.Popen(args, stdout=subprocess.PIPE) as proc:
            try:
                states = [read(i, 1) for i in range(players)]
                item = states[0]["ground"]["sample"]
                revision = [s["revision"] for s in states]
                packets = []
                for action, earliest, winner in [("nearby", 2, 0), ("drop", 17, 0),
                                                  ("nearby", 125, players-1)]:
                    states = [read(i, earliest) for i in range(players)]
                    tick = max(s["tick"] for s in states)+6
                    for i in reversed(range(players)):
                        for old in packets[-1:]:
                            peers[i].sendto(old, addresses[i])
                        if action == "nearby" and winner and i != winner:
                            continue
                        ground = dict(id=item["id"], revision=revision[i], action=action)
                        data = json.dumps(dict(version=WIRE_VERSION, tick=tick, command=dict(ground=ground))).encode()
                        for _ in range(2):
                            peers[i].sendto(data, addresses[i])
                    packets.append(data)
                    revision[winner] += 1
                    # Discard the first two ticks. The third carries the same change.
                    for i in range(players):
                        frame = read(i, tick+2)
                        result = frame["ground"]
                        assert frame["revision"] == revision[i], frame
                        assert result["count"] == int(action == "drop")
                        if not winner or i == winner:
                            assert result["last_request"] == [tick, item["id"], i == winner], frame
                        changed, state = result["change"]
                        assert changed == item["id"]
                        if action == "drop":
                            assert all(state[k] == item[k] for k in ("kind","quality","fill_percent"))
                        else:
                            assert state is None
                final = json.loads(proc.communicate(timeout=10)[0])
                assert proc.returncode == 0 and [s["revision"] for s in final] == revision
                assert all(s["tick"] == 170 for s in final)
            finally:
                if proc.poll() is None:
                    proc.kill()
        return dict(players=players, transfers=3, ticks=170, revisions=revision)


def main():
    if not __debug__:
        raise SystemExit("session_stress requires assertions. Disable -O and PYTHONOPTIMIZE.")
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
        seats = competition(command)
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
        print(json.dumps(dict(loopback=result, competition=seats, items=args.items, ticks=args.ticks, seconds=delays,
                              snapshot_sha256=hashlib.sha256(json.dumps(reference).encode()).hexdigest())))


if __name__ == "__main__":
    main()
