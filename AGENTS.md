# Contributing to Factorium

Start with the [quick start](README.md#quick-start) and [developer guide](docs/development.md). Work from the repository root. Keep public instructions and examples current when behavior changes.

- Use the locked Rust workspace and the React and TypeScript console. Preserve stable role IDs, workflow dependencies and review subjects across the API, client and tests.
- Keep the orchestration canvas light with the [Vivid tokens](design/vivid.json). Check [offline interaction](design/orchestration.html) and [replay state](design/replay.json) together. Preserve keyboard navigation, reduced motion, zoom and reconnect behavior.
- Use fictional data and local services by default. Keep credentials, generated state, customer data and planning notes out of commits. Live model calls, repository writes, publishing and deployments require explicit authorization and the applicable approval checks.
- Run the [local checks](docs/development.md#local-checks) and relevant integration tests. Review the diff for permission changes, stale approvals, retries and unintended external effects. Report the commands run, results and remaining limitations.
