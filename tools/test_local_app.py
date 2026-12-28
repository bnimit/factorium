"""Exercise the browser-to-database path with fictional data only."""
import json
import subprocess
import tempfile
from pathlib import Path
from urllib.request import Request, urlopen
from urllib.error import HTTPError


def call(url, path="/entries", body=None):
    origin, key = url.split("/#")
    try:
        with urlopen(
            Request(
                origin + path, data=body, headers={"Authorization": "Bearer " + key}
            ),
            timeout=30,
        ) as r:
            return r.status, json.load(r)
    except HTTPError as e:
        return e.code, None


def local_slice(args):
    from local_app import Workspace, build

    lifecycle()

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        from product_runner import sha, PINS

        assert json.loads(Path("config/product-profiles.json").read_bytes())[
            "creator_runtime"
        ]["starter"] == sha(PINS)
        package = build()

        def browser(stage):
            subprocess.run(
                ["node", "apps/console/local-app-test.mjs", stage],
                input=json.dumps([trial.link, trial.app_link]).encode(),
                check=True,
                timeout=115,
            )

        with Workspace(root, package) as trial:
            browser("launch")
            assert trial.worker is not None
            url = trial.app_link
            assert call(url + "bad")[0] == 403
            assert call(trial.link)[0] == 404
            invalid = dict(day="2026-02-30", mood=9, note="", revision=0)
            assert call(url, body=json.dumps(invalid).encode())[0] == 422
            assert trial.worker.count() == 0
            browser("save")
            assert trial.worker.count() == 1
            row = trial.worker.rows()[0]
            assert row["note"] == "First light on the hillside."
            original = json.dumps(dict(row, revision=0)).encode()
            assert call(url, body=original) == (200, row)
            assert (
                call(
                    url,
                    body=json.dumps(dict(row, note="different", revision=0)).encode(),
                )[0]
                == 409
            )
            assert trial.worker.count() == 1

            def stopped(body):
                if body is not None:
                    trial.worker.stop_api()
                return request(body)

            request = trial.worker.request
            trial.worker.request = stopped
            browser("failed")
            assert trial.worker.rows() == [row]
            assert call(trial.link, "/close", b"")[0] == 200
            assert call(url)[0] == 403
            assert b"hillside" not in trial.store.snapshot.read_bytes()
        with Workspace(root, package) as trial:
            trial.open()
            browser("restored")
            assert trial.worker.count() == 2 and [
                row["revision"] for row in trial.worker.rows()
            ] == [2, 1]
            current = trial.app_link
            trial.until = 0
            assert call(current)[0] == 403
            assert not trial.worker
            trial.store.snapshot.write_bytes(b"damaged")
            try:
                trial.open()
            except subprocess.CalledProcessError:
                pass
            else:
                raise AssertionError("corrupt snapshot accepted")
            assert trial.status()["blocked"]
            trial.delete()
            assert not trial.store.key.exists() and not trial.store.snapshot.exists()
        print(
            "Journal passed browser, API, database, retry, stop, restore, expiry and deletion checks."
        )


def lifecycle():
    import time
    from unittest.mock import patch
    from local_app import Store, Workspace
    from local_worker import Worker

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        package = {"tree": "a"}
        with Workspace(root, package) as w:
            w.store.restore()
            w.store.expires = int(time.time()) + 3600
            w.store.save([{"fictional": 1}])
            deadline = w.store.expires
            with patch.object(Worker, "start", side_effect=RuntimeError), patch.object(
                Worker, "cleanup"
            ):
                try:
                    w.open()
                except RuntimeError:
                    pass
                assert not w.status()[
                    "blocked"
                ], "setup failure quarantined a good snapshot"
        store = Store(root, "a")
        assert store.expires == deadline
        store.snapshot.unlink()
        try:
            store.restore()
        except ValueError:
            pass
        else:
            raise AssertionError("accepted a missing snapshot")
        store.lock.close()
    with tempfile.TemporaryDirectory() as tmp:
        with Workspace(Path(tmp), package) as w:
            with patch.object(Worker, "start", side_effect=RuntimeError), patch.object(
                Worker, "cleanup", side_effect=RuntimeError
            ):
                try:
                    w.open()
                except RuntimeError:
                    pass
                assert w.status()["blocked"]
    with tempfile.TemporaryDirectory() as tmp:
        store = Store(Path(tmp), "a")
        store.restore()
        store.save([])
        until = store.expires
        store.lock.close()
        with patch("time.time", return_value=until + 1):
            store = Store(Path(tmp), "a")
            assert not store.snapshot.exists() and not store.key.exists()
            store.lock.close()
