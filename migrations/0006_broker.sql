CREATE ROLE factorium_broker LOGIN NOSUPERUSER NOBYPASSRLS;
CREATE TABLE fixture_policy(
 role text PRIMARY KEY, tools jsonb NOT NULL, turns integer NOT NULL, profile text NOT NULL
);
CREATE TABLE calls(
 tenant text NOT NULL, project text NOT NULL, id text NOT NULL, operation text NOT NULL,
 role text NOT NULL, version bigint NOT NULL, tool text NOT NULL,
 prompt_digest text NOT NULL, price text NOT NULL DEFAULT 'fixture.v1',
 maximum bigint NOT NULL CHECK(maximum>0), billed bigint CHECK(billed BETWEEN 0 AND maximum),
 proof text, created timestamptz NOT NULL DEFAULT now(),deadline timestamptz NOT NULL,
 PRIMARY KEY(tenant,project,id,operation),
 FOREIGN KEY(tenant,project,id) REFERENCES runs,
 FOREIGN KEY(tenant,project,role,version) REFERENCES agent_versions,
 CHECK((billed IS NULL)=(proof IS NULL))
);
ALTER TABLE calls ENABLE ROW LEVEL SECURITY;
ALTER TABLE calls FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON calls USING(scoped(tenant,project));
GRANT SELECT ON calls TO factorium_app;

-- Only the fixture broker may call these routines. One project lock serializes
-- reservation decisions with other admissions and the project stop switch.
CREATE FUNCTION reserve_call(rid text, op text, agent text, capability text)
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
 SELECT * INTO policy FROM fixture_policy WHERE role=agent;
 IF NOT FOUND OR capability IS NULL OR NOT policy.tools ? capability OR
    (agent,capability) NOT IN (('backend','sandbox.patch'),('frontend','sandbox.patch'),
      ('intake','issue.read'),('market','evidence.read'),('research','evidence.read'),
      ('feasibility','repo.read'),('product','evidence.read'),('automation','sandbox.test'))
 THEN RETURN '{"error":"denied"}'; END IF;
 ver:=(r.pins->>agent)::bigint;
 SELECT v.evaluation INTO evaluation FROM agent_versions v WHERE v.tenant=t AND v.project=p AND v.role=agent AND v.version=ver;
 IF NOT FOUND OR evaluation->>'passed' IS DISTINCT FROM 'true' THEN RETURN '{"error":"unverified"}'; END IF;
 SELECT * INTO prior FROM calls WHERE tenant=t AND project=p AND id=rid AND operation=op;
 IF FOUND THEN
    IF prior.role<>agent OR prior.tool<>capability OR prior.version<>ver THEN RETURN '{"error":"conflict"}'; END IF;
    IF prior.billed IS NULL AND prior.deadline<=clock_timestamp() THEN RETURN '{"error":"uncertain"}'; END IF;
 ELSE
    IF (SELECT coalesce(sum(coalesce(billed,maximum)),0) FROM calls WHERE tenant=t AND project=p AND id=rid)+ceiling>r.cap
      OR (SELECT coalesce(sum(coalesce(billed,maximum)),0) FROM calls WHERE tenant=t AND project=p AND (created>=date_trunc('day',now(),'UTC') OR billed IS NULL))+ceiling>100000000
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

CREATE FUNCTION settle_call(rid text, op text, actual bigint, receipt text)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
DECLARE
 t CONSTANT text := 'fixture_tenant';
 p CONSTANT text := 'visualizer-import-pilot';
 c calls%ROWTYPE;
BEGIN
 SELECT * INTO c FROM calls WHERE tenant=t AND project=p AND id=rid AND operation=op FOR UPDATE;
 IF NOT FOUND OR actual IS NULL OR actual NOT BETWEEN 0 AND c.maximum
   OR receipt IS NULL OR length(receipt) NOT BETWEEN 1 AND 128 THEN RETURN false; END IF;
 IF c.billed IS NOT NULL THEN RETURN c.billed=actual AND c.proof=receipt; END IF;
 UPDATE calls SET billed=actual,proof=receipt WHERE tenant=t AND project=p AND id=rid AND operation=op;
 INSERT INTO audit(tenant,project,actor,action,detail) VALUES(t,p,c.role,'call.settled',
   jsonb_build_object('id',rid,'key',op,'billed',actual,'proof',receipt,'released',c.maximum-actual));
 RETURN true;
END $$;
REVOKE ALL ON FUNCTION reserve_call(text,text,text,text),settle_call(text,text,bigint,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION reserve_call(text,text,text,text),settle_call(text,text,bigint,text) TO factorium_broker;
