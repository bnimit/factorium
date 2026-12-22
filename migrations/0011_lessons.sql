CREATE TABLE lessons(
 tenant text NOT NULL,project text NOT NULL,id text NOT NULL DEFAULT gen_random_uuid()::text,
 author text NOT NULL,reviewer text,created timestamptz NOT NULL DEFAULT now(),expires timestamptz NOT NULL,
 body jsonb,state text NOT NULL DEFAULT 'proposed' CHECK(state IN ('proposed','active','revoked','purged')),
 PRIMARY KEY(tenant,project,id),FOREIGN KEY(tenant,project) REFERENCES projects,
 CHECK(reviewer<>author AND (state='purged')=(body IS NULL)),
 CHECK(state<>'active' OR reviewer IS NOT NULL)
);
ALTER TABLE lessons ENABLE ROW LEVEL SECURITY;
ALTER TABLE lessons FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON lessons USING(scoped(tenant,project));
GRANT SELECT,INSERT,UPDATE(state,body,reviewer) ON lessons TO factorium_app;
CREATE OR REPLACE FUNCTION optional_inputs(t text,p text,agent text) RETURNS jsonb
LANGUAGE sql STABLE AS $$
 SELECT coalesce(jsonb_agg(jsonb_build_object('id',id,'kind','lesson','text',body->>'text',
  'source',body->>'source','classification','synthetic') ORDER BY created DESC,id),'[]') FROM
 (SELECT * FROM lessons WHERE tenant=t AND project=p AND state='active' AND expires>statement_timestamp()
    AND body->>'role'=agent AND body->>'test'='AC3' ORDER BY created DESC,id LIMIT 20) l
$$;
ALTER FUNCTION verified_candidate(runs) RENAME TO verified_policy;
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT verified_policy(r) AND NOT EXISTS(
 SELECT 1 FROM calls c CROSS JOIN LATERAL jsonb_array_elements(c.context->'refs') ref
 WHERE c.tenant=r.tenant AND c.project=r.project AND c.id=r.id AND ref->>'reason'='lesson'
 AND NOT EXISTS (SELECT 1 FROM lessons l WHERE l.tenant=c.tenant AND l.project=c.project
    AND l.id=ref->>'id' AND l.state='active' AND l.expires>statement_timestamp()))
$$;
