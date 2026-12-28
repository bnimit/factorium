"""No remote access. Only the optional integration test runs a local container."""
import json
import os
import sys
import subprocess
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import sandbox_worker as worker

SAMPLE = """export function view(s){return {title:'Pairs',body:String(s.n||0),actions:['Add']}}
export function update(s,a){return {n:(s.n||0)+2}}"""


class WorkerTests(unittest.TestCase):
    def test_source_limit_uses_encoded_bytes_before_launch(self):
        too_large = "é" * 4097
        with patch.object(worker, "execute") as execute:
            with self.assertRaises(ValueError):
                worker.run(worker.LOCAL, too_large, [])
            with self.assertRaises(ValueError):
                worker.trace(too_large, [], 0)
            execute.assert_not_called()

    def test_syntax_diagnostics_are_specific_and_bounded(self):
        profile = Path(worker.__file__).with_name("sandbox_profile.mjs")
        for src, rule in [
            ('items.join("\n")', "string_line_break"),
            ("items.join('\r\n')", "string_line_break"),
            ("const x='unfinished", "unterminated_string"),
            (r"const x='\xZ0'", "invalid_escape"),
            (r"const x='\8'", "invalid_escape"),
            ("const x={items:[];}", "unexpected_semicolon"),
            ("const x={a:1 b:2}", "missing_comma"),
            ("const x=[1", "missing_bracket"),
            ("const x=(1", "missing_parenthesis"),
            ("function x(){", "missing_brace"),
            ("const x=;", "missing_expression"),
            ("const x=" + "`unfinished", "unterminated_template"),
            ("const x=a?1", "missing_colon"),
            ("const = 1", "syntax"),
        ]:
            with self.subTest(rule=rule):
                result = subprocess.run(
                    ["node", str(profile)],
                    input=src.encode(),
                    capture_output=True,
                    timeout=4,
                )
                self.assertEqual(result.returncode, 2)
                self.assertLessEqual(len(result.stdout), 128)
                diagnostic = json.loads(result.stdout)
                self.assertEqual(set(diagnostic), {"rule", "line", "column"})
                self.assertEqual(diagnostic["rule"], rule)
                if rule == "string_line_break":
                    self.assertEqual(diagnostic["column"], 13)
        for separator in [r'"\n"', "' | '", "`a\nb`"]:
            src = SAMPLE.replace("String(s.n||0)", "['a','b'].join(" + separator + ")")
            self.assertEqual(
                subprocess.run(
                    ["node", str(profile)],
                    input=src.encode(),
                    capture_output=True,
                    timeout=4,
                ).returncode,
                0,
            )

    def test_code_rejection_is_distinct_from_worker_failure(self):
        def run(source):
            return subprocess.run(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    str(Path(worker.__file__)),
                    worker.LOCAL,
                    "--trace",
                ],
                input=json.dumps({"source": source, "labels": [], "clock": 0}),
                text=True,
                capture_output=True,
                check=False,
                timeout=5,
            )

        for source, rule in [
            (SAMPLE.replace("String(s.n||0)", "JSON.stringify(s)"), "json_stringify"),
            (SAMPLE[:-1], "missing_brace"),
            (SAMPLE.replace("String(s.n||0)", "s.privateExample()"), "call"),
            (SAMPLE.replace("s.n||0", "s[variable]"), "index"),
            (SAMPLE.replace("return {n:", "let k=1;return {n:"), "locals"),
        ]:
            with self.subTest(rule=rule):
                result = run(source)
                self.assertEqual(result.returncode, 2)
                issue = json.loads(result.stdout)
                self.assertEqual(set(issue), {"rule", "line", "column"})
                self.assertEqual(issue["rule"], rule)
                self.assertGreaterEqual(issue["line"], 1)
                self.assertGreaterEqual(issue["column"], 1)
                if rule == "json_stringify":
                    self.assertEqual(
                        issue["column"], source.index("JSON.stringify") + 1
                    )
                self.assertNotIn("privateExample", result.stdout)
        error = run("")
        self.assertEqual(error.returncode, 1)
        self.assertFalse(error.stdout)

    @unittest.skipUnless(os.getenv("SANDBOX_DOCKER_TEST"), "requires local Docker")
    def test_workflow_hidden_clock(self):
        hidden = SAMPLE.replace("n:(s.n", "stamp:Date.now(),n:(s.n")
        transient = SAMPLE.replace("n:(s.n", "stamp:s.n?0:Date.now(),n:(s.n")
        for source, same in [
            (SAMPLE, [True] * 3),
            (hidden, [True, False, False]),
            (transient, [True, False, True]),
        ]:
            a, b = [worker.trace(source, ["Add", "Add"], clock) for clock in (0, 1)]
            self.assertEqual(a["frame"], b["frame"])
            self.assertEqual(a["frame"]["body"], "4")
            self.assertEqual([x == y for x, y in zip(a["steps"], b["steps"])], same)

    @unittest.skipUnless(os.getenv("SANDBOX_DOCKER_TEST"), "requires local Docker")
    def test_workflow_trace_bounds_and_labels(self):
        largest = (
            SAMPLE.replace("'Pairs'", repr("T" * 96))
            .replace("String(s.n||0)", repr("B" * 512))
            .replace("['Add']", "'01234567'.split('').map(x=>x+'" + ("a" * 63) + "')")
        )
        trace = worker.trace(largest, ["0" + "a" * 63] * 32, 0)
        self.assertEqual(len(trace["steps"]), 33)
        self.assertLessEqual(len(json.dumps(trace).encode()), 8192)
        self.assertEqual(worker.trace(SAMPLE, ["Gone"], 0)["error"], "action")
        duplicate = SAMPLE.replace("['Add']", "['Add','Add']")
        self.assertEqual(worker.trace(duplicate, [], 0)["error"], "view")
        invalid = SAMPLE.replace("n:(s.n||0)+2", "n:0/0")
        self.assertEqual(worker.trace(invalid, ["Add"], 0)["error"], "state")
        changing = SAMPLE.replace("['Add']", "s.n?['Next']:['Add']")
        self.assertEqual(
            worker.trace(changing, ["Add", "Next"], 0)["frame"]["body"], "4"
        )

    def test_workflow_rejects_unsupported_modules_before_execution(self):
        with patch.object(worker, "execute") as execute:
            for source in [
                "import x from './other.mjs';" + SAMPLE,
                SAMPLE + ";fetch('url')",
                SAMPLE.replace("String(s.n||0)", "process.cwd()"),
                SAMPLE.replace("n:(s.n||0)+2", "n:import('node:fs')"),
            ]:
                with self.assertRaises(ValueError):
                    worker.trace(source, [], 0)
            with self.assertRaises(ValueError):
                worker.trace(SAMPLE, ["Add"] * 33, 0)
            execute.assert_not_called()

    def test_failed_execution_forces_named_container_cleanup(self):
        for failure in (InterruptedError(), subprocess.TimeoutExpired("docker", 7)):
            with patch.object(worker, "execute", side_effect=failure) as execute:
                with patch.object(worker.subprocess, "run") as cleanup:
                    with self.assertRaises(type(failure)):
                        worker.run(worker.LOCAL, SAMPLE, [])
                command = execute.call_args.args[0]
                name = command[command.index("--name") + 1]
                self.assertEqual(cleanup.call_args.args[0][-3:], ["rm", "-f", name])

    def test_worker_stops_when_owner_releases_pipe(self):
        read_fd, write_fd = os.pipe()
        os.close(write_fd)
        with os.fdopen(read_fd, "rb") as cancel:
            with self.assertRaises(InterruptedError):
                worker.execute(
                    [sys.executable, "-c", "import time; time.sleep(3)"],
                    b"x",
                    {},
                    cancel=cancel,
                )

    @unittest.skipUnless(os.getenv("SANDBOX_DOCKER_TEST"), "requires local Docker")
    def test_managed_local_worker(self):
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd, "rb") as cancel:
            try:
                result = worker.run(worker.LOCAL, SAMPLE, [0], cancel)
                self.assertEqual(result["body"], "2")
                with self.assertRaises(ValueError):
                    worker.run("ssh://runner@cloud.example", SAMPLE, [], cancel)
            finally:
                os.close(write_fd)

    def test_remote_is_explicit_and_no_fallback(self):
        host = "ssh://runner@cloud.example"
        with patch.object(worker, "execute", side_effect=ValueError) as execute:
            with self.assertRaises(ValueError):
                worker.run(host, SAMPLE, [])
            command, payload, env = execute.call_args.args
            self.assertEqual(execute.call_count, 1)
            self.assertIn(host, command)
            self.assertNotIn(SAMPLE, command)
            self.assertIn(SAMPLE.encode(), payload)
            self.assertNotIn("DOCKER_HOST", env)
            self.assertNotIn("OPENAI_API_KEY", env)
            for flag in [
                "--pull=never",
                "--network=none",
                "--read-only",
                "--cap-drop=ALL",
            ]:
                self.assertIn(flag, command)

    def test_cloud_result_validation(self):
        fake = {"title": "Cloud", "body": "2", "actions": ["Add"]}
        with patch.object(worker, "execute", return_value=fake):
            self.assertEqual(
                worker.run("ssh://runner@cloud.example", SAMPLE, [0]), fake
            )
            fake["actions"] = ["Add", "Add"]
            with self.assertRaises(ValueError):
                worker.run("ssh://runner@cloud.example", SAMPLE, [0])

    def test_reject_invalid_worker_or_steps(self):
        with patch.object(worker, "execute") as execute:
            for host, steps in [
                ("tcp://any", []),
                ("ssh://-flag", []),
                (worker.LOCAL, [True]),
                (worker.LOCAL, [0] * 33),
            ]:
                with self.assertRaises(ValueError):
                    worker.run(host, SAMPLE, steps)
            execute.assert_not_called()

    @unittest.skipUnless(os.getenv("SANDBOX_DOCKER_TEST"), "requires local Docker")
    def test_docker_ssh_transport_locally(self):
        # Exercise the Docker CLI's SSH path without dialing a remote host.
        with tempfile.TemporaryDirectory() as directory:
            shim = Path(directory) / "ssh"
            shim.write_text(
                """#!/bin/sh
set -eu
case "$*" in
  *runner*cloud.example*docker*system*dial-stdio*) ;;
  *) exit 2 ;;
esac
touch "$0.called"
exec docker --host unix:///var/run/docker.sock system dial-stdio
"""
            )
            shim.chmod(0o700)
            with patch.dict(
                os.environ, PATH=directory + os.pathsep + os.environ["PATH"]
            ):
                frame = worker.run("ssh://runner@cloud.example", SAMPLE, [0])
            self.assertTrue(Path(directory, "ssh.called").is_file())
            self.assertEqual(frame["body"], "2")

    @unittest.skipUnless(os.getenv("SANDBOX_DOCKER_TEST"), "requires local Docker")
    def test_local(self):
        self.assertEqual(worker.run(worker.LOCAL, SAMPLE, [0, 0])["body"], "4")
        with self.assertRaises(ValueError):
            worker.run(
                worker.LOCAL,
                "export function update(){}; export function view(){while(true){}}",
                [],
            )


if __name__ == "__main__":
    unittest.main()
