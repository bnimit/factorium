# Contributing to Factorium

Start with the [quick start](README.md#quick-start) and [developer guide](docs/development.md). Work from the repository root. Keep public instructions and examples current when behavior changes.

## Documentation

This repository is public. Publish only documentation of shipped features, setup, APIs, operation and contribution. A user guide to planning a project with Factorium belongs here.

Write all plans for Factorium, implementation records, design decisions, backlogs, handoffs, reviews and milestone evidence in the separate private sibling checkout. Its repository name is the product name followed by `-internal`. Read its instructions and verify its remote and visibility. Commit approved plans there before implementation and record progress and verification there at each milestone. If unavailable, report the blocker and keep private material out of this repository, including commit messages, pull requests, issues and release artifacts.

Enable the [local documentation checks](docs/development.md#publishing-documentation) and review every staged change. Do not push a branch that ever contained private documents, even if a later commit deleted them.

## Development

- Use the locked Rust workspace and the React and TypeScript console. Preserve stable role IDs, workflow dependencies and review subjects across the API, client and tests.
- Keep the orchestration canvas light with the [Vivid tokens](design/vivid.json). Check [offline interaction](design/orchestration.html) and [replay state](design/replay.json) together. Preserve keyboard navigation, reduced motion, zoom and reconnect behavior.
- Use fictional data and local services by default. Keep credentials, generated state, customer data and planning notes out of commits. Live model calls, repository writes, publishing and deployments require explicit authorization and the applicable approval checks.
- Run the [local checks](docs/development.md#local-checks) and relevant integration tests. Review the diff for permission changes, stale approvals, retries and unintended external effects. Report the commands run, results and remaining limitations.
