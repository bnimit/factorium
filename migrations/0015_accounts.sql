-- This local realm is restricted to the synthetic pilot. Seeded identities
-- cannot be claimed or reset through the password routes.
CREATE TABLE accounts (
 tenant text NOT NULL, project text NOT NULL, actor text PRIMARY KEY,
 email text NOT NULL UNIQUE, salt bytea NOT NULL, verifier bytea NOT NULL,
 enabled boolean NOT NULL DEFAULT true, version bigint NOT NULL DEFAULT 1,
 reset_hash bytea UNIQUE, reset_expires timestamptz,
 FOREIGN KEY(tenant,actor) REFERENCES identities(tenant,actor),
 FOREIGN KEY(tenant,project) REFERENCES projects,
 CHECK(tenant='fixture_tenant' AND project='visualizer-import-pilot' AND actor LIKE 'user-%'),
 CHECK(octet_length(salt)=16 AND octet_length(verifier)=32)
);
ALTER TABLE accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE accounts FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON accounts USING(scoped(tenant,project));
GRANT INSERT,SELECT,UPDATE(salt,verifier,reset_hash,reset_expires,enabled,version) ON accounts TO factorium_app;
GRANT INSERT ON identities TO factorium_app;
GRANT INSERT,UPDATE(role) ON memberships TO factorium_app;
GRANT UPDATE(expires) ON sessions TO factorium_app;
CREATE TABLE auth_limits(bucket bytea PRIMARY KEY,hits integer NOT NULL,until_at timestamptz NOT NULL);
GRANT SELECT,INSERT,UPDATE,DELETE ON auth_limits TO factorium_app;
