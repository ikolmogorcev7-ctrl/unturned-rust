"""Check native-engine's normal dependency closure in Cargo metadata v1."""
import argparse
from collections import deque
import json
from pathlib import Path
import sys


ENGINE = "native-engine"
FORBIDDEN = frozenset({
    "native-client", "native-host", "native-assets", "native-launcher", "native-metrics",
    "winit", "ash", "cpal",
})


def array(obj, key):
    if not isinstance(obj, dict) or not isinstance(obj.get(key), list):
        raise ValueError(f"missing or invalid {key} array")
    return obj[key]


def text(value, field):
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"missing or invalid {field}")
    return value


def index(records, table):
    by_id = {}
    for record in records:
        if not isinstance(record, dict):
            raise ValueError(f"invalid record in {table}")
        key = text(record.get("id"), f"{table} ID")
        if key in by_id:
            raise ValueError(f"duplicate ID in {table}")
        by_id[key] = record
    if not by_id:
        raise ValueError(f"empty {table}")
    return by_id


def normal_dependencies(node, packages):
    # Cargo v1 also gives the untyped IDs. Never fall back to those for
    # traversal, but check them to catch a truncated typed edge list.
    declared = {text(pkg, "dependency ID") for pkg in array(node, "dependencies")}
    resolved = set()
    for edge in array(node, "deps"):
        if not isinstance(edge, dict):
            raise ValueError("invalid dependency edge")
        pkg = text(edge.get("pkg"), "dependency package ID")
        if pkg not in packages:
            raise ValueError("dependency references an unknown package ID")
        resolved.add(pkg)
        kinds = array(edge, "dep_kinds")
        if not kinds:
            raise ValueError("empty dep_kinds")
        normal = False
        for item in kinds:
            if not isinstance(item, dict) or "kind" not in item:
                raise ValueError("missing dependency kind")
            # A null kind is Cargo's ordinary dependency. A target predicate
            # never exempts it, even on a different CI operating system.
            if item["kind"] in (None, "normal"):
                normal = True
            elif item["kind"] not in ("dev", "build"):
                raise ValueError("unknown dependency kind")
        if normal:
            yield pkg
    if declared != resolved:
        raise ValueError("dependencies and deps disagree on package IDs")


def workspace_engine(metadata, packages):
    members = [text(pkg, "workspace member ID") for pkg in array(metadata, "workspace_members")]
    unique = set(members)
    if len(unique) != len(members) or not unique.issubset(packages.keys()):
        raise ValueError("unknown or duplicate workspace member ID")
    roots = [pkg for pkg in members if packages[pkg]["name"] == ENGINE]
    if len(roots) != 1:
        raise ValueError(f"expected exactly one workspace {ENGINE}, found {len(roots)}")
    return roots[0]


def verify(metadata):
    version = metadata.get("version") if isinstance(metadata, dict) else None
    if type(version) is not int or version != 1:
        raise ValueError("expected cargo metadata --format-version 1")
    packages = index(array(metadata, "packages"), "packages")
    nodes = index(array(metadata.get("resolve"), "nodes"), "resolve.nodes")
    if packages.keys() != nodes.keys():
        raise ValueError("package IDs and resolve.nodes IDs disagree")

    for package in packages.values():
        text(package.get("name"), "package name")
        text(package.get("version"), "package version")

    # Package IDs are opaque. An edge's local crate name can be an alias,
    # and two packages with the same name can have different dependencies.
    root = workspace_engine(metadata, packages)
    if not array(nodes[root], "deps"):
        raise ValueError(f"empty dependency graph at {ENGINE}")
    parent = {root: None}
    pending = deque([root])
    edges = 0
    while pending:
        current = pending.popleft()
        name = packages[current]["name"]
        if name in FORBIDDEN:
            path = []
            while current is not None:
                package = packages[current]
                path.append(f"{package['name']}@{package['version']}")
                current = parent[current]
            raise ValueError("forbidden normal dependency: " + " -> ".join(reversed(path)))
        try:
            for dest in normal_dependencies(nodes[current], packages):
                edges += 1
                if dest not in parent:
                    parent[dest] = current
                    pending.append(dest)
        except ValueError as error:
            raise ValueError(f"{name}: {error}") from error
    return dict(packages=len(packages), reachable=len(parent), normal_edges=edges)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("metadata", nargs="?", default="-", help="JSON file or - for stdin")
    args = parser.parse_args()
    try:
        if args.metadata == "-":
            data = json.load(sys.stdin.buffer)
        else:
            with Path(args.metadata).open("rb") as source:
                data = json.load(source)
        counts = verify(data)
    except (OSError, ValueError, RecursionError) as error:
        print(f"{ENGINE} dependency check failed: {error}", file=sys.stderr)
        return 1
    print(f"{ENGINE} dependencies OK", *(f"{k}={v}" for k, v in counts.items()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
