"""Generate an authored world preview and print its trusted test keys.

Omit the output directory to reproduce the keys without touching the files.
For the two-mesh pair, use a fresh directory per selected ordinal.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path

import surface_fixture
import walker_fixture


def generate(rig, ordinal, output):
    if ordinal not in (0, 1) or (rig == "walker" and ordinal != 0):
        raise ValueError(f"{rig} has no mesh at ordinal {ordinal}")

    surface = surface_fixture.generate(rig, output)
    keys = dict(generation=surface["generation"],
                colour_sha256=surface["colour_sha256"],
                image_sha256=surface["image_sha256"][ordinal])

    def emit(name, data):
        # Pin the very same bytes on all platforms, including Windows.
        payload = json.dumps(data).encode("utf-8")
        if output is not None:
            with (output / f"{name}.json").open("xb") as stream:
                stream.write(payload)
        keys[f"{name}_sha256"] = sha256(payload).hexdigest()

    if rig == "walker":
        idle, walk = walker_fixture.clips(keys["generation"])
        emit("idle", idle)
        emit("walk", walk)
    emit("preview", dict(schema=1, root=0, skin_ordinal=ordinal, **keys))
    return keys


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rig", choices=("pair", "walker"), required=True)
    parser.add_argument("--ordinal", type=int, choices=(0, 1), required=True)
    parser.add_argument("output", nargs="?", type=Path, help="New output directory")
    args = parser.parse_args()
    try:
        print(json.dumps(generate(args.rig, args.ordinal, args.output)))
    except (OSError, ValueError) as error:
        parser.error(str(error))
