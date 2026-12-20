"""Generate a local dependency inventory from one or more locked Cargo metadata dumps."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import tomllib


def inventory(manifest: Path, metadata: Path) -> list[dict]:
    lock = tomllib.loads(manifest.read_text(encoding="utf-8"))
    locked = {(p["name"], p["version"], p["source"]): p["checksum"]
              for p in lock["package"] if "source" in p}
    graph = json.loads(metadata.read_text(encoding="utf-8-sig"))
    result = []
    for package in graph["packages"]:
        source = package["source"]
        if not source:
            continue
        key = (package["name"], package["version"], source)
        root = Path(package["manifest_path"]).resolve(strict=True).parent
        license_file = package.get("license_file")
        if not package["license"] and not license_file:
            raise ValueError(f"No license declaration for {key}")
        names = {p.name for p in root.iterdir()
                 if p.is_file() and p.name.upper().startswith(("LICENSE", "COPYING", "NOTICE"))}
        if license_file:
            names.add(license_file)
        files = {}
        for name in sorted(names):
            p = (root / name).resolve(strict=True)
            relative = p.relative_to(root).as_posix()
            files[relative] = hashlib.sha256(p.read_bytes()).hexdigest()
        result.append(dict(name=key[0], version=key[1], source=source,
                           checksum=locked.pop(key), license=package["license"],
                           repository=package["repository"], notices=files))
    if locked:
        raise ValueError(f"Unaccounted registry packages: {sorted(locked)}")
    return sorted(result, key=lambda p: (p["name"], p["version"], p["source"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lock", type=Path)
    parser.add_argument("metadata", type=Path)
    args = parser.parse_args()
    print(json.dumps(inventory(args.lock, args.metadata), indent=2, sort_keys=True))
