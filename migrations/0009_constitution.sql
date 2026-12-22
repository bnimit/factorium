ALTER TABLE runs ADD COLUMN policy jsonb;
CREATE TABLE policies (
 tenant text NOT NULL, project text NOT NULL, revision bigint NOT NULL, definition jsonb NOT NULL,
 author text NOT NULL, platform text, steward text,
 PRIMARY KEY(tenant,project,revision), FOREIGN KEY(tenant,project) REFERENCES projects,
 CHECK (author <> platform AND author <> steward AND platform <> steward)
);
ALTER TABLE policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE policies FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON policies USING(scoped(tenant,project));
GRANT SELECT, INSERT, UPDATE(platform,steward) ON policies TO factorium_app;

ALTER FUNCTION verified_candidate(runs) RENAME TO verified_patch;
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT verified_patch(r) AND coalesce(
    r.cap <= (r.policy->>'cap')::bigint
    AND r.policy->'tests'=r.snapshot->'manifest'->'tests'
    AND r.policy->'paths'=jsonb_path_query_array(r.snapshot,'$.manifest.files[*].path'), false)
$$;
