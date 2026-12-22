CREATE TABLE github_flows(
 state_hash bytea PRIMARY KEY, browser_hash bytea NOT NULL, verifier text NOT NULL,
 realm text NOT NULL, session_hash bytea, expires timestamptz NOT NULL
);
GRANT INSERT,SELECT,DELETE ON github_flows TO factorium_app;
CREATE TABLE github_identities(
 tenant text NOT NULL, project text NOT NULL, realm text NOT NULL, github_id bigint NOT NULL CHECK(github_id>0),
 actor text NOT NULL REFERENCES accounts(actor), login text NOT NULL,
 PRIMARY KEY(tenant,project,realm,github_id), UNIQUE(tenant,project,realm,actor),
 FOREIGN KEY(tenant,project,actor) REFERENCES memberships
);
ALTER TABLE github_identities ENABLE ROW LEVEL SECURITY;
ALTER TABLE github_identities FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON github_identities USING(scoped(tenant,project));
GRANT INSERT,SELECT,DELETE ON github_identities TO factorium_app;
