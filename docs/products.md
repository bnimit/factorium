# Product workspace

Open **Product workspace** on the pilot home page as the operator. Enter an idea, the outcome someone needs and anything you want to exclude. Wait for **Saved** before leaving. Confirm the goal when it reads correctly. No model key or connected repository is needed for manual planning.

**Open discovery** continues the same draft. Preview the selected text, model and maximum charge there before asking for help. You can withdraw a pending request or continue manually after rejection. Reviewers use their own Discovery sessions. The local demo uses simulated identities and replies. Use fictional data.

**Inspect history** shows saved versions. A conflict keeps your edit on screen. Open the comparison link and copy any changes you need before reloading. Changing the original note clears answers and evidence. Replacing sources retires older content. Revisions are retained for up to 30 days each. Save limits are 100 drafts and 100 normal revisions per draft.

To reuse a discovery file, open it in a new idea, verify the checksum, select the proposed goal and review the exact words to copy. Remove sensitive details. Enter exclusions yourself and confirm again. File contents never grant approval.

## Operator setup

Enable discovery and add `"products":{"workspace":true}` to the pilot policy. Apply the pilot migration before starting the service. Build the console assets first. A standalone release needs `products.js` and `products.css` in `/opt/factorium/`. Serve `/products` and both assets on the same pilot origin. Require the gateway to inject short-lived MFA assertions with a matching `project` claim for **all** pilot API requests including GET. Strip incoming credentials and require same-origin requests and `X-Factorium: pilot`. An admin stop locks the workspace. Renew access and reconnect to resume.

POST JSON with `action` set to `create` at `/v1/products` or `edit` at `/v1/products/{id}/commands`. Send a fresh UUID as `command_id`, `expected_revision` (zero on create), `note`, `goal` and `excluded`. Creation always starts unconfirmed. Only send `confirmed: true` on explicit confirmation. Retry identical requests with the same ID. A 409 requires reviewing the current state. Read the draft at `/v1/products/{id}`. Poll its `/events?after=N` endpoint with the last cursor to detect changes without transferring draft text.
