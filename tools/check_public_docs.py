"""Check staged documentation or every revision being published, without a private checkout."""

import argparse
from pathlib import PurePosixPath
import re
import subprocess
import sys

# Review new publication paths explicitly. Product planning is a user-facing feature.
PUBLIC_DOCS = {
    "fixtures/product-starters/web/README.md",
    "fixtures/local-build/portable/README.md",
    "fixtures/creator-handoff/README.md",
    "fixtures/creator-handoff/GUIDE.md",
    "fixtures/creator-handoff/ARCHITECTURE.md",
    "AGENTS.md",
    "README.md",
    "docs/accounts.md",
    "docs/ai.md",
    "docs/development.md",
    "docs/engineering.md",
    "docs/github.md",
    "docs/operations.md",
    "docs/planning.md",
    "docs/products.md",
}
PUBLIC_ASSETS = {
    "fixtures/product-starters/web/index.html",
    "fixtures/product-starters/browser-local-v1/index.html",
    "fixtures/product-starters/module/index.html",
    "apps/console/index.html",
    "crates/pilot/web/index.html",
    "crates/pilot/web/discovery.html",
    "crates/pilot/web/settings.html",
    "crates/pilot/web/prompts.html",
    "design/factorium-replay.png",
    "design/orchestration.html",
    "design/replay.json",
    "design/vivid.json",
}
DOC_TYPES = set(
    ".md .mdx .markdown .mdown .mkd .rst .txt .text .adoc .asciidoc .org .rtf "
    ".pdf .doc .docx .odt .ppt .pptx .key .pages .xlsx .xls .ods .odp .html "
    ".htm .drawio .mmd .mermaid .excalidraw .zip .tar .tgz .gz .7z .bundle".split()
)
PRIVATE_DIRS = {
    ".factorium",
    "blueprints",
    "private",
    "internal-docs",
    "plans",
    "roadmap",
    "proposals",
}
PRIVATE_FILENAME = re.compile(
    r"^(?:implementation[-_ ](?:plan|notes|handoff)|phase[-_ ]\d+[-_ ]proposal|roadmap)"
    r"(?:[-_ .]|$)"
)
PRIVATE_TEXT = re.compile(
    r"(?im)^[ \t]{0,3}#{1,6}[ \t]+.*?\b(?:implementation (?:plan|handoff|notes|log|sequence)"
    r"|engineering (?:handoff|blueprint)|internal (?:plan|design|documentation|roadmap)"
    r"|delivery plan|first build brief|verification record|milestone evidence"
    r"|phase[ \t]+\d+|F\d{2,}(?=[ \t]*[·:]))\b"
    r"|^\s*\*\*F\d{2,}\s+evidence\b"
    r"|\b(?:blueprints[/\\]|factorium-(?:internal|archive)\b)"
)


def git(*args):
    return subprocess.check_output(["git", "--no-replace-objects", *args])


def staged():
    for entry in git("ls-files", "--stage", "-z").split(b"\0"):
        if entry:
            meta, path = entry.split(b"\t", 1)
            mode, oid, _ = meta.split()
            yield path, mode, oid


def history(tips):
    if not tips:
        return
    if git("rev-parse", "--is-shallow-repository").strip() == b"true":
        raise SystemExit(
            "Full history is required. Fetch the missing history before publishing."
        )
    # Read additions and edits from every parent, including files deleted later.
    # Disabling rename detection also checks a known blob under a new filename.
    records = git(
        "log",
        "--format=",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "--root",
        "-m",
        "--diff-filter=AMT",
        "-z",
        *tips,
        "--",
    ).split(b"\0")
    pairs = iter(records[:-1])
    for meta in pairs:
        _, mode, _, oid, _ = meta.split()
        yield next(pairs), mode, oid


def outgoing():
    tips = set()
    for line in sys.stdin:
        _, oid, _, _ = line.split()
        if set(oid) == {"0"}:  # Ref deletion
            continue
        # A lightweight tag can refer directly to a blob or tree. Require a commit.
        tips.add(git("rev-parse", "--verify", oid + "^{commit}").strip().decode())
    return tips


def violation(path, mode, oid):
    if path in PUBLIC_DOCS:
        if mode != b"100644":
            return "public guides must be ordinary files"
        try:
            body = git("cat-file", "blob", oid).decode("utf-8-sig")
        except UnicodeDecodeError:
            return "public guides must use UTF-8"
        if PRIVATE_TEXT.search(body):
            return "internal document heading or reference"
        return None
    if path in PUBLIC_ASSETS:
        return None
    name = PurePosixPath(path.casefold())
    if (
        name.parts[0] in {"docs", "design"}
        or PRIVATE_DIRS.intersection(name.parts[:-1])
        or PRIVATE_FILENAME.match(name.name)
        or name.suffix in DOC_TYPES
    ):
        return "unapproved documentation or archive path"
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--staged", action="store_true")
    mode.add_argument(
        "--history", action="store_true", help="Check all ancestors of HEAD"
    )
    mode.add_argument(
        "--pre-push", action="store_true", help="Read Git push updates on stdin"
    )
    args = parser.parse_args()
    entries = (
        staged() if args.staged else history(outgoing() if args.pre_push else ["HEAD"])
    )
    failures = set()
    for raw_path, mode, oid in set(entries):
        path = raw_path.decode("utf-8", "surrogateescape")
        reason = violation(path, mode, oid)
        if reason:
            failures.add((path, reason))
    if failures:
        for path, reason in sorted(failures):
            print(f"{path!r}: {reason}", file=sys.stderr)
        raise SystemExit(
            "Keep planning and implementation records in the private documentation checkout. "
            "Review new product guide paths in tools/check_public_docs.py. "
            "Remove private material from every outgoing commit before pushing."
        )
    print("Public documentation checks passed.")


if __name__ == "__main__":
    main()
