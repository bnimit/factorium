"""One separately approved private GitHub effect or read-only reconciliation."""
import argparse
import base64
import http.client
import json
import os
from pathlib import Path
import subprocess
import tempfile
from urllib.parse import urlencode
from uuid import UUID
from verify_product import require, verify, clean_build
import product_runner as runner


class GitHub:
    def request(self, method, path, body=None, missing=False):
        connection = http.client.HTTPSConnection("api.github.com", timeout=10)
        try:
            connection.request(
                method,
                path,
                None if body is None else runner.canonical(body),
                {
                    "Authorization": "Bearer " + self.token,
                    "User-Agent": "private-product-delivery",
                    "Accept": "application/vnd.github+json",
                    "Content-Type": "application/json",
                    "X-GitHub-Api-Version": "2026-03-10",
                },
            )
            result = connection.getresponse()
            if missing and result.status == 404:
                return None
            require(result.status in (200, 201))
            data = result.read(524289)
            require(len(data) <= 524288)
            return json.loads(data)
        finally:
            connection.close()

    def authorize(self, intent):
        require(intent["live"])
        self.token = Path(os.environ["PRODUCT_APP_JWT_FILE"]).read_text().strip()
        installation = str(intent["installation"])
        app = self.request("GET", "/app/installations/" + installation)
        dest = intent["action"]
        require(
            app["app_id"] == intent["app_id"]
            and app["id"] == intent["installation"]
            and app["account"]["id"] == intent["owner_id"]
            and app["account"]["login"] == dest["account"]
            and app["account"]["type"] == "Organization"
            and not app.get("suspended_at")
        )
        create = dest["kind"] == "create"
        if create:
            require(app["repository_selection"] == "all")
        scope = {
            "create": {"administration": "write"},
            "initial": {"contents": "write"},
            "branch": {"contents": "write"},
            "draft": {"contents": "read", "pull_requests": "write"},
        }[dest["kind"]]
        body = {"permissions": scope}
        if not create:
            body["repository_ids"] = [dest["repository"]]
        grant = self.request(
            "POST", "/app/installations/" + installation + "/access_tokens", body
        )
        require(
            {k: v for k, v in grant["permissions"].items() if k != "metadata"} == scope
            and grant["permissions"].get("metadata", "read") == "read"
        )
        self.token = grant["token"]
        if not create:
            selected = self.request("GET", "/installation/repositories?per_page=2")
            require(
                selected["total_count"] == 1
                and selected["repositories"][0]["id"] == dest["repository"]
            )
        self.slug = dest["account"] + "/" + dest["name"]
        self.path = "/repos/" + self.slug
        self.remote = "https://github.com/" + self.slug + ".git"
        self.git_header = (
            "Authorization: Basic "
            + base64.b64encode(("x-access-token:" + self.token).encode()).decode()
        )

    def repository(self):
        return self.request("GET", self.path, missing=True)

    def create(self, dest, marker):
        self.request(
            "POST",
            "/orgs/" + dest["account"] + "/repos",
            dict(name=dest["name"], private=True, description=marker, auto_init=False),
        )

    def pulls(self, dest):
        params = urlencode(
            dict(
                head=dest["account"] + ":" + dest["branch"],
                base=dest["base"],
                state="all",
                per_page=2,
            )
        )
        return self.request("GET", self.path + "/pulls?" + params)

    def draft(self, dest, marker):
        self.request(
            "POST",
            self.path + "/pulls",
            dict(
                title="Review private browser product",
                head=dest["branch"],
                base=dest["base"],
                draft=True,
                body=marker,
            ),
        )


class Repository:
    def __init__(self, forge, work, files):
        self.work = Path(work)
        self.forge = forge
        self.env = dict(
            runner.ENV,
            HOME=work,
            GIT_CONFIG_NOSYSTEM="1",
            GIT_TERMINAL_PROMPT="0",
            GIT_AUTHOR_NAME="Product delivery",
            GIT_COMMITTER_NAME="Product delivery",
            GIT_AUTHOR_EMAIL="delivery@example.invalid",
            GIT_COMMITTER_EMAIL="delivery@example.invalid",
        )
        if forge.git_header:
            self.env.update(
                GIT_CONFIG_COUNT="2",
                GIT_CONFIG_KEY_0="http.https://github.com/.extraheader",
                GIT_CONFIG_VALUE_0=forge.git_header,
                GIT_CONFIG_KEY_1="http.followRedirects",
                GIT_CONFIG_VALUE_1="false",
            )
        self.git("init", "-q", "--template=", "-b", "scratch")
        for name, data in files.items():
            path = self.work / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(data)
        self.git("add", "--", ".")
        self.tree = self.git("write-tree")

    def git(self, *args):
        return (
            subprocess.run(
                ["git", *args],
                cwd=self.work,
                env=self.env,
                check=True,
                capture_output=True,
                timeout=30,
            )
            .stdout.decode()
            .strip()
        )

    def heads(self, initial=False):
        refs = self.git(
            "ls-remote", "--refs" if initial else "--heads", self.forge.remote
        )
        heads = {}
        for line in refs.splitlines():
            oid, ref = line.split()
            require(ref.startswith("refs/heads/"))
            heads[ref.removeprefix("refs/heads/")] = oid
        return heads

    def fetch(self, branch, expected):
        self.git(
            "fetch", "--no-tags", "--depth=1", self.forge.remote, "refs/heads/" + branch
        )
        require(self.git("rev-parse", "FETCH_HEAD") == expected)
        return self.git("rev-parse", "FETCH_HEAD^{tree}")

    def commit(self, dest, marker):
        parent = ["-p", dest["revision"]] if dest["revision"] else []
        return self.git("commit-tree", self.tree, *parent, "-m", marker)

    def push(self, dest, marker):
        commit = self.commit(dest, marker)
        ref = "refs/heads/" + dest["branch"]
        # The compare-and-create lease requires a missing ref, including on races.
        self.git(
            "push",
            "--porcelain",
            "--force-with-lease=" + ref + ":",
            self.forge.remote,
            commit + ":" + ref,
        )


