"""Check a two-player save, reversed reconnect and interrupted checkpoint on loopback."""
import argparse
from contextlib import contextmanager, ExitStack
from copy import deepcopy
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import select
import socket
import subprocess
import tempfile
import threading
import time

from session_stress import profile, WIRE_VERSION


FIRST, GUEST = ORDER = (500, 101)
REVERSED = ORDER[::-1]
LOOPBACK = "127.0.0.1"
LIMIT = 64 * 1024  # per pipe, two seats and no game log
SLOT_LIMIT = 1024 * 1024  # one item, two players, no region data
INTERVAL = 160  # start the periodic run on a multiple of the interval
LEAD = 6  # protocol::WINDOW is eight ticks
SETTLE = 108  # allow the drop to settle as in session_stress.competition


def check(ok, message):
    if not ok:
        raise ValueError(message)


def number(value):
    check(type(value) is int and value >= 0, "expected a nonnegative integer")
    return value


def identity(item):
    return {key: number(item[key]) for key in ("id", "kind", "quality", "fill_percent", "water")}


@dataclass
class Expected:
    item: dict
    revisions: dict
    receipts: dict
    owner: int | None = None

    @classmethod
    def initial(cls, frames):
        item = identity(frames[FIRST]["ground"]["sample"])
        spawn = dict(id=item["id"], kind=13, quality=47, fill_percent=62, water=0)
        check(item["id"] > 0 and item == spawn, "unexpected spawn")
        return cls(item, {p: number(frames[p]["revision"]) for p in ORDER}, dict.fromkeys(ORDER))

    def action(self, tick, senders, winner, owner):
        for player in senders:
            self.receipts[player] = [tick, self.item["id"], player == winner]
        self.revisions[winner] += 1
        self.owner = owner

    def receipt(self, player, ack):
        if ack is not None:
            check(isinstance(ack, list) and len(ack) == 3 and type(ack[2]) is bool, "invalid response")
            number(ack[0])
            number(ack[1])
        check(ack == self.receipts[player], f"wrong receipt for ID {player}")

    def snapshot(self, player, frame):
        check(number(frame["revision"]) == self.revisions[player], f"revision for ID {player}")
        ground = frame["ground"]
        self.receipt(player, ground["last_request"])
        check(number(ground["count"]) == int(self.owner is None), "ground count")
        sample = ground["sample"]
        if self.owner is None:
            check(identity(sample) == self.item, "changed ground item")
        else:
            check(sample is None, "carried item still on ground")

    def saved(self, state, tick):
        game = state["game"]
        check(number(game["world"]["tick"]) == tick, f"expected absolute tick {tick}")
        guests = state["guests"]
        check(number(state["first"]) == FIRST and [number(g["id"]) for g in guests] == [GUEST],
              "saved player order")
        for player, seat in ((FIRST, game), (GUEST, guests[0])):
            self.receipt(player, seat["ack"])
            kit = seat["kit"]
            revision = number(kit["revision"]) - number(kit["projection"])
            check(revision == self.revisions[player], f"saved revision for ID {player}")
            # Roster unprojects Nearby and returns the shared table to seat zero.
            for bucket, page, present in (("distant", 8, player == FIRST and self.owner is None),
                                          ("items", 2, player == self.owner)):
                items = kit[bucket]
                check(isinstance(items, list) and len(items) == int(present),
                      f"wrong item count for ID {player} in {bucket}")
                if present:
                    check(identity(items[0]) == self.item and items[0]["place"]["page"] == page,
                          f"wrong item for ID {player} in {bucket}")
        bodies = [number(m["id"]) for k in ("active", "pending", "sleeping")
                  for m in game["physics"][k]]
        check(bodies == ([self.item["id"]] if self.owner is None else []), "wrong physical copies")


def read_slot(path):
    with path.open("rb") as stream:
        raw = stream.read(SLOT_LIMIT + 1)
    check(len(raw) <= SLOT_LIMIT, "slot too large")
    return raw


def verify_slot(raw, rules, expected, tick):
    # save_json publishes compact serde_json. Hash its actual nested bytes:
    # re-encoding f32 values in Python can change their spelling.
    doc = json.loads(raw)
    session = doc["session"]
    head, tail = b'{"session":', b',"sha256":'
    body, separator, _ = raw[len(head):].rpartition(tail)
    check(raw.startswith(head) and separator and hashlib.sha256(body).hexdigest() == doc["sha256"],
          "slot checksum")
    check(session["schema"] == 5 and session["rules"] == list(rules), "schema or rules")
    expected.saved(session["state"], tick)


def check_final(stdout, frames, tick):
    final = json.loads(stdout)
    check(isinstance(final, list) and len(final) == len(ORDER), "expected two final snapshots")
    for player, snap in zip(ORDER, final):
        check(number(snap["tick"]) == tick and snap == frames[player],
              f"final stdout/UDP mismatch for ID {player}")


def check_rejection(status, out, err, before, after):
    check(before == after, "rejected resume changed its input")
    check(status == 1 and not out.strip() and b"group player ids do not match" in err,
          f"expected a group ID rejection, got {status}: {err[:250]!r}")


