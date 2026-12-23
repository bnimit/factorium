# Local accounts

Use fictional data on one trusted computer. Follow the [build instructions](../README.md#create-a-project-locally) and run the following command in place of the factory launcher. For the managed GeoJSON example also prepare the [worker images](development.md#worker-images).

```sh
python3 -B tools/phase2.py --demo --keep-data --temporal temporal
```

Open the printed Accounts URL or select **Account / Sign in** on the served console. Opening an HTML file directly only shows the offline replay. Use a synthetic address such as alex@example.test and a unique test password. New accounts immediately receive viewer access to the synthetic project. The profile lists recent runs. Operators can start the GeoJSON sample from this page or choose **New project** for [project-specific planning](planning.md#quick-plans). Factory briefs and their run summaries require a workspace role above viewer.

- Select **Forgot password?** to request a recovery link. Open the newest matching text file inside the local mailbox folder printed at startup. Follow the link in the same running instance. No email leaves the machine. The link expires after 15 minutes. A new request invalidates the previous link.
- Open **Account** to change your password or sign out. Password changes, resets, role edits and suspension expire all affected sessions. Sign-out expires the current session. Browser profiles using the same loopback host share cookies across ports. Use separate browser profiles for different identities.
- For administration, open the five-minute, single-use admin link printed at startup in a separate browser profile, then select **Account → Project members**. Assign viewer, editor or operator and save. Clear **Enabled** to suspend and restore it to re-enable. A stale membership version requires a refresh. Administrator and independent approver remain seeded roles. A password user cannot grant themselves a role. Demo assertions cannot sign in as registered accounts.
- Stop the launcher with Ctrl-C before restarting. The optional persistent mode reuses the private, git-ignored `.factorium/local` directory, including PostgreSQL, Temporal history, fake effects and the recovery mailbox. Use one launcher per directory. If an interrupted launcher leaves its private PostgreSQL instance running, confirm the launcher is gone and check `pg_ctl -D "$PWD/.factorium/local/db" status` before stopping that instance with `pg_ctl -D "$PWD/.factorium/local/db" -m fast -w stop`. Omit `--keep-data` for a disposable demo. Never share the directory, recovery files or printed demo links.

## HTTP and verification

All account endpoints are under `/v1/accounts`. Send JSON and the `X-Factorium: local` header on POST. Successful signup and login issue the same 30-minute HttpOnly SameSite=Strict cookie as local assertion sign-in.

| Route | Input and behavior |
|---|---|
| POST signup, login | Email and password. Signup requires 15–256 characters. Addresses are normalized to lowercase |
| GET me | Session identity, current project role and up to ten recent runs |
| POST logout | Invalidate the current session |
| POST forgot | Email. Respond generically for unknown addresses |
| POST reset | Single-use token and new password |
| POST password | Current password in `current` and new password in `password` |
| GET members, POST members | Seeded admin only. Submit actor, enabled, role and expected version |

The server uses ring PBKDF2-HMAC-SHA256 with 600,000 iterations, a fresh 16-byte salt and a 32-byte verifier. The recovery token digest lives in PostgreSQL. Limits allow ten requests per five-minute window per identifier for signup, login, recovery requests and password changes. Audit records exclude passwords and reset links. See the OWASP guides on [password storage](https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html) and [password recovery](https://cheatsheetseries.owasp.org/cheatsheets/Forgot_Password_Cheat_Sheet.html).

Run `python3 -B tools/accounts.py` after building. It exercises the database and HTTP lifecycle, expiry, reuse, revocation, stale edits, rate limits, migration replay, restart login, and desktop and narrow-screen Chrome flows.

This loopback implementation assumes one trusted development machine. Email ownership verification, real mail delivery, invitations, managed enterprise identity, MFA, production abuse controls, TLS, secure cookies and retention enforcement remain open. Use no real customer or repository data.

See [GitHub sign-in and repository access](github.md) to link an existing account.
