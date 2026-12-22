CREATE TABLE improvements(
 tenant text NOT NULL,project text NOT NULL,pin text NOT NULL,report jsonb NOT NULL,
 expires timestamptz NOT NULL DEFAULT now()+interval '30 days',
 PRIMARY KEY(tenant,project,pin),FOREIGN KEY(tenant,project) REFERENCES projects
);
ALTER TABLE improvements ENABLE ROW LEVEL SECURITY;
ALTER TABLE improvements FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON improvements USING(scoped(tenant,project));
GRANT SELECT,INSERT,UPDATE(report) ON improvements TO factorium_app;
CREATE UNIQUE INDEX one_cohort ON runs(tenant,project,(plan->'inputs'->>'correction'))
 WHERE plan->'inputs'->>'cohort'='internal';
ALTER FUNCTION verified_candidate(runs) RENAME TO verified_base;
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT verified_base(r) AND (r.plan->'inputs'->>'correction' IS NULL OR EXISTS(
 SELECT 1 FROM improvements i JOIN calls c USING(tenant,project)
 WHERE i.tenant=r.tenant AND i.project=r.project AND c.id=r.id AND c.role='backend'
 AND i.pin=r.plan->'inputs'->>'correction' AND i.expires>statement_timestamp()
 AND i.report->>'state' IN ('active','restored')
 AND c.context->'refs' @> jsonb_build_array(jsonb_build_object('id',i.pin,'reason','correction'))))
$$;
CREATE OR REPLACE FUNCTION context_sources(rid text,op text) RETURNS jsonb
LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
 SELECT jsonb_build_object('policy',r.policy,'issue',v.snapshot,'case',r.evidence_case,
 'cap',r.cap,'tool',c.tool,'optional',coalesce((SELECT jsonb_build_array(jsonb_build_object('id',i.pin,'kind','correction','text',i.report->>'lesson',
 'source',i.report->>'source','classification','synthetic')) FROM improvements i WHERE i.tenant=r.tenant
 AND i.project=r.project AND c.role='backend' AND i.pin=r.plan->'inputs'->>'correction'
 AND i.report->>'state' IN ('canary','active','restored') AND i.expires>statement_timestamp()),'[]'::jsonb)
 || optional_inputs(r.tenant,r.project,c.role),
 'refs',coalesce((SELECT jsonb_object_agg(x.role,x.proof) FROM calls x
  WHERE x.tenant=r.tenant AND x.project=r.project AND x.id=r.id AND x.billed IS NOT NULL),'{}'))
 FROM calls c JOIN runs r USING(tenant,project,id) JOIN revisions v USING(tenant,project,issue,revision)
 WHERE c.tenant='fixture_tenant' AND c.project='visualizer-import-pilot' AND c.id=rid AND c.operation=op
 AND (c.deadline>clock_timestamp() OR c.billed IS NOT NULL)
$$;
