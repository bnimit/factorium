-- One immutable intake revision per project brief inside the existing workspace.
CREATE TABLE factory_projects (
 tenant text NOT NULL, project text NOT NULL, issue text NOT NULL,
 revision bigint NOT NULL DEFAULT 1 CHECK (revision=1),
 author text NOT NULL, created timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(tenant,project,issue),
 FOREIGN KEY(tenant,project,issue,revision) REFERENCES revisions,
 FOREIGN KEY(tenant,author) REFERENCES identities(tenant,actor)
);
ALTER TABLE factory_projects ENABLE ROW LEVEL SECURITY;
ALTER TABLE factory_projects FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON factory_projects USING (scoped(tenant,project));
GRANT INSERT,SELECT ON factory_projects TO factorium_app;
