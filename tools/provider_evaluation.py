"""Denial controls for the disposable, offline evaluation entry point."""
import json
import os
import subprocess
import sys
from tempfile import TemporaryDirectory

from phase6 import fixture


def exercise(migrate, faults):
    from agent_flow import Trial, Stream, Lab

    with fixture(remote=Stream) as data:
        trial = Trial(*data)
        try:
            Lab(trial)
            trial.close()
            policy = trial.policy
            policy["products"]["agents"]["live"] = True
            (trial.tmp / "policy.json").write_text(json.dumps(policy))
            migrate(trial.cfg, success=False)
            policy["products"]["agents"]["live"] = False
            (trial.tmp / "policy.json").write_text(json.dumps(policy))
            migrate(dict(trial.cfg, PILOT_EVALUATION="live"), success=False)
            assert not Stream.calls
        finally:
            trial.close()

    with TemporaryDirectory(dir="/tmp") as home:
        env = dict(PATH=os.environ["PATH"], HOME=home, LANG="C")

        def invoke(*args, extra=None, success=False):
            result = subprocess.run(
                [sys.executable, "-B", "tools/evaluate_module.py", *args],
                env={**env, **(extra or {})},
                capture_output=True,
                timeout=180,
            )
            assert b"fixture-private" not in result.stderr + result.stdout
            if not success:
                assert result.returncode == 2 and not result.stdout
                return
            assert result.returncode == 0, result.stderr[-1200:]
            return json.loads(result.stdout)

        invoke()
        invoke("--live")
        for name in [
            "PILOT_DIR",
            "PILOT_MODE",
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "DATABASE_URL",
            "GITHUB_TOKEN",
            "OPENROUTER_API_KEY",
        ]:
            invoke("--offline", extra={name: "fixture-private-production"})
        stopped = invoke("--offline", "--stop-before-send", success=True)
        assert stopped == dict(state="stopped", calls=0, removed=True, live=False)
        result = invoke("--offline", *(["--faults"] if faults else []), success=True)
        assert (
            result["state"] == "offline_only"
            and result["calls"] == 1
            and result["removed"]
            and not result["live"]
        )
        assert (
            result["simulated_micros"] == 150
            and result["negative"]
            and result["rebuild"]
        )
        if faults:
            assert result["denials"] == 21
        print("PASS controlled offline evaluation", result)
