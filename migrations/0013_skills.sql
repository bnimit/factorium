CREATE TABLE skills(
 tenant text NOT NULL,project text NOT NULL,revision integer NOT NULL CHECK(revision IN (1,2)),
 author text NOT NULL, reviewer text,certificate jsonb NOT NULL,
 state text NOT NULL DEFAULT 'tested' CHECK(state IN ('tested','approved','active','revoked')),
 PRIMARY KEY(tenant,project,revision),FOREIGN KEY(tenant,project) REFERENCES projects,
 CHECK(reviewer<>author AND (state='tested' OR reviewer IS NOT NULL))
);
CREATE UNIQUE INDEX one_active_skill ON skills(tenant,project) WHERE state='active';
ALTER TABLE skills ENABLE ROW LEVEL SECURITY;
ALTER TABLE skills FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON skills USING(scoped(tenant,project));
GRANT SELECT,INSERT,UPDATE(state,reviewer) ON skills TO factorium_app;
ALTER TABLE runs ADD COLUMN skill jsonb;
CREATE FUNCTION skill_binding(rid text,op text) RETURNS jsonb
LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
 SELECT jsonb_build_object('pin',r.skill,'valid',EXISTS(
 SELECT 1 FROM skills s WHERE s.tenant=r.tenant AND s.project=r.project AND s.certificate=r.skill
   AND s.state IN ('approved','active') AND s.reviewer IS NOT NULL),
 'lease',c.deadline>clock_timestamp(),'tool',c.tool,'role',c.role)
 FROM runs r JOIN calls c USING(tenant,project,id)
 WHERE r.tenant='fixture_tenant' AND r.project='visualizer-import-pilot' AND r.id=rid AND c.operation=op
$$;
REVOKE ALL ON FUNCTION skill_binding(text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION skill_binding(text,text) TO factorium_broker;
ALTER FUNCTION verified_candidate(runs) RENAME TO verified_checks;
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT verified_checks(r) AND (r.skill IS NULL OR
  (EXISTS(SELECT 1 FROM skills s WHERE s.tenant=r.tenant AND s.project=r.project
     AND s.state IN ('approved','active') AND s.certificate=r.skill)
   AND EXISTS(SELECT 1 FROM calls c WHERE c.tenant=r.tenant AND c.project=r.project AND c.id=r.id
     AND c.role='automation' AND c.context->'skill'=r.skill)))
$$;
