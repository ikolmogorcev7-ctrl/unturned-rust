"""Size and integrity checks shared by the local profile builders."""
import hashlib
import os
import stat


def _identity(info):
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns


def read_limited(path, limit, kind):
    """Read one regular file of known length, checking for a short read or growth."""
    label = f"{kind} ({path.name})"
    before = path.stat()
    if not stat.S_ISREG(before.st_mode) or not 1 <= before.st_size <= limit:
        raise ValueError(f"{label} must be a regular file of 1..{limit} bytes")

    with path.open("rb") as stream:
        opened = os.fstat(stream.fileno())
        if _identity(opened) != _identity(before):
            raise ValueError(f"{label} changed before reading")
        data = stream.read(opened.st_size)
        if len(data) != opened.st_size or stream.read(1):
            raise ValueError(f"{label} changed length during read")
        if (_identity(os.fstat(stream.fileno())) != _identity(opened)
                or _identity(path.stat()) != _identity(opened)):
            raise ValueError(f"{label} changed during read")
    return data


def checked(path, expected, limit):
    data = read_limited(path, limit, "profile input")
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"{path.name} SHA-256 hash mismatch")
    return data
