CREATE TABLE github_issues(
 tenant text NOT NULL,project text NOT NULL,realm text NOT NULL,installation bigint NOT NULL,
 repository bigint NOT NULL,number bigint NOT NULL,revision bigint NOT NULL,
 snapshot jsonb NOT NULL, recorded timestamptz DEFAULT now(),
 PRIMARY KEY(tenant,project,realm,installation,repository,number,revision),
 FOREIGN KEY(tenant,project,realm,installation,repository) REFERENCES github_repositories
);
CREATE TABLE github_deliveries(
 tenant text NOT NULL,project text NOT NULL,realm text NOT NULL,installation bigint NOT NULL,
 repository bigint NOT NULL,delivery text NOT NULL,digest text NOT NULL,received timestamptz DEFAULT now(),
 PRIMARY KEY(tenant,project,realm,installation,delivery),
 FOREIGN KEY(tenant,project,realm,installation,repository) REFERENCES github_repositories
);
DO $$
DECLARE tbl text;
BEGIN
 FOREACH tbl IN ARRAY ARRAY['github_issues','github_deliveries'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',tbl);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',tbl);
    EXECUTE format('CREATE POLICY project_scope ON %I USING (scoped(tenant,project))',tbl);
 END LOOP;
END $$;
GRANT SELECT,INSERT ON github_issues,github_deliveries TO factorium_app;