def remaining(deadline):
    seconds = deadline - time.monotonic()
    if seconds <= 0:
        raise TimeoutError("group host deadline")
    return seconds


@contextmanager
def child(args):
    """Bound both pipes even on failure. Only this Popen handle can be stopped."""
    proc = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE)
    pipes = []
    output = {}

    def drain(name, stream):
        with stream:
            output[name] = stream.read(LIMIT + 1)

    try:
        for name in ("stdout", "stderr"):
            reader = threading.Thread(target=drain, args=(name, getattr(proc, name)), daemon=True)
            reader.start()
            pipes.append(reader)
        yield proc, output
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=3)
        for reader in pipes:
            reader.join(timeout=2)
        check(len(output) == 2 and all(len(data) <= LIMIT for data in output.values()),
              "host output unavailable or too large")


@contextmanager
def seats(avoid=()):
    """Keep distinct client sockets, reserve distinct server ports until launch."""
    with ExitStack() as stack:
        def bind():
            # An ephemeral port can be recycled immediately after the previous run.
            for _ in range(len(avoid) + 1):
                peer = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
                peer.bind((LOOPBACK, 0))
                peer.settimeout(0.25)
                if peer.getsockname() not in avoid:
                    return peer
            raise ValueError("could not reserve a fresh port")

        peers = [bind(), bind()]
        pins = [bind(), bind()]
        pairs = [(peer, pin.getsockname()) for peer, pin in zip(peers, pins)]
        for pin in pins:
            pin.close()
        yield pairs


def addresses(pairs, order):
    return {p: (server, peer.getsockname()) for p, (peer, server) in zip(order, pairs)}


def check_move(before, after):
    for player in ORDER:
        old_server, old_peer = before[player]
        server, peer = after[player]
        check(server != old_server and peer != old_peer, f"endpoint reused for ID {player}")


def endpoints(pairs, ids):
    def address(addr):
        return f"{LOOPBACK}:{addr[1]}"

    args = []
    for index, ((peer, server), player) in enumerate(zip(pairs, ids)):
        local, remote = address(server), address(peer.getsockname())
        args += ["--extra-seat", f"{local}={remote}"] if index else ["--listen", local, "--peer", remote]
        args += ["--player-id", str(player)]
    return args


def receive(pairs, minimum, maximum, deadline, proc):
    # Drain both ports together. Waiting for the first player's final tick
    # before reading the other socket can overflow a small UDP receive buffer.
    waiting = {peer: (p, server) for p, (peer, server) in pairs.items()}
    frames = {}
    while waiting:
        ready, _, _ = select.select(list(waiting), [], [], min(0.25, remaining(deadline)))
        if not ready and proc.poll() is not None:
            raise ValueError(f"host exited before UDP tick {minimum}")
        for peer in ready:
            player, server = waiting[peer]
            data, sender = peer.recvfrom(1201)
            check(sender == server and len(data) <= 1200, "unexpected UDP source or size")
            packet = json.loads(data)
            check(number(packet["version"]) == WIRE_VERSION == 2, "wire version")
            frame = packet["snapshot"]
            tick = number(frame["tick"])
            check(tick <= maximum, "UDP tick past end")
            if tick >= minimum:
                frames[player] = frame
                del waiting[peer]
    return frames


def issue(pairs, expected, frames, action, senders, winner, before):
    # The host accepts the next eight ticks. Give both datagrams the same tick.
    tick = max(frame["tick"] for frame in frames.values()) + LEAD
    check(tick < before, f"missed command window before tick {before}")
    for player in senders:
        peer, server = pairs[player]
        ground = dict(id=expected.item["id"], revision=expected.revisions[player], action=action)
        packet = dict(version=WIRE_VERSION, tick=tick, command=dict(ground=ground))
        peer.sendto(json.dumps(packet).encode(), server)
    expected.action(tick, senders, winner, None if action == "drop" else winner)
    return tick


def published(path, proc, deadline):
    # Only the destination name counts. A writer's temporary file is not a slot.
    while True:
        check(proc.poll() is None, "producer exited before interruption")
        try:
            return read_slot(path)
        except FileNotFoundError:
            time.sleep(min(0.02, remaining(deadline)))


