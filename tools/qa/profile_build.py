"""Archive a locally built release executable with its exact source revision."""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[2]
ARTIFACTS = {"client": ("native-client", "bin", "native-client"),
             "host": ("native-host", "example", "session_profile")}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def fingerprint(value):
    return digest(json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":")).encode())


def file_hash(path):
    value = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            value.update(block)
    return value.hexdigest()


def is_sha256(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value) is not None


def strict(data):
    def pairs(values):
        obj = dict(values)
        check(len(obj) == len(values), "duplicate JSON key")
        return obj

    def finite(value):
        import math
        parsed = float(value)
        check(math.isfinite(parsed), "invalid floating point value")
        return parsed

    return json.loads(data, object_pairs_hook=pairs, parse_float=finite, parse_constant=finite)


def put(path, data):
    with path.open("x", encoding="utf-8", newline="\n") as out:
        json.dump(data, out, sort_keys=True, indent=2, allow_nan=False)
        out.write("\n")


def executable(suite):
    return ARTIFACTS[suite][2] + (".exe" if os.name == "nt" else "")


def current():
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()
    check(not git("status", "--porcelain"), "release measurement needs a clean checkout")
    revision = git("rev-parse", "HEAD")
    check(is_sha256(revision), "expected the full repository revision")
    return revision


def compiler_contract(root, env):
    """Pin workspace optimizations and distinguish configuration file changes."""
    for key in env:
        name = key.upper()
        if (name.startswith("CARGO_PROFILE_") or
                name.startswith("CARGO_TARGET_") and name.endswith(("_RUSTFLAGS", "_LINKER")) or
                name in {"CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_RUSTC",
                         "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
                         "CARGO_ENCODED_RUSTFLAGS", "CARGO_INCREMENTAL", "RUSTFLAGS",
                         "RUSTC", "RUSTC_WORKSPACE_WRAPPER", "RUSTC_WRAPPER"}):
            raise ValueError(f"uncontrolled compiler option {name}")
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    profiles = manifest.get("profile", {})
    release = profiles.get("release", {})
    check(release.get("lto") == "thin" and type(release.get("codegen-units")) is int
          and release["codegen-units"] == 1, "expected thin LTO and one codegen unit")
    home = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    # Record the effective order of config files, independent of empty
    # parent directories or the absolute spelling of a user's home.
    locations = [("hierarchy", directory / ".cargo") for directory in (root, *root.parents)]
    configs = []
    for label, location in [*locations, ("home", home)]:
        for name in ("config.toml", "config"):
            path = location / name
            if path.is_file():
                configs.append((label, name, file_hash(path)))
    return dict(lto="thin", codegen_units=1, profile_sha256=fingerprint(profiles),
                config_sha256=fingerprint(configs))


def compiler_version():
    return subprocess.check_output(["rustc", "-Vv"], cwd=ROOT, text=True).strip()


def host_triple(rustc):
    matches = re.findall(r"^host: ([A-Za-z0-9._-]+)$", rustc, flags=re.MULTILINE)
    check(len(matches) == 1, "missing rustc host target")
    return matches[0]


def target_directory(revision, env):
    # Avoid a release artifact left by a different manifest with equal
    # package names and older timestamps. Never clean shared Cargo caches.
    root = Path(env.get("CARGO_TARGET_DIR", ""))
    check(root.is_absolute() and is_sha256(revision), "missing isolated Cargo target or revision")
    target = (root / "measure" / revision[:24]).resolve()
    check(target.is_relative_to(root.resolve()) and not target.is_relative_to(ROOT),
          "unexpected release target directory")
    return target


