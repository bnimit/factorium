CREATE TABLE trials(
 tenant text NOT NULL, project text NOT NULL,id text NOT NULL,
 report jsonb NOT NULL, started timestamptz, deadline timestamptz,
 spent bigint GENERATED ALWAYS AS ((report->>'spent')::bigint) STORED,
 committed bigint GENERATED ALWAYS AS (CASE WHEN report->>'state'='running' THEN 3000000 ELSE (report->>'spent')::bigint END) STORED,
 PRIMARY KEY(tenant,project,id),FOREIGN KEY(tenant,project,id) REFERENCES runs,
 CHECK(spent BETWEEN 0 AND 3000000)
);
ALTER TABLE trials ENABLE ROW LEVEL SECURITY;
ALTER TABLE trials FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON trials USING(scoped(tenant,project));
GRANT SELECT, INSERT, UPDATE(report,started,deadline) ON trials TO factorium_app;

-- One ledger for the broker and fixed evaluator. Holds survive midnight.
CREATE VIEW commitments WITH(security_invoker=true) AS
 SELECT tenant,project,id,created,COALESCE(billed,maximum) AS amount,billed IS NULL AS pending FROM calls
 UNION ALL SELECT tenant,project,id,started,committed,report->>'state'='running' FROM trials;
GRANT SELECT ON commitments TO factorium_app;
CREATE FUNCTION fits_budget(t text,p text,rid text,extra bigint) RETURNS boolean
LANGUAGE sql STABLE AS $$
 SELECT COALESCE(sum(amount) FILTER(WHERE id=rid),0)+extra <=
 (SELECT cap FROM runs WHERE tenant=t AND project=p AND id=rid)
 AND COALESCE(sum(amount) FILTER(WHERE created>=date_trunc('day',now(),'UTC') OR pending),0)+extra<=100000000
 FROM commitments WHERE tenant=t AND project=p
$$;
CREATE OR REPLACE FUNCTION reserve_call(rid text, op text, agent text, capability text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
DECLARE
 t CONSTANT text := 'fixture_tenant';
 p CONSTANT text := 'visualizer-import-pilot';
 ceiling CONSTANT bigint := 500000;
 r runs%ROWTYPE;
 prior calls%ROWTYPE;
 policy fixture_policy%ROWTYPE;
 ver bigint;
 evaluation jsonb;
BEGIN
 PERFORM 1 FROM projects WHERE tenant=t AND project=p AND open FOR UPDATE;
 IF NOT FOUND THEN RETURN '{"error":"stopped"}'; END IF;
 SELECT * INTO r FROM runs WHERE tenant=t AND project=p AND id=rid FOR UPDATE;
 IF NOT FOUND OR r.control<>'running' OR r.snapshot->>'phase' NOT IN ('queued','building')
    OR op IS NULL OR length(op) NOT BETWEEN 1 AND 128 THEN RETURN '{"error":"closed"}'; END IF;
 IF (r.plan IS NULL OR NOT (r.plan->'roles' ? agent)) THEN RETURN '{"error":"denied"}'; END IF;
 SELECT * INTO policy FROM fixture_policy WHERE role=agent;
 IF NOT FOUND OR capability IS NULL OR NOT policy.tools ? capability OR
    (agent,capability) NOT IN (('backend','sandbox.patch'),('frontend','sandbox.patch'),
      ('intake','issue.read'),('market','evidence.read'),('research','evidence.read'),
      ('feasibility','repo.read'),('product','evidence.read'),('automation','sandbox.test'),
      ('design','evidence.read'),('lead','evidence.read'),('qa','evidence.read'),
      ('integration','evidence.read'),('review','evidence.read'),('security','evidence.read'),
      ('performance','evidence.read'),('docs','evidence.read'),('uat','evidence.read'),
      ('marketing','evidence.read'),('release','evidence.read'))
 THEN RETURN '{"error":"denied"}'; END IF;
 ver:=(r.pins->>agent)::bigint;
 SELECT v.evaluation INTO evaluation FROM agent_versions v WHERE v.tenant=t AND v.project=p AND v.role=agent AND v.version=ver;
 IF NOT FOUND OR evaluation->>'passed' IS DISTINCT FROM 'true' THEN RETURN '{"error":"unverified"}'; END IF;
 SELECT * INTO prior FROM calls WHERE tenant=t AND project=p AND id=rid AND operation=op;
 IF FOUND THEN
    IF prior.role<>agent OR prior.tool<>capability OR prior.version<>ver THEN RETURN '{"error":"conflict"}'; END IF;
    IF prior.billed IS NULL AND prior.deadline<=clock_timestamp() THEN RETURN '{"error":"uncertain"}'; END IF;
 ELSE
    IF NOT fits_budget(t,p,rid,ceiling)
      THEN RETURN '{"error":"budget"}'; END IF;
    IF (SELECT count(*) FROM calls WHERE tenant=t AND project=p AND billed IS NULL)>=4
      OR (SELECT count(*) FROM calls WHERE tenant=t AND project=p AND id=rid AND role=agent)>=policy.turns
      THEN RETURN '{"error":"capacity"}'; END IF;
    INSERT INTO calls(tenant,project,id,operation,role,version,tool,prompt_digest,maximum,deadline)
       VALUES(t,p,rid,op,agent,ver,capability,evaluation->>'digest',ceiling,clock_timestamp()+interval '30 seconds');
    INSERT INTO audit(tenant,project,actor,action,detail) VALUES(t,p,agent,'call.reserved',
       jsonb_build_object('id',rid,'key',op,'tool',capability,'maximum',ceiling,'version',ver));
 END IF;
 RETURN jsonb_build_object('status',CASE WHEN prior.billed IS NULL THEN 'reserved' ELSE 'settled' END,
    'compiled',evaluation->>'compiled','digest',evaluation->>'digest','profile',policy.profile,'version',ver);
END $$;
