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
