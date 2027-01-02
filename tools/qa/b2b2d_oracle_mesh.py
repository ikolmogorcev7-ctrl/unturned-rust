"""Independent binary64 UPOSCHR1 geometry oracle. No renderer or cache library.

load_mesh returns native mesh-local triples, the chosen native frame's row-major
4x4 object-to-world matrix, and triangle index triples. It works in source
coordinates during skinning and changes handedness only at the return boundary.
Caller supplies the expected generation from independent evidence. The wire
limits below bound input and iteration, not the size of Python's heap.
"""

import hashlib
import math
import os
import re
import stat
import struct
import unicodedata


_HEADER = struct.Struct("<8sII32s")
_DOMAIN = b"unturned.position-only-character-cache/v1\0" + struct.pack("<I", 1)
_FILE_LIMIT = 8 * 1024 * 1024
_BASIS = (1, 1, -1, 1)


def _require(condition, explanation):
    if not condition:
        raise ValueError(explanation)


def _payload(path, expected_generation):
    _require(isinstance(expected_generation, str) and
             re.fullmatch(r"[a-f0-9]{64}", expected_generation), "expected lowercase generation")
    with open(path, "rb") as stream:
        meta = os.fstat(stream.fileno())
        _require(stat.S_ISREG(meta.st_mode) and _HEADER.size <= meta.st_size <= _FILE_LIMIT,
                 "invalid cache file type or length")
        header = stream.read(_HEADER.size)
        _require(len(header) == _HEADER.size, "short cache header")
        magic, version, size, key = _HEADER.unpack(header)
        _require(magic == b"UPOSCHR1" and version == 1 and size == meta.st_size - _HEADER.size,
                 "bad cache header")
        _require(key.hex() == expected_generation, "unexpected cache generation")
        payload = stream.read(size)
        _require(len(payload) == size and not stream.read(1), "cache length changed")
    digest = hashlib.sha256(_DOMAIN)
    digest.update(payload)
    _require(digest.digest() == key, "canonical payload digest mismatch")
    return payload


class _Reader:
    def __init__(self, data):
        self.data = memoryview(data)
        self.cursor = 0
        self.string_bytes = 0
        self.source_names = []
        self.identities = set()

    def take(self, n):
        end = self.cursor + n
        _require(0 <= n and end <= len(self.data), "truncated cache field")
        field = self.data[self.cursor:end]
        self.cursor = end
        return field

    def get(self, fmt):
        parser = struct.Struct("<" + fmt)
        return parser.unpack(self.take(parser.size))

    def count(self, low, high):
        n, = self.get("I")
        _require(low <= n <= high, "cache count outside supported bounds")
        return n

    def text(self):
        n = self.count(1, 1024)
        self.string_bytes += n
        _require(self.string_bytes <= 65536, "cache string budget exceeded")
        return self.take(n).tobytes().decode("utf-8")

    def manifest(self):
        paths = set()
        total_bytes = 0
        for _ in range(self.count(1, 16)):
            path = self.text()
            parts = path.split("/")
            _require(path not in paths and all(_plain_name(s) for s in parts),
                     "invalid source manifest path")
            paths.add(path)
            self.source_names.append(parts[-1])
            size, = self.get("Q")
            _require(1 <= size <= 128 * 1024**2, "invalid declared source size")
            total_bytes += size
            self.take(32)
        _require(total_bytes <= 256 * 1024**2, "total declared source size too large")

    def identity(self, cls):
        name = self.text()
        obj, actual_class, size = self.get("qiQ")
        self.take(32)
        pair = (name, obj)
        _require(_plain_name(name) and self.source_names.count(name) == 1 and obj != 0
                 and actual_class == cls and 1 <= size <= 4 * 1024**2
                 and pair not in self.identities, "invalid or duplicate object identity")
        self.identities.add(pair)


def _plain_name(name):
    return (name not in ("", ".", "..") and not any(
        c in "/\\:" or unicodedata.category(c) == "Cc" for c in name))


def _finite(values):
    return all(math.isfinite(x) for x in values)


def _mul(a, b):
    result = tuple(tuple(sum(x * y for x, y in zip(row, col)) for col in zip(*b)) for row in a)
    _require(all(_finite(row) for row in result), "nonfinite matrix product")
    return result


def _trs(t, q, scale):
    _require(all(abs(v) <= 1e6 for v in (*t, *scale)) and 0.0 not in scale,
             "invalid default TRS domain")
    _require(_finite(q) and abs(sum(v*v for v in q) - 1) <= 1e-4, "invalid rotation")
    x, y, z, w = q
    r = ((1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)),
         (2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)),
         (2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)))
    return tuple(tuple(entry * s for entry, s in zip(row, scale)) + (v,)
                 for row, v in zip(r, t)) + ((0., 0., 0., 1.),)


def _inverse(a):
    # Gauss-Jordan on the 3x3 linear transform, with partial pivoting.
    rows = [list(row[:3]) + [float(i == j) for j in range(3)] for i, row in enumerate(a[:3])]
    for k in range(3):
        best = max(range(k, 3), key=lambda i: abs(rows[i][k]))
        rows[k], rows[best] = rows[best], rows[k]
        pivot = rows[k][k]
        _require(pivot != 0 and math.isfinite(pivot), "singular affine")
        rows[k] = [v / pivot for v in rows[k]]
        for i in range(3):
            if i != k:
                ratio = rows[i][k]
                rows[i] = [v - ratio * p for v, p in zip(rows[i], rows[k])]
    t = tuple(row[3] for row in a[:3])
    inv = tuple(tuple(row[3:]) + (-sum(x*y for x, y in zip(row[3:], t)),) for row in rows)
    _require(all(_finite(row) for row in inv), "nonfinite affine inverse")
    return inv + ((0., 0., 0., 1.),)


