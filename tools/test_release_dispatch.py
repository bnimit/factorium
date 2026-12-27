"""Release CLI regression. Disposable database and keys, no outbound transport."""
from concurrent.futures import ThreadPoolExecutor
import json
import subprocess
import time

from creation_worker import sign
from phase6 import fixture, sql
from product_runner import canonical, sha
from test_creation_evidence import Destination, Experiment, pin
from test_creation_worker import fresh_key


def driver():
    built = subprocess.run(
        [
            "cargo",
            "test",
            "--release",
            "--offline",
            "--locked",
            "-p",
            "factorium-pilot",
            "--bin",
            "factorium-pilot",
            "--no-run",
            "--message-format=json",
        ],
        stdout=subprocess.PIPE,
        check=True,
        text=True,
    )
    return next(
        doc["executable"]
        for doc in map(json.loads, built.stdout.splitlines())
        if doc.get("executable") and doc.get("profile", {}).get("test")
    )


class Release(Experiment):
    command = "trial-dispatch"

    def register(self):
        from trial_flow import scope_for, provision

        self.scope.update(
            origin="live",
            region="fictional",
            endpoint="https://api.openai.com/v1/responses",
        )
        self.scope["tariff"]["model"] = "gpt-pinned"
        super().register()
        self.owner = fresh_key(self.root, "owner")[0]
        self.overlay = scope_for(self) | {"origin": "live"}
        provision(self, self.overlay)
        self.secret = self.root / "binding.key"
        self.secret.write_bytes(b"fictional-release-credential")
        self.secret.chmod(0o600)
        (self.root / "gateway.pem").chmod(0o600)

    def invoke(self, msg, fail=False, *, command=None, lost=False):
        if command is None:
            command = "trial-review" if msg["action"] == "preview" else self.command
        result = subprocess.run(
            [self.binary, "--ignored", "--nocapture", "release_command_probe"],
            input=canonical(msg),
            capture_output=True,
            timeout=15,
            env=self.env
            | {
                "PROBE_ROOT": str(self.root),
                "PROBE_COMMAND": command,
                "PROBE_RESPONSE": "lost" if lost else "received",
            },
        )
        assert result.returncode == 0 and b"1 passed" in result.stdout
        assert b"fictional-release-credential" not in result.stdout + result.stderr
        [line] = [
            row for row in result.stdout.splitlines() if row.startswith(b"PROBE ")
        ]
        value = json.loads(line[6:])
        assert fail is None or (value is None) == fail, (command, msg["action"], fail)
        return value

    def authorize(self, **edits):
        quote = self.last["quote"]
        grant = dict(
            schema="trial.activation.v1",
            scope=pin(self.overlay),
            subject=pin(quote),
            binding=self.scope["binding"],
            generation=self.overlay["binding_generation"],
            key_sha256=sha(self.secret.read_bytes()),
            maximum=quote["maximum"],
            issued_ms=self.overlay["issued_ms"],
            expires_ms=self.overlay["expires_ms"],
        )
        grant.update(edits)
        (self.root / "activation.json").write_bytes(
            canonical(
                {
                    "owner": sign(self.owner, grant),
                    "custodian": sign(self.keys["custodian"][0], grant),
                }
            )
        )


