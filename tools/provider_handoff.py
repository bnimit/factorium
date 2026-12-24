"""Check exclusion of desktop logins using an empty, disposable home."""
import json
import os
import subprocess

from phase6 import APP, Remote, fixture, sql


def exercise(service, path, faults):
    class Local(Remote):
        calls = []

    with fixture(remote=Local) as (folder, cfg, pg, _):
        home = folder / "home"
        home.mkdir()
        cfg.update(
            HOME=str(home),
            PATH=str(home),
            CODEX_HOME=str(home / ".codex"),
            CLAUDE_CONFIG_DIR=str(home / ".claude"),
            PILOT_CONNECTIONS_ORIGIN="http://127.0.0.1:" + cfg["PILOT_PORT"],
            PILOT_CONNECTIONS_VERSION="1",
        )
        (folder / "connections-1.key").write_bytes(os.urandom(32))
        clients = ("codex", "claude")
        check_origin(clients)
        # First no executable, then two inert commands which record any launch.
        for scenario in ("missing", "wrong_account", "quota_exhausted", "signed_out"):
            if scenario == "wrong_account":
                cfg.update(
                    OPENAI_API_KEY="fixture-private-openai",
                    ANTHROPIC_API_KEY="fixture-private-claude",
                )
                for name in clients:
                    binary = home / name
                    binary.write_text(
                        '#!/bin/sh\necho invoked >> "$HOME/launches"\nexit 1\n'
                    )
                    binary.chmod(0o700)
            secrets = []
            for directory, filename in [
                (".codex", "auth.json"),
                (".claude", ".credentials.json"),
            ]:
                base = home / directory
                base.mkdir(exist_ok=True)
                secret = base / filename
                secret.write_text(
                    json.dumps(dict(account=scenario, token="fixture-private-session"))
                )
                os.utime(secret, (1, 1))
                secrets.append(secret)
            (home / ".claude/settings.json").write_text(
                json.dumps(
                    {
                        "hooks": {
                            "SessionStart": [
                                {"hooks": [{"type": "command", "command": "claude"}]}
                            ]
                        }
                    }
                )
            )
            (home / ".codex/config.toml").write_text(
                'sandbox_mode="danger-full-access"\n'
            )
            for client in clients:
                attempt = subprocess.run(
                    [APP, "handoff", client], env=cfg, capture_output=True, timeout=4
                )
                assert (
                    attempt.returncode
                    and b"fixture-private" not in attempt.stderr + attempt.stdout
                )
            with service(folder, cfg) as call:
                state = call("settings")
                assert set(state["keys"]) == {"openai", "anthropic"}
                for name in clients:
                    call(
                        "handoff",
                        400,
                        client=name,
                        account=scenario,
                        billing="unknown",
                        network="unmanaged",
                    )
                    call(
                        "request",
                        409,
                        "operator",
                        agent="intake",
                        provider=name,
                        test=True,
                    )
                    call(
                        "create",
                        422,
                        "operator",
                        path=path,
                        provider=name,
                        scope="personal",
                        key="fixture-private-client",
                    )
                    call(
                        "configure",
                        422,
                        generation=state["generation"],
                        cap=state["cap"],
                        agents={"intake": {"provider": name}},
                        keys={},
                    )
                    if faults:
                        call(
                            "approve",
                            400,
                            "reviewer",
                            digest="a" * 64,
                            origin=name,
                            verified=True,
                            files={"app.mjs": "untrusted"},
                        )
                        call(
                            "request",
                            400,
                            "operator",
                            agent="intake",
                            provider=name,
                            fallback="openai",
                            test=True,
                        )
                assert call("settings")["generation"] == state["generation"]
                assert not call("list", path=path)["connections"]
                assert not call("list")["jobs"]
            assert all(file.stat().st_atime_ns == 1_000_000_000 for file in secrets)
            assert not (home / "launches").exists() and not Local.calls
            assert sql(pg, "SELECT count(*) FROM pilot_jobs") == "0"


def module_fixture():
    """Create an inert, internally consistent offline archive for denial tests."""
    import agent_runner as lab
    import product_checks as qa
    import product_runner as runner
    from verify_product import sha

    files = lab.assets("export const fixture = true;")
    inventory = {
        name: dict(
            sha256=sha(text.encode()),
            bytes=len(text.encode()),
            mode="0644",
            origin="simulated_model" if name == "app.mjs" else "platform",
        )
        for name, text in files.items()
    }
    distribution = sha(runner.canonical(files))
    manifest = dict(
        schema="candidate.v2",
        profile="offline-module.v1",
        origin="simulated_model",
        recipe="node-check-static.v1",
        image=runner.POLICY["image"],
        browser=qa.BROWSER,
        dependencies=[],
        state_schema=1,
        files=inventory,
        tree=sha(runner.canonical(inventory)),
        distribution=distribution,
        verification=dict(negative=True, distribution=distribution),
        proposal=dict(receipt="a" * 64),
    )
    return dict(files=files, manifest=manifest)


def check_origin(clients):
    from product_runner import canonical
    from verify_product import verify_module, sha

    bundle = module_fixture()
    control = canonical(bundle)
    assert verify_module(control, sha(control))["app.mjs"]
    for client in clients:
        bundle["manifest"]["origin"] = client
        raw = canonical(bundle)
        try:
            verify_module(raw, sha(raw))
        except ValueError:
            continue
        raise AssertionError("accepted client output as a sealed module")