def _node_worlds(r):
    count = r.count(1, 256)
    parents, locals_ = [], []
    for _ in range(count):
        r.identity(4)
        r.identity(1)
        parent, = r.get("I")
        _require(parent == 0xffffffff or parent < count, "parent ordinal out of range")
        parents.append(None if parent == 0xffffffff else parent)
        locals_.append(_trs(r.get("3f"), r.get("4f"), r.get("3f")))
    worlds = [None] * count
    for node in range(count):
        chain = []
        pending = set()
        while node is not None and worlds[node] is None:
            _require(node not in pending, "cycle in transform hierarchy")
            chain.append(node)
            pending.add(node)
            node = parents[node]
        for n in reversed(chain):
            parent = parents[n]
            worlds[n] = locals_[n] if parent is None else _mul(worlds[parent], locals_[n])
    return worlds


def _skin(r, worlds, frame, selected, renderer_nodes):
    r.identity(137)
    r.identity(43)
    renderer, root_bone = r.get("2I")
    _require(renderer < len(worlds) and root_bone < len(worlds) and renderer not in renderer_nodes,
             "invalid skin renderer/root association")
    renderer_nodes.add(renderer)
    count = r.count(1, 256)
    bones = r.get(f"{count}I")
    _require(all(i < len(worlds) for i in bones), "palette node out of range")
    r.count(count, count)
    to_local = _inverse(frame)
    palette = []
    for bone in bones:
        bind = tuple(r.get("4f") for _ in range(4))
        _require(all(_finite(row) for row in bind) and bind[3] == (0., 0., 0., 1.),
                 "invalid bind affine matrix")
        _inverse(bind)  # Reject singular authored binds accepted by the wire shape alone.
        palette.append(_mul(to_local, _mul(worlds[bone], bind)))

    vertices = r.count(3, 50000)
    points = r.take(12 * vertices)
    n, = r.get("B")
    _require(n in (2, 4), "invalid authored influence dimension")
    pairs = vertices * n
    r.count(pairs, pairs)
    weights = r.take(4 * pairs)
    r.count(pairs, pairs)
    slots = r.take(4 * pairs)
    outputs = []
    for p, wts, inds in zip(struct.iter_unpack("<3f", points),
                            struct.iter_unpack(f"<{n}f", weights),
                            struct.iter_unpack(f"<{n}I", slots)):
        _require(all(abs(x) <= 1e6 for x in p), "invalid input position")
        _require(all(0 <= w <= 1 for w in wts) and abs(sum(wts)-1) <= 1e-4
                 and all(i < count for i in inds), "invalid authored bone influence")
        result = [0., 0., 0.]
        for weight, slot in zip(wts, inds):
            if weight:
                for axis, row in enumerate(palette[slot][:3]):
                    result[axis] += weight * (sum(v * c for v, c in zip(p, row)) + row[3])
        _require(_finite(result), "nonfinite skinned position")
        if selected:
            outputs.append((result[0], result[1], -result[2]))

    source_count = r.count(0, 150000)
    indices = r.count(3, 150000)
    _require(indices % 3 == 0, "indices must form triangles")
    topology = r.take(4 * indices)
    start = 0
    for submesh in range(r.count(1, 8)):
        ordinal, offset, cnt, byte, num, typ, base, first, length = r.get("5Ii3I")
        end = offset + cnt
        _require(ordinal == submesh and offset == start and num == cnt and end <= indices
                 and cnt % 3 == 0 and typ == 0 and base == 0 and byte % 2 == 0
                 and byte//2 + num <= source_count and first + length <= vertices,
                 "invalid submesh range")
        _require(all(first <= i < first + length for i, in struct.iter_unpack(
            "<I", topology[4*offset:4*end])), "triangle index outside submesh")
        start = end
    _require(start == indices, "incomplete triangle ranges")
    if selected:
        triangles = [(a, c, b) for a, b, c in struct.iter_unpack("<3I", topology)]
        native_frame = tuple(tuple(_BASIS[i] * v * _BASIS[j] for j, v in enumerate(row))
                             for i, row in enumerate(frame))
        return outputs, native_frame, triangles


def _decode(data, frames, mesh_index):
    r = _Reader(data)
    _require(r.take(4) == bytes([1, 1, 1, 1]), "unsupported source-space tags")
    r.take(96)  # Declared rig, graph and geometry provenance; included in verified digest.
    r.manifest()
    worlds = _node_worlds(r)
    skins = r.count(1, 2)
    _require(len(frames) == skins and all(type(i) is int and 0 <= i < len(worlds) for i in frames),
             "supply one explicit valid frame node per ordered skin")
    _require(type(mesh_index) is int and 0 <= mesh_index < skins, "invalid selected skin ordinal")
    result = None
    renderer_nodes = set()
    for ordinal in range(skins):
        mesh = _skin(r, worlds, worlds[frames[ordinal]], ordinal == mesh_index, renderer_nodes)
        if mesh is not None:
            result = mesh
    _require(r.cursor == len(r.data), "trailing bytes in cache payload")
    return result


def load_mesh(path, expected_generation, frames, mesh_index):
    """Validate the pinned cache and evaluate ordered skins in source-space binary64."""
    return _decode(_payload(path, expected_generation), frames, mesh_index)