def check_release(binary, lost):
    from trial_flow import provision, statement

    with fixture(remote=Destination) as f:
        t = Release(f)
        t.binary = binary
        proposal = t.prepare()
        quote = t.last["quote"]
        lease = pin(quote)
        dispatch = dict(action="dispatch", input=proposal["input"], lease=lease)
        calls = t.root / "probe.calls"
        assert t.invoke(proposal, command="trial-review") == {
            "verified": True,
            "dispatch": False,
            "subject": lease,
        }
        t.invoke(proposal, True)
        for edits in [
            dict(expires_ms=int(time.time() * 1000) - 1),
            dict(generation=4),
            dict(subject="a" * 64),
            dict(maximum=1),
        ]:
            t.authorize(**edits)
            t.invoke(proposal, True)
        t.authorize()
        activation = t.root / "activation.json"
        signed = json.loads(activation.read_bytes())
        activation.write_bytes(canonical(signed | {"owner": signed["custodian"]}))
        t.invoke(proposal, True)
        activation.write_bytes(canonical(signed))
        provision(t, t.overlay | {"origin": "fixture"})
        t.invoke(proposal, True)
        provision(t, t.overlay)
        t.invoke(proposal | {"reviewer": proposal["operator"]}, True)
        assert sql(t.pg, "SELECT count(*) FROM module_attempt") == "0"
        assert t.invoke(proposal)["lease"] == lease
        # An idempotent retry must refer to the same authorization, even if
        # both owners signed a replacement for a different time window.
        assert t.invoke(proposal)["lease"] == lease
        t.authorize(expires_ms=t.overlay["expires_ms"] - 1)
        t.invoke(proposal, True)
        t.invoke(dispatch, True)
        activation.write_bytes(canonical(signed))
        for marker in ["STOP", "QUARANTINE"]:
            (t.root / marker).touch()
            t.invoke(dispatch, True)
            (t.root / marker).unlink()
        for command in ["trial-review", "module-evaluate"]:
            t.invoke(dispatch, True, command=command)
        t.invoke(dispatch | {"input": dispatch["input"] | {"brief": "changed"}}, True)
        provision(t, t.overlay | {"binding_generation": 4})
        t.invoke(dispatch, True)
        provision(t, t.overlay)
        (t.root / "authority.json").unlink()
        t.invoke(dispatch, True)
        statement(t, t.overlay, "authority", "custodian")
        secret = t.secret.read_bytes()
        t.secret.chmod(0o644)
        t.invoke(dispatch, True)
        t.secret.chmod(0o600)
        t.secret.write_bytes(secret + b"x")
        t.invoke(dispatch, True)
        t.secret.write_bytes(secret)
        assert not calls.exists()
        assert sql(t.pg, "SELECT state FROM module_attempt") == "reserved"

        def compete(_):
            return t.invoke(dispatch, None, lost=lost)

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(compete, range(2)))
        assert results.count(None) == 1
        [result] = [x for x in results if x]
        assert result["state"] == "held"
        if lost:
            turn = result["receipt"]["payload"]
            assert turn["outcome"] == "uncertain" and turn["micros"] is None
        else:
            turn = result["gateway"]["payload"]["turn"]
            assert turn["outcome"] == "received" and turn["micros"] == 150
            assert turn["provider_id"].startswith("fixture-")
        assert turn["effect"] == lease and turn["subject"] == pin(quote["review"])
        t.invoke(dispatch, True)
        t.invoke(proposal, True)
        decision = sign(t.keys["operator"][0], ["withdraw", t.pin])
        activation.unlink()
        t.secret.unlink()
        assert (
            t.invoke(dict(action="withdraw", decision=decision))["state"] == "withdrawn"
        )
        t.invoke(dispatch, True)
        assert calls.read_text().splitlines() == [quote["request"]]
        assert (
            sql(t.pg, "SELECT reserved FROM module_attempt WHERE state='held'")
            == "60672"
        )


def release_dispatch(args):
    binary = driver()
    for case in ("owner", "expiry", "withdraw", "late"):
        check_revocation(binary, case)
    for lost in [False, True]:
        check_release(binary, lost)
    print("PASS release gate, denial, competing dispatch and uncertain hold")


