ALTER TABLE runs ALTER COLUMN id SET DEFAULT ('managed-' || gen_random_uuid()::text);
ALTER TABLE runs
    ADD COLUMN version bigint NOT NULL DEFAULT 1,
    ADD COLUMN control text NOT NULL DEFAULT 'running' CHECK(control IN ('running','paused','approve','cancel','reject')),
    ADD COLUMN acted_by text,
    ADD COLUMN reason text NOT NULL DEFAULT '',
    ADD COLUMN expires timestamptz,
    ADD COLUMN cap bigint NOT NULL DEFAULT 15000000 CHECK(cap BETWEEN 0 AND 15000000);
GRANT UPDATE(version,control,reason,expires,acted_by) ON runs TO factorium_app;

CREATE TABLE grants(
    tenant text NOT NULL, project text NOT NULL, id text NOT NULL,
    subject text NOT NULL, actor text NOT NULL, key text NOT NULL,
    project_version bigint NOT NULL,
    operation text NOT NULL DEFAULT 'fixture.receipt' CHECK(operation='fixture.receipt'),
    expires timestamptz NOT NULL, consumed timestamptz,
    PRIMARY KEY(tenant,project,id), FOREIGN KEY(tenant,project,id) REFERENCES runs
);
ALTER TABLE grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE grants FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON grants USING(scoped(tenant,project));
GRANT INSERT(tenant,project,id,subject,actor,key,project_version,expires),SELECT ON grants TO factorium_app;

-- Only this fixture worker may consume a receipt grant. Hold the same project
-- lock used by stop and intake until the grant has been claimed atomically.
CREATE ROLE factorium_recorder LOGIN NOSUPERUSER NOBYPASSRLS;
CREATE FUNCTION claim_receipt(run_id text, digest text) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
DECLARE
    t CONSTANT text := 'fixture_tenant';
    p CONSTANT text := 'visualizer-import-pilot';
    g public.grants%ROWTYPE;
    generation bigint;
BEGIN
    SELECT version INTO generation FROM projects
        WHERE tenant=t AND project=p AND open FOR SHARE;
    SELECT * INTO g FROM grants WHERE tenant=t AND project=p AND id=run_id
        AND subject=digest AND operation='fixture.receipt' FOR UPDATE;
    IF NOT FOUND THEN RETURN false; END IF;
    -- Consumption commits dispatch for exactly one stable effect key. A retry
    -- of that same operation can reconcile an already committed provider write.
    IF g.consumed IS NOT NULL THEN RETURN true; END IF;
    IF generation IS DISTINCT FROM g.project_version OR g.expires<=clock_timestamp() THEN RETURN false; END IF;
    PERFORM 1 FROM runs r JOIN memberships m USING(tenant,project)
        JOIN work_items w USING(tenant,project,issue,revision)
        WHERE r.tenant=t AND r.project=p AND r.id=run_id AND r.owner<>g.actor
        AND m.actor=g.actor AND m.role='approver' AND r.control='approve'
        AND r.snapshot->>'subject'=digest AND r.cap>=1000000
        AND r.expires>clock_timestamp() FOR SHARE OF r,m;
    IF NOT FOUND THEN RETURN false; END IF;
    UPDATE grants SET consumed=clock_timestamp() WHERE tenant=t AND project=p AND id=run_id;
    INSERT INTO audit(tenant,project,actor,action,detail)
        VALUES(t,p,g.actor,'grant.consumed',jsonb_build_object('run',run_id,'subject',digest,'key',g.key));
    RETURN true;
END $$;
REVOKE ALL ON FUNCTION claim_receipt(text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION claim_receipt(text,text) TO factorium_recorder;
