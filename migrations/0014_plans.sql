ALTER TABLE runs ADD COLUMN plan jsonb;

-- Keep the established reservation lock and accounting. Match the admitted
-- role set before dispatch and limit additional report jobs to evidence.read.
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

CREATE OR REPLACE FUNCTION verified_patch(r runs) RETURNS boolean
LANGUAGE sql STABLE SET search_path=pg_catalog,public AS $$
 SELECT coalesce(
    r.snapshot->'manifest'->>'verdict'='pass'
    AND r.snapshot->'manifest'->>'verifier'='automation'
    AND r.snapshot->'manifest'->>'egress'='denied'
    AND r.snapshot->'manifest'->>'digest'=
        encode(sha256(convert_to(r.snapshot->'manifest'->>'patch','UTF8')),'hex')
    AND (SELECT count(*)=19 AND count(DISTINCT role)=19 AND count(billed)=19
          AND r.plan->>'profile'='feature' AND r.plan->>'digest'=r.snapshot->>'plan_digest'
          AND bool_and(r.plan->'roles' ? role) AND sum(billed)<=r.cap
          AND bool_and(version=(r.pins->>role)::bigint)
          AND bool_or(role='automation' AND operation='verify' AND tool='sandbox.test'
            AND proof=r.snapshot->'manifest'->>'digest')
         FROM calls c WHERE c.tenant=r.tenant AND c.project=r.project AND c.id=r.id),
    false)
$$;
