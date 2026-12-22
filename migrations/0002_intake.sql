CREATE TABLE revisions(
    tenant text NOT NULL, project text NOT NULL, issue text NOT NULL,
    revision bigint NOT NULL CHECK(revision>0), digest text NOT NULL, snapshot jsonb NOT NULL,
    PRIMARY KEY(tenant,project,issue,revision),
    FOREIGN KEY(tenant,project) REFERENCES projects
);
CREATE TABLE work_items(
    tenant text NOT NULL, project text NOT NULL, issue text NOT NULL, revision bigint NOT NULL,
    PRIMARY KEY(tenant,project,issue),
    FOREIGN KEY(tenant,project,issue,revision) REFERENCES revisions
);
CREATE TABLE deliveries(
    tenant text NOT NULL, project text NOT NULL, installation text NOT NULL, delivery text NOT NULL,
    issue text NOT NULL, revision bigint NOT NULL,
    PRIMARY KEY(tenant,project,installation,delivery),
    FOREIGN KEY(tenant,project,issue,revision) REFERENCES revisions
);
DO $$
DECLARE tbl text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY['revisions','work_items','deliveries'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',tbl);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',tbl);
        EXECUTE format('CREATE POLICY project_scope ON %I USING (scoped(tenant,project))',tbl);
    END LOOP;
END $$;
GRANT SELECT,INSERT ON revisions,work_items,deliveries TO factorium_app;
GRANT UPDATE(revision) ON work_items TO factorium_app;