def build(suite, out):
    check(not out.exists(), "archive already exists")
    check(not out.resolve().is_relative_to(ROOT), "store the benchmark outside the checkout")
    contract = compiler_contract(ROOT, os.environ)
    revision = current()
    package, kind, name = ARTIFACTS[suite]
    rustc = compiler_version()
    triple = host_triple(rustc)
    target = target_directory(revision, os.environ)
    result = subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir", str(target),
                             "--target", triple, "--config", 'profile.release.lto="thin"',
                             "--config", "profile.release.codegen-units=1", "-p", package,
                             "--" + kind, name, "--message-format=json-render-diagnostics"],
                            cwd=ROOT, check=True, stdout=subprocess.PIPE)
    products = []
    for line in result.stdout.splitlines():
        item = strict(line)
        if item.get("reason") == "compiler-artifact" and item.get("executable"):
            if item["target"]["name"] == name and kind in item["target"]["kind"]:
                products.append(item)
    check(len(products) == 1, "expected exactly one release executable")
    product, = products
    flags = product["profile"]
    check(flags["opt_level"] == "3" and not flags["debug_assertions"] and not flags["test"],
          "wrong release profile")
    binary = Path(product["executable"]).resolve(strict=True)
    check(binary.is_relative_to(target) and binary.name == executable(suite), "unexpected executable")
    check(current() == revision, "checkout changed during build")
    check(compiler_contract(ROOT, os.environ) == contract, "Cargo configuration changed")
    build_info = dict(rustc=rustc, target=triple, contract=contract, system=platform.system(), arch=platform.machine(),
                      features=sorted(product["features"]), profile=flags)
    info = dict(schema=1, suite=suite, revision=revision, binary_sha256=file_hash(binary),
                lock_sha256=file_hash(ROOT / "Cargo.lock"), build=build_info)
    validate_build(build_info)
    out.mkdir(parents=True, exist_ok=False)
    copy = out / binary.name
    with binary.open("rb") as src, copy.open("xb") as dst:
        shutil.copyfileobj(src, dst, length=1 << 20)
    shutil.copymode(binary, copy)
    check(file_hash(copy) == info["binary_sha256"], "release executable changed during copy")
    put(out / "build.json", info)
    return info


def validate_build(description):
    check(isinstance(description, dict), "missing build options")
    for field in ("rustc", "system", "arch"):
        check(isinstance(description.get(field), str) and description[field].strip(), field)
    features = description.get("features")
    check(isinstance(features, list) and all(type(name) is str for name in features) and
          features == sorted(set(features)), "feature set")
    check(host_triple(description["rustc"]) == description.get("target"), "compiler target")
    contract = description.get("contract")
    check(type(contract) is dict and contract.get("lto") == "thin" and
          type(contract.get("codegen_units")) is int and contract.get("codegen_units") == 1
          and is_sha256(contract.get("profile_sha256")) and is_sha256(contract.get("config_sha256")),
          "compiler options")
    flags = description.get("profile")
    check(isinstance(flags, dict) and flags.get("opt_level") == "3" and
          flags.get("debug_assertions") is False and flags.get("test") is False, "release profile")
    check(description["system"] == platform.system() and
          description["arch"] == platform.machine(), "incompatible release platform")


def inspect(suite, folder):
    receipt = strict((folder / "build.json").read_bytes())
    check(isinstance(receipt, dict) and type(receipt.get("schema")) is int and
          receipt["schema"] == 1 and receipt.get("suite") == suite and
          is_sha256(receipt.get("revision")) and is_sha256(receipt.get("lock_sha256")) and
          isinstance(receipt.get("build"), dict), "bad release manifest")
    validate_build(receipt["build"])
    path = folder / executable(suite)
    check(file_hash(path) == receipt.get("binary_sha256"), "release binary does not match manifest")
    return receipt, path.resolve(strict=True)


def platform_info():
    # Keep path names, user names and serial numbers out of the report.
    result = dict(system=platform.system(), release=platform.release(), version=platform.version(),
                  machine=platform.machine(), processor=platform.processor(), cpus=os.cpu_count())
    if os.name == "nt":
        command = ("$cpu=Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores,"
                   "NumberOfLogicalProcessors; $machine=Get-CimInstance Win32_ComputerSystem; "
                   "[pscustomobject]@{cpu=$cpu;memory=$machine.TotalPhysicalMemory}"
                   "|ConvertTo-Json -Compress -Depth 4")
        result["hardware"] = strict(subprocess.check_output(
            ["pwsh", "-NoProfile", "-NonInteractive", "-Command", command]))
    elif platform.system() == "Linux":
        def first(path, prefix):
            return next((line.split(":",1)[1].strip() for line in
                         Path(path).read_text(encoding="utf-8").splitlines()
                         if line.startswith(prefix)), None)
        result["hardware"] = dict(cpu=first("/proc/cpuinfo", "model name"),
                                  memory=first("/proc/meminfo", "MemTotal:"))
    check(result.get("hardware", {}).get("cpu") and result["hardware"].get("memory") and
          result["cpus"] and result["machine"] and result["system"], "missing hardware description")
    return result
