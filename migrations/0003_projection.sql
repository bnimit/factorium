CREATE TABLE runs(
 tenant text NOT NULL, project text NOT NULL, id text NOT NULL DEFAULT gen_random_uuid()::text,
 issue text NOT NULL, revision bigint NOT NULL, owner text NOT NULL,
 snapshot jsonb NOT NULL DEFAULT '{"phase":"queued","events":[]}', seq bigint NOT NULL DEFAULT 0,
 observed timestamptz, changed timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(tenant,project,id),
 FOREIGN KEY(tenant,project,issue,revision) REFERENCES revisions
);
CREATE TABLE events(
 tenant text NOT NULL, project text NOT NULL, id text NOT NULL, seq bigint NOT NULL,
 event jsonb NOT NULL, created timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(tenant,project,id,seq), FOREIGN KEY(tenant,project,id) REFERENCES runs
);
DO $$
DECLARE tbl text;
BEGIN
 FOREACH tbl IN ARRAY ARRAY['runs','events'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',tbl);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',tbl);
    EXECUTE format('CREATE POLICY project_scope ON %I USING (scoped(tenant,project))',tbl);
 END LOOP;
END $$;
GRANT SELECT,INSERT ON runs,events TO factorium_app;
GRANT UPDATE(snapshot,seq,observed,changed) ON runs TO factorium_app;
