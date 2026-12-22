CREATE TABLE github_repositories(
 tenant text NOT NULL,project text NOT NULL,realm text NOT NULL,installation bigint NOT NULL,
 repository bigint NOT NULL, name text NOT NULL, base text NOT NULL, active boolean NOT NULL, version bigint NOT NULL,
 PRIMARY KEY(tenant,project,realm,installation,repository), FOREIGN KEY(tenant,project) REFERENCES projects
);
ALTER TABLE github_repositories ENABLE ROW LEVEL SECURITY;
ALTER TABLE github_repositories FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON github_repositories USING(scoped(tenant,project));
GRANT SELECT,INSERT,UPDATE(active,version,name,base) ON github_repositories TO factorium_app;
