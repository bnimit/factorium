ALTER TABLE calls ADD COLUMN context jsonb;
CREATE FUNCTION optional_inputs(t text,p text,agent text) RETURNS jsonb
LANGUAGE sql STABLE AS $$ SELECT '[]'::jsonb $$;
REVOKE ALL ON FUNCTION optional_inputs(text,text,text) FROM PUBLIC;

CREATE FUNCTION context_sources(rid text,op text) RETURNS jsonb
LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
 SELECT jsonb_build_object('policy',r.policy,'issue',v.snapshot,'case',r.evidence_case,
 'cap',r.cap,'tool',c.tool,'optional',optional_inputs(r.tenant,r.project,c.role),
 'refs',coalesce((SELECT jsonb_object_agg(x.role,x.proof) FROM calls x
  WHERE x.tenant=r.tenant AND x.project=r.project AND x.id=r.id AND x.billed IS NOT NULL),'{}'))
 FROM calls c JOIN runs r USING(tenant,project,id) JOIN revisions v USING(tenant,project,issue,revision)
 WHERE c.tenant='fixture_tenant' AND c.project='visualizer-import-pilot' AND c.id=rid AND c.operation=op
 AND (c.deadline>clock_timestamp() OR c.billed IS NOT NULL)
$$;
CREATE FUNCTION pin_context(rid text,op text,m jsonb) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 UPDATE calls SET context=m WHERE tenant='fixture_tenant' AND project='visualizer-import-pilot'
  AND id=rid AND operation=op AND role=m->>'role' AND (context IS NULL OR context=m)
  AND (m->>'input')::integer BETWEEN 1 AND 12000 AND (m->>'reserved_output')::integer=2000;
 RETURN FOUND;
END $$;
REVOKE ALL ON FUNCTION context_sources(text,text),pin_context(text,text,jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION context_sources(text,text),pin_context(text,text,jsonb) TO factorium_broker;
