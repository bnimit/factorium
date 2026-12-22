CREATE TABLE documents(
 tenant text NOT NULL,project text NOT NULL,id text NOT NULL,version bigint NOT NULL,
 report jsonb NOT NULL, created timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(tenant,project,id,version),FOREIGN KEY(tenant,project,id) REFERENCES runs
);
ALTER TABLE documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE documents FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON documents USING(scoped(tenant,project));
GRANT SELECT,INSERT ON documents TO factorium_app;
ALTER TABLE grants ADD COLUMN documents text;
GRANT INSERT(documents) ON grants TO factorium_app;

ALTER FUNCTION verified_candidate(runs) RENAME TO verified_engineering;
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT verified_engineering(r) AND coalesce((
 SELECT d.report->>'state'='verified' AND d.report->'manifest'->>'patch'=r.snapshot->'manifest'->>'digest'
 AND d.report->'manifest'->'checks'=r.snapshot->'manifest'->'tests'
 AND (g.id IS NULL OR g.documents=d.report->>'digest')
 FROM documents d LEFT JOIN grants g USING(tenant,project,id)
 WHERE d.tenant=r.tenant AND d.project=r.project AND d.id=r.id ORDER BY d.version DESC LIMIT 1),false)
$$;
