import unittest
from workspace_worker import tables


class WorkspaceWorkerTests(unittest.TestCase):
    def test_workspace_build(self):
        self.assertEqual(tables("CREATE TABLE tools(id int);"), ["tools"])
        for invalid in [
            "DROP TABLE t;",
            "CREATE TABLE users(id int); SELECT 1;",
            "CREATE TABLE x(id int); \\q",
            "CREATE TABLE x(id int); CREATE TABLE x(id int)",
        ]:
            with self.assertRaises(ValueError):
                tables(invalid)


class StarterTests(unittest.TestCase):
    def test_workspace_build_preserves_controller(self):
        from workspace_worker import sources

        for path in [
            "server/src/main.rs",
            "src/transport.ts",
            "package.json",
            "src/../host.tsx",
        ]:
            with self.assertRaises(ValueError):
                sources({path: "mutation"})


class ExportTests(unittest.TestCase):
    def test_workspace_handoff(self):
        import io
        import zipfile
        from workspace_export import bundle
        import json
        import hashlib

        files = {"src/main.tsx": "initial"}
        with zipfile.ZipFile(io.BytesIO(bundle(files, "Guide"))) as z:
            self.assertIn("README.md", z.namelist())
            self.assertIn("server/Cargo.lock", z.namelist())
            self.assertNotIn("workspace.bin", z.namelist())
            for k, v in json.loads(z.read("manifest.json")).items():
                self.assertEqual(hashlib.sha256(z.read(k)).hexdigest(), v)
