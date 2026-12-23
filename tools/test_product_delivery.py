"""Exercise installation scoping without network access or real credentials."""
from unittest import TestCase, main
from unittest.mock import patch

from product_delivery import GitHub


class InstallationTests(TestCase):
    @patch(
        "http.client.HTTPSConnection",
        side_effect=AssertionError("unexpected external request"),
    )
    @patch.dict("os.environ", {"PRODUCT_APP_JWT_FILE": "fixture"})
    @patch("pathlib.Path.read_text", return_value="fictional")
    def test_installation(self, _file, _network):
        scopes = {
            "create": {"administration": "write"},
            "initial": {"contents": "write"},
            "branch": {"contents": "write"},
            "draft": {"contents": "read", "pull_requests": "write"},
        }
        for kind, permissions in scopes.items():
            for fault in (
                "none",
                "missing",
                "extra",
                "suspended",
                "wrong_org",
                "wrong_id",
                "disabled",
                "selection",
            ):
                with self.subTest(kind=kind, fault=fault):
                    self.check_scope(kind, permissions, fault)

    def check_scope(self, kind, permissions, fault):
        intent = dict(
            app_id=82,
            owner_id=81,
            installation=83,
            live=fault != "disabled",
            action=dict(kind=kind, repository=91, account="example", name="trial"),
        )
        meta = dict(
            id=83,
            app_id=82,
            account=dict(id=81, login="example", type="Organization"),
            repository_selection="all",
        )
        grant = dict(permissions=dict(permissions, metadata="read"), token="fictional")
        selected = dict(total_count=1, repositories=[dict(id=91)])
        if fault == "missing":
            grant["permissions"] = {}
        if fault == "extra":
            grant["permissions"]["checks"] = "write"
        if fault == "suspended":
            meta["suspended_at"] = "yes"
        if fault == "wrong_org":
            meta["account"]["id"] = 7
        if fault == "wrong_id":
            meta["id"] = 9
        if fault == "selection":
            meta["repository_selection"] = "selected"
            selected["total_count"] = 10

        client = GitHub()
        with patch.object(
            client, "request", side_effect=[meta, grant, selected]
        ) as request:
            if fault != "none":
                with self.assertRaises(ValueError):
                    client.authorize(intent)
                if fault == "disabled":
                    request.assert_not_called()
                return
            client.authorize(intent)
            self.assertEqual(client.remote, "https://github.com/example/trial.git")
            expected = {"permissions": permissions}
            if kind != "create":
                expected["repository_ids"] = [91]
            self.assertEqual(
                request.call_args_list[1].args,
                ("POST", "/app/installations/83/access_tokens", expected),
            )
            self.assertEqual(request.call_count, 2 if kind == "create" else 3)


if __name__ == "__main__":
    main()
