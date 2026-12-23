-- Scope is identical to the workspace. Draft visibility is owner-only in the API.
CREATE TABLE ideas (
 tenant text NOT NULL, project text NOT NULL, id text NOT NULL,
 author text NOT NULL, version bigint NOT NULL CHECK (version>0),
 state jsonb NOT NULL, changed timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY (tenant,project,id),
 FOREIGN KEY (tenant,project) REFERENCES projects,
 FOREIGN KEY (tenant,author) REFERENCES identities(tenant,actor)
);
CREATE TABLE idea_events (
 tenant text NOT NULL, project text NOT NULL, id text NOT NULL, version bigint NOT NULL,
 actor text NOT NULL, action text NOT NULL, digest text NOT NULL,
 recorded timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(tenant,project,id,version),
 FOREIGN KEY(tenant,project,id) REFERENCES ideas ON DELETE CASCADE
);
ALTER TABLE ideas ENABLE ROW LEVEL SECURITY;
ALTER TABLE ideas FORCE ROW LEVEL SECURITY;
ALTER TABLE idea_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE idea_events FORCE ROW LEVEL SECURITY;
CREATE POLICY workspace ON ideas USING (scoped(tenant,project));
CREATE POLICY workspace ON idea_events USING (scoped(tenant,project));
GRANT SELECT,INSERT,UPDATE,DELETE ON ideas TO factorium_app;
GRANT SELECT,INSERT ON idea_events TO factorium_app;
