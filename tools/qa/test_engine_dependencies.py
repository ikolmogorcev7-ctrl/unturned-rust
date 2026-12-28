"""Exercise the dependency boundary without invoking Cargo or building crates."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from engine_dependencies import verify


def package(data, key, name, version="1.0.0"):
    data["packages"].append(dict(id=key, name=name, version=version))
    node = dict(id=key, deps=[], dependencies=[])
    data["resolve"]["nodes"].append(node)
    return node


def link(node, dest, *kinds, alias="alias", target=None):
    if dest not in node["dependencies"]:
        node["dependencies"].append(dest)
    node["deps"].append(dict(name=alias, pkg=dest, dep_kinds=[
        dict(kind=kind, target=target) for kind in (kinds or (None,))
    ]))


class EngineDependencies(unittest.TestCase):
    def setUp(self):
        self.data = dict(version=1, packages=[], workspace_members=["other", "root"],
                         resolve=dict(root=None, nodes=[]))
        other = package(self.data, "other", "native-client")
        self.root = package(self.data, "root", "native-engine")
        self.helper = package(self.data, "lib", "helper")
        link(other, "root")
        link(self.root, "lib")

    def test_only_normal_edges_from_workspace_engine(self):
        external = package(self.data, "external", "native-engine", "2.0.0")
        package(self.data, "gpu", "ash")
        link(external, "gpu")
        link(self.data["resolve"]["nodes"][0], "gpu")
        link(self.root, "other", "dev")
        link(self.helper, "gpu", "build", "dev")
        link(self.helper, "external", "build")
        link(self.helper, "root", alias="winit")
        self.assertEqual(verify(self.data), dict(packages=5, reachable=2, normal_edges=2))

    def test_each_banned_crate_is_identified_by_package_not_alias(self):
        for name in ("native-client", "native-host", "native-assets", "native-launcher", "native-metrics",
                     "winit", "ash", "cpal"):
            with self.subTest(name=name):
                self.data["packages"][2]["name"] = name
                with self.assertRaisesRegex(ValueError, f"native-engine@1.0.0 -> {name}@1.0.0"):
                    verify(self.data)

    def test_renamed_indirect_platform_edge_includes_normal_among_dev_and_build(self):
        newer = package(self.data, "helper-v2", "helper", "2.0.0")
        package(self.data, "sound", "cpal")
        link(self.root, "helper-v2", alias="compat")
        link(newer, "sound", "dev", None, "build", target='cfg(target_os = "linux")')
        with self.assertRaisesRegex(ValueError, "native-engine@1.0.0 -> helper@2.0.0 -> cpal@"):
            verify(self.data)

    def test_shared_package_is_visited_once_and_shortest_chain_is_reported(self):
        common = package(self.data, "shared", "common")
        link(self.helper, "shared")
        link(self.root, "shared")
        self.assertEqual(verify(self.data)["normal_edges"], 3)
        link(common, "other", "normal")
        with self.assertRaisesRegex(ValueError, "native-engine@1.0.0 -> common@1.0.0 -> native-client@"):
            verify(self.data)

    def test_missing_ambiguous_and_unknown_member(self):
        package(self.data, "second", "native-engine", "2.0.0")
        for members in ([], ["other"], ["root", "second"], ["root", "root"], ["root", "lost"]):
            with self.subTest(members=members), self.assertRaisesRegex(ValueError, "workspace"):
                verify(dict(self.data, workspace_members=members))

    def test_empty_incomplete_and_duplicate_tables(self):
        for bad in (None, {}, dict(self.data, version=2), dict(self.data, packages=[]),
                    dict(self.data, resolve=None), dict(self.data, resolve={"nodes": []}),
                    dict(self.data, resolve={"nodes": [self.root, self.root]}),
                    dict(self.data, packages=self.data["packages"] * 2)):
            with self.subTest(data=bad), self.assertRaises(ValueError):
                verify(bad)
        self.helper["id"] = "different"
        with self.assertRaisesRegex(ValueError, "IDs disagree"):
            verify(self.data)

    def test_empty_root_and_only_non_runtime_edges_are_distinct(self):
        self.root["deps"].clear()
        self.root["dependencies"].clear()
        with self.assertRaisesRegex(ValueError, "empty dependency graph"):
            verify(self.data)
        link(self.root, "other", "dev", "build")
        self.assertEqual(verify(self.data)["reachable"], 1)

    def test_broken_transitive_node_or_unknown_destination(self):
        link(self.helper, "missing")
        with self.assertRaisesRegex(ValueError, "helper: .*unknown package"):
            verify(self.data)
        self.helper["deps"].clear()
        with self.assertRaisesRegex(ValueError, "dependencies and deps disagree"):
            verify(self.data)
        del self.helper["deps"]
        with self.assertRaisesRegex(ValueError, "deps array"):
            verify(self.data)

    def test_flat_and_typed_ids_must_match_even_if_both_packages_exist(self):
        self.root["dependencies"] = ["other"]
        with self.assertRaisesRegex(ValueError, "dependencies and deps disagree"):
            verify(self.data)

    def test_missing_or_malformed_kind_is_not_a_dev_exemption(self):
        edge = self.root["deps"][0]
        for kinds in (None, [], [{}], [None], [{"kind": "other"}], [{"kind": None}, {}]):
            with self.subTest(kinds=kinds), self.assertRaisesRegex(ValueError, "kind"):
                edge["dep_kinds"] = kinds
                verify(self.data)
        del edge["dep_kinds"]
        with self.assertRaisesRegex(ValueError, "dep_kinds"):
            verify(self.data)

    def test_missing_package_fields_fail_before_chain_formatting(self):
        for field in ("version", "name", "id"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                packages = [dict(p) for p in self.data["packages"]]
                del packages[0][field]
                verify(dict(self.data, packages=packages))

    def test_file_stdin_and_failure_status(self):
        cmd = [sys.executable, "-B", str(Path(__file__).with_name("engine_dependencies.py"))]
        raw = json.dumps(self.data).encode()
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "metadata.json"
            path.write_bytes(raw)
            output = subprocess.check_output([*cmd, str(path)])
        self.assertEqual(output, subprocess.check_output(cmd, input=raw))
        self.assertIn(b"reachable=2", output)
        link(self.helper, "other")
        for content, reason in [(b"", b"failed"), (json.dumps(self.data).encode(), b"native-client")]:
            result = subprocess.run([*cmd, "-"], input=content, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(reason, result.stderr)
            self.assertNotIn(b"Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main()
