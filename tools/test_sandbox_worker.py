"""No remote access. Only the optional integration test runs a local container."""
import os
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import sandbox_worker as worker

SAMPLE = """export function view(s){return {title:'Pairs',body:String(s.n||0),actions:['Add']}}
export function update(s,a){return {n:(s.n||0)+2}}"""


class WorkerTests(unittest.TestCase):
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