def release_pair(args):
    """A change must match an independently replayed, settled original."""
    from test_creation_evidence import BRIEF, CHANGE
    from trial_flow import statement
    from creation_worker import checked

    binary = driver()
    with fixture(remote=Destination) as f:
        t = Release(f)
        t.binary = binary
        original = t.prepare()
        t.authorize()
        first = t.invoke(original)["lease"]
        received = t.dispatch(first)
        event = checked(t.trust["gateway"], received["gateway"])
        source = received["response"]["answer"]["next"]
        usage = dict(
            schema="module.usage.v1",
            scope=t.pin,
            lease=first,
            request=t.last["quote"]["request"],
            message_id="fixture-original",
            input_tokens=25,
            output_tokens=5,
            micros=150,
        )
        t.settle(usage | {"micros": 151}, True)
        settlement = t.settle(usage)
        assert settlement == t.settle(usage)
        data = dict(brief=BRIEF, prior=source, change=CHANGE)

        def preview(role, inputs, fail=False):
            access = sign(
                t.keys[role][0], ["trial-preview", pin(t.overlay), role, pin(inputs)]
            )
            return t.invoke(
                dict(action="preview", role=role, input=inputs, access=access), fail
            )

        preview("operator", data | {"prior": source + " "}, True)
        t.last = preview("operator", data)
        assert t.last == preview("reviewer", data)
        q = t.last["quote"]
        assert q["original"] == dict(
            lease=first,
            tree=event["tree"],
            response=event["response"],
            settlement=pin(settlement),
        )
        acceptance = sign(
            t.keys["operator"][0],
            dict(
                schema="module.accept.v1",
                scope=t.pin,
                stage=0,
                tree=event["tree"],
                lease=first,
                observed=sha(b"fictional observation"),
            ),
        )
        baseline = sign(
            t.keys["verifier"][0],
            dict(
                schema="trial.change.v2",
                subject=pin(q),
                acceptance=acceptance,
                suite=t.scope["suites"][0],
                passed=True,
            ),
        )
        proposal = dict(
            action="reserve",
            input=data,
            baseline=baseline,
            **{
                r: sign(t.keys[r][0], dict(action="send", role=r, quote=q))
                for r in ("operator", "reviewer")
            },
        )
        t.invoke(proposal, True)
        t.authorize()
        t.invoke(proposal, True)

        def replay(role="reproducer", **edits):
            payload = dict(
                schema="trial.original-replay.v1",
                scope=pin(t.overlay),
                subject=pin(q),
                original=q["original"],
                host=t.overlay["restore_host"],
                suite=t.scope["suites"][0],
                observation=sha(b"fictional replay"),
                passed=True,
            )
            (t.root / "original-replay.json").write_bytes(
                canonical(sign(t.keys[role][0], payload | edits))
            )

        replay("builder")
        t.invoke(proposal, True)
        for edits in [
            dict(passed=False),
            dict(host=t.overlay["host"]),
            dict(subject=first),
            dict(original=q["original"] | {"tree": sha(b"stale")}),
        ]:
            replay(**edits)
            t.invoke(proposal, True)
        replay()
        key = t.secret.read_bytes()
        t.secret.write_bytes(key + b"x")
        t.authorize()
        t.invoke(proposal, True)
        t.secret.write_bytes(key)
        t.authorize()
        second = t.invoke(proposal)["lease"]
        replay(observation=sha(b"replacement"))
        t.dispatch(second, True)
        replay()
        statement(t, t.overlay, "authority", "custodian")
        result = t.dispatch(second)
        t.dispatch(second, True)
        revised = checked(t.trust["gateway"], result["gateway"])
        assert revised["tree"] != event["tree"] and revised["quote"] == q
        assert result["response"]["answer"]["next"] != source
        next_usage = usage | dict(
            lease=second, request=q["request"], message_id="fixture-change"
        )
        t.settle(next_usage)
        assert (
            sql(
                t.pg,
                "SELECT count(*) FROM module_attempt WHERE state='settled' AND settled=150",
            )
            == "2"
        )
        assert (t.root / "probe.calls").read_text().splitlines() == [
            event["quote"]["request"],
            q["request"],
        ]
    print(
        "PASS two simulated release turns, exact parent, replay, pinned credential and settlement"
    )


def check_revocation(binary, case):
    with fixture(remote=Destination) as f:
        t = Release(f)
        t.binary = binary
        proposal = t.prepare()
        until = int(time.time() * 1000) + 2500
        t.authorize(**({"expires_ms": until} if case == "expiry" else {}))
        lease = t.invoke(proposal)["lease"]
        calls = t.root / "probe.calls"
        if case == "owner":
            t.owner = fresh_key(t.root, "owner")[0]
            t.authorize()
            t.dispatch(lease, True)
            assert not calls.exists()
        elif case == "expiry":
            t.env["PROBE_DELAY_UNTIL"] = str(until)
            # The hold has committed, but authority expires before transport.
            t.invoke(
                dict(action="dispatch", input=proposal["input"], lease=lease), None
            )
            assert not calls.exists()
            assert sql(t.pg, "SELECT state FROM module_attempt") == "held"
        else:
            if case == "late":
                t.invoke(
                    dict(action="dispatch", input=proposal["input"], lease=lease),
                    lost=True,
                )
            (t.root / "owner.pub").unlink()
            (t.root / "activation.json").unlink()
            t.secret.unlink()
            if case == "withdraw":
                (t.root / "gateway.pem").unlink()
            decision = sign(t.keys["operator"][0], ["withdraw", t.pin])
            t.invoke(dict(action="withdraw", decision=decision))
            assert (t.root / "STOP").exists()
            if case == "withdraw":
                assert sql(t.pg, "SELECT state FROM module_attempt") == "cancelled"
                assert not calls.exists()
            else:
                usage = dict(
                    schema="module.usage.v1",
                    scope=t.pin,
                    lease=lease,
                    request=t.last["quote"]["request"],
                    message_id="fixture-late",
                    input_tokens=25,
                    output_tokens=5,
                    micros=150,
                )
                assert t.settle(usage) == t.settle(usage)
                assert (
                    sql(t.pg, "SELECT count(*) FROM module_audit WHERE event='settled'")
                    == "1"
                )
                assert len(calls.read_text().splitlines()) == 1