def play(command, pairs, order, start, steps, path, digest, expected=None, *,
         resume=None, contest=False, interrupt=False):
    end = start + steps
    args = [*command, *endpoints(pairs, order), "--ticks", str(steps)]
    if resume:
        args += ["--resume", resume]
    if interrupt:
        args += ["--checkpoint", path, "--checkpoint-interval", str(INTERVAL)]
        check(not path.exists(), "checkpoint must start absent")
    else:
        args += ["--save", path]
    by_id = dict(zip(order, pairs))
    deadline = time.monotonic() + 10

    def read(minimum):
        frames = receive(by_id, minimum, end, deadline, proc)
        if expected is not None:
            for p in ORDER:
                expected.snapshot(p, frames[p])
        return frames

    with child(args) as (proc, output):
        frames = read(start + 1)
        if expected is None:
            expected = Expected.initial(frames)
            for p in ORDER:
                expected.snapshot(p, frames[p])
        if contest:
            # Send in CLI order in both runs. The saved first ID must always win.
            tick = issue(by_id, expected, frames, "nearby", order, FIRST, end)
            read(tick)
        if interrupt:
            drop = issue(by_id, expected, frames, "drop", (FIRST,), FIRST,
                         start + INTERVAL - SETTLE - LEAD)
            read(drop)
            # Let the thrown item settle before trying to take it from Nearby.
            frames = read(drop + SETTLE)
            pickup = issue(by_id, expected, frames, "nearby", (GUEST,), GUEST, start + INTERVAL)
            read(pickup)
            raw = published(path, proc, deadline)
            verify_slot(raw, digest, expected, start + INTERVAL)
            check(proc.poll() is None, "producer already finished")
            proc.kill()
        else:
            frames = read(end)
        proc.wait(timeout=remaining(deadline))

    if interrupt:
        check(proc.returncode != 0 and not output["stdout"], "normal exit instead of interruption")
        check(read_slot(path) == raw, "publication changed before stop")
    else:
        check(proc.returncode == 0, f"host failed: {output['stderr'][:250]!r}")
        check_final(output["stdout"], frames, end)
        verify_slot(read_slot(path), digest, expected, end)
    return expected


def reject(command, path, ids):
    before = read_slot(path)
    with seats() as pairs:
        args = [*command, *endpoints(pairs, ids), "--ticks", "1",
                "--resume", path, "--checkpoint", path]
        with child(args) as (proc, output):
            proc.wait(timeout=5)
    check_rejection(proc.returncode, output["stdout"], output["stderr"], before, read_slot(path))


def exercise(host):
    with tempfile.TemporaryDirectory(prefix="group-resume-") as temp:
        root = Path(temp)
        rules = root / "rules.json"
        data = json.dumps(profile(1)).encode()
        digest = hashlib.sha256(data).digest()
        rules.write_bytes(data)
        command = [*host, "--rules", rules, "--workers", "1"]
        initial, won = root / "new.json", root / "claimed.json"
        checkpoint, final = root / "periodic.json", root / "restored.json"
        with seats() as pairs:
            expected = play(command, pairs, ORDER, 0, 20, initial, digest)
            baseline = read_slot(initial)
            control = deepcopy(expected)
            original = addresses(pairs, ORDER)
            used = {addr for pair in original.values() for addr in pair}
            # Reverse only IDs. Reversing pairs as well would preserve both bindings.
            check_move(original, addresses(pairs, REVERSED))
            play(command, pairs, REVERSED, 20, INTERVAL - 20, won, digest,
                 expected, resume=initial, contest=True)
        claim = expected.receipts[FIRST][0]
        winner = expected.owner
        check(read_slot(initial) == baseline, "contest changed its input")
        with seats(used) as pairs:
            other = addresses(pairs, ORDER)
            check_move(original, other)
            used.update(addr for pair in other.values() for addr in pair)
            play(command, pairs, ORDER, 20, 40, root / "control.json", digest,
                 control, resume=initial, contest=True)
        check(read_slot(initial) == baseline, "control changed its input")
        reject(command, won, (FIRST, 999))
        reject(command, won, (FIRST, FIRST))
        with seats(used) as pairs:
            producer = addresses(pairs, REVERSED)
            used.update(addr for pair in producer.values() for addr in pair)
            play(command, pairs, REVERSED, INTERVAL, 4 * INTERVAL, checkpoint, digest,
                 expected, resume=won, interrupt=True)
        last = read_slot(checkpoint)
        with seats(used) as pairs:
            check_move(producer, addresses(pairs, REVERSED))
            play(command, pairs, REVERSED, 2 * INTERVAL, 12, final, digest,
                 expected, resume=checkpoint)
        check(read_slot(checkpoint) == last, "read-only recovery changed the checkpoint")
        # sha256 originally described the last periodic file. Keep its meaning
        # for existing readers and name both files explicitly in new reports.
        checkpoint_sha256 = hashlib.sha256(last).hexdigest()
        recovered_sha256 = hashlib.sha256(read_slot(final)).hexdigest()
        return dict(players=ORDER, item=expected.item["id"], claim_tick=claim, winner=winner,
                    control_tick=control.receipts[FIRST][0], control_winner=control.owner,
                    drop_tick=expected.receipts[FIRST][0], pickup_tick=expected.receipts[GUEST][0],
                    owner=expected.owner, rejected=2, checkpoint=2 * INTERVAL,
                    recovered=2 * INTERVAL + 12, sha256=checkpoint_sha256,
                    checkpoint_sha256=checkpoint_sha256, recovered_sha256=recovered_sha256)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", type=Path)
    try:
        print(json.dumps(exercise([parser.parse_args().host.resolve(strict=True)])))
    except (OSError, ValueError, KeyError, IndexError, TypeError, subprocess.SubprocessError) as error:
        parser.exit(1, f"group resume failed: {str(error)[:400]}\n")