def observe(forge, repo, intent, before):
    dest = intent["action"]
    kind = dest["kind"]
    marker = "Private product " + intent["subject"]
    remote = forge.repository()
    if before and kind == "create":
        require(remote is None)
        return lambda: forge.create(dest, marker)
    require(
        remote
        and remote["owner"]["id"] == intent["owner_id"]
        and remote["full_name"] == dest["account"] + "/" + dest["name"]
        and remote["visibility"] == "private"
        and remote["private"]
        and not remote["archived"]
        and not remote["disabled"]
    )
    receipt = dict(
        kind=kind,
        account=dest["account"],
        name=dest["name"],
        visibility="private",
        repository=remote["id"],
    )
    if kind == "create":
        require(remote["description"] == marker)
        return receipt
    require(remote["id"] == dest["repository"])
    heads = repo.heads(initial=kind == "initial")
    if kind == "initial":
        require(not heads if before else set(heads) == {dest["branch"]})
    else:
        require(
            remote["default_branch"] == dest["base"]
            and heads.get(dest["base"]) == dest["revision"]
        )
        require(repo.fetch(dest["base"], dest["revision"]) != repo.tree)
    if intent.get("acceptance") and kind != "draft":
        # Recreate the exact object ID on read-only recovery after a lost response.
        stamp = f"@{intent['accepted_at']} +0000"
        repo.env.update(GIT_AUTHOR_DATE=stamp, GIT_COMMITTER_DATE=stamp)
    if before and kind != "draft":
        require(dest["branch"] not in heads)
        return lambda: repo.push(dest, marker)
    head = heads[dest["branch"]]
    require(repo.fetch(dest["branch"], head) == repo.tree)
    parents = [
        line[7:]
        for line in repo.git("cat-file", "-p", head).split("\n\n")[0].splitlines()
        if line.startswith("parent ")
    ]
    require(parents == ([dest["revision"]] if dest["revision"] else []))
    receipt.update(branch=dest["branch"], head=head, package=intent["package"])
    if kind != "draft":
        if intent.get("acceptance"):
            require(head == repo.commit(dest, marker))
        require(repo.git("log", "-1", "--format=%B", head) == marker)
        return receipt
    require(head == dest["head"])
    pulls = forge.pulls(dest)
    if before:
        require(not pulls)
        return lambda: forge.draft(dest, marker)
    require(len(pulls) == 1)
    pr = pulls[0]
    require(pr["draft"] and pr["state"] == "open" and pr["body"] == marker)
    for side, ref, sha in [
        ("base", dest["base"], dest["revision"]),
        ("head", dest["branch"], dest["head"]),
    ]:
        require(
            pr[side]["ref"] == ref
            and pr[side]["sha"] == sha
            and pr[side]["repo"]["id"] == dest["repository"]
        )
    return dict(receipt, number=pr["number"], draft=True)


def deliver(call, subject, forge, rebuild=clean_build):
    handoff = call("inspect", subject=subject)
    intent = handoff["intent"]
    require(subject == intent["subject"])
    sending = intent["state"] != "granted"
    try:
        pin = intent.get("acceptance")
        require(not pin or not intent["live"])
        files = verify(
            base64.b64decode(handoff["archive"], validate=True), intent["package"], pin
        )
        if not sending:
            report = rebuild(files, pin) if pin else rebuild(files)
            require(report["tree"] == intent["tree"])
        forge.authorize(intent)
        with tempfile.TemporaryDirectory() as tmp:
            repo = Repository(forge, tmp, files)
            if not sending:
                effect = observe(forge, repo, intent, True)
                call("dispatch", subject=subject)
                sending = True
                effect()
            result = observe(forge, repo, intent, False)
    except (
        ValueError,
        KeyError,
        IndexError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
        http.client.HTTPException,
    ):
        return call("uncertain" if sending else "block", subject=subject)
    return call("confirm", subject=subject, receipt=result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("product", type=UUID)
    parser.add_argument("subject")
    parser.add_argument("--live", action="store_true", required=True)
    args = parser.parse_args()
    token = Path(os.environ["DELIVERY_ASSERTION_FILE"])
    call = runner.connect(
        int(os.environ["PILOT_PORT"]),
        lambda: token.read_text().strip(),
        "/v1/products/" + str(args.product) + "/forge",
    )
    print(deliver(call, args.subject, GitHub())["state"])


if __name__ == "__main__":
    main()
