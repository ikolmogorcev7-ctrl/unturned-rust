"""Publish a complete local profile once, without replacing an existing entry."""
from contextlib import contextmanager
import errno
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory


def _rename_new(stage, target):
    if os.name == "nt":
        # Windows rename fails even for an existing empty destination directory.
        stage.rename(target)
        return

    # POSIX rename can replace an empty directory created after the preflight.
    # Require the no-replace operation on Linux. Never fall back to check+rename.
    if sys.platform == "linux":
        import ctypes
        rename = getattr(ctypes.CDLL(None, use_errno=True), "renameat2", None)
        if rename is not None:
            rename.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int,
                               ctypes.c_char_p, ctypes.c_uint]
            rename.restype = ctypes.c_int
            at_fdcwd, noreplace = -100, 1
            if rename(at_fdcwd, os.fsencode(stage), at_fdcwd, os.fsencode(target), noreplace):
                code = ctypes.get_errno()
                raise OSError(code, os.strerror(code), target)
            return
    raise OSError(errno.ENOTSUP, "Missing no-replace directory rename", target)


@contextmanager
def publish_directory(target, *, parents=True):
    """Only the private temporary parent is cleaned up, never the requested path."""
    target = Path(target).absolute()
    if "\0" in str(target):
        raise ValueError("Invalid output path")
    if os.path.lexists(target):
        raise FileExistsError(errno.EEXIST, "Output already exists", target)
    if parents:
        target.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=target.parent, prefix=".profile-") as private:
        stage = Path(private)/"data"
        stage.mkdir()
        yield stage
        _rename_new(stage, target)


def write_complete(path, data):
    if path.write_bytes(data) != len(data):
        raise OSError(errno.EIO, "Incomplete profile write", path)


def publish_files(target, files, *, parents=True):
    """A flat overlay with filenames specified by its generator."""
    with publish_directory(target, parents=parents) as stage:
        for name, data in files.items():
            if not name or Path(name).name != name or name == "..":
                raise ValueError("Invalid overlay filename")
            write_complete(stage/name, data)


def publish_file(target, data):
    """Single-file variant with the same no-replace guarantee."""
    target = Path(target).absolute()
    if os.path.lexists(target):
        raise FileExistsError(errno.EEXIST, "Output already exists", target)
    with TemporaryDirectory(dir=target.parent, prefix=".profile-") as private:
        stage = Path(private)/"data"
        write_complete(stage, data)
        _rename_new(stage, target)
