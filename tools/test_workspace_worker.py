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


class CheckpointTests(unittest.TestCase):
    def test_requires_durable_ack(self):
        from workspace_worker import confirm_snapshot
        import io
        import queue

        acks = queue.Queue()
        output = io.StringIO()
        acks.put("error")
        with self.assertRaises(ValueError):
            confirm_snapshot([], output, acks)
        acks.put("saved")
        confirm_snapshot([], output, acks)
        with self.assertRaises(ValueError):
            confirm_snapshot(["x" * 125001], output, acks)


class CompileTests(unittest.TestCase):
    def test_compiler_extracts_only_project_location(self):
        from workspace_worker import compiler_location

        self.assertEqual(
            compiler_location(
                b"src/main.tsx(3,9): error TS2345: private message", True
            ),
            dict(
                operation="frontend",
                file="src/main.tsx",
                line=3,
                column=9,
                code="TS2345",
            ),
        )
        self.assertEqual(
            compiler_location(b"error[E0308]: details\n --> src/app.rs:12:4", False),
            dict(
                operation="backend",
                file="server/src/app.rs",
                line=12,
                column=4,
                code="E0308",
            ),
        )
        self.assertIsNone(compiler_location(b"out of memory", True))
