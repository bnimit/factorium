CREATE ROLE factorium_forwarder LOGIN NOSUPERUSER NOBYPASSRLS;
CREATE ROLE factorium_stop LOGIN NOSUPERUSER NOBYPASSRLS;
CREATE TABLE audit_queue(
 id bigint PRIMARY KEY REFERENCES audit,tenant text NOT NULL,project text NOT NULL,
 entry jsonb NOT NULL,created timestamptz NOT NULL DEFAULT clock_timestamp(),delivered timestamptz
);
CREATE INDEX pending_audit ON audit_queue(id) WHERE delivered IS NULL;
CREATE INDEX audit_run ON audit_queue(tenant,project,(entry->>'run'),id);
CREATE TABLE investigations(
 tenant text NOT NULL,project text NOT NULL,ticket text NOT NULL DEFAULT gen_random_uuid()::text,
 run text NOT NULL, investigator text NOT NULL, reviewer text NOT NULL,purpose text NOT NULL CHECK(purpose='retry'),
 can_export boolean NOT NULL,hold boolean NOT NULL DEFAULT false,
 opened timestamptz NOT NULL DEFAULT now(),expires timestamptz NOT NULL DEFAULT now()+interval '30 minutes',
 PRIMARY KEY(tenant,project,ticket),CHECK(investigator<>reviewer),
 FOREIGN KEY(tenant,project,investigator) REFERENCES memberships
);
CREATE TABLE evidence_objects(
 tenant text NOT NULL,project text NOT NULL,run text NOT NULL,ref text NOT NULL,
 summary text NOT NULL,expires timestamptz NOT NULL DEFAULT now()+interval '7 days',
 PRIMARY KEY(tenant,project,run,ref)
);
DO $$
DECLARE tbl text;
BEGIN
 FOREACH tbl IN ARRAY ARRAY['audit_queue','investigations','evidence_objects'] LOOP
 EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',tbl);
 EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',tbl);
 EXECUTE format('CREATE POLICY project_scope ON %I USING(scoped(tenant,project))',tbl);
 END LOOP;
END $$;
GRANT SELECT ON audit_queue,evidence_objects,investigations TO factorium_app;
GRANT INSERT,UPDATE(hold) ON investigations TO factorium_app;
CREATE POLICY forwarding ON audit_queue TO factorium_forwarder USING(true);
GRANT SELECT, UPDATE(delivered) ON audit_queue TO factorium_forwarder;

-- A case hold preserves the object, never extends read authorization.
CREATE FUNCTION protect_evidence() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 IF EXISTS(SELECT 1 FROM investigations WHERE tenant=OLD.tenant AND project=OLD.project AND run=OLD.run AND hold)
 THEN RETURN NULL; END IF;
 RETURN OLD;
END $$;
CREATE TRIGGER keep_held BEFORE DELETE ON evidence_objects FOR EACH ROW EXECUTE FUNCTION protect_evidence();

-- Project only typed identifiers. Free-form text and command bodies never leave the source.
CREATE FUNCTION audit_projection(a audit) RETURNS jsonb LANGUAGE sql STABLE AS $$
 SELECT jsonb_strip_nulls(jsonb_build_object('schema',1,'id',a.id,'tenant',a.tenant,'project',a.project,
 'at',a.created,'actor',a.actor,'action',a.action,'simulation',true,
 'run',coalesce(d->>'run',CASE WHEN a.action IN ('call.reserved','call.settled','run.requested') THEN d->>'id' END),
 'case',d->>'case','seq',d->'seq','candidate',d->'candidate','gate',d->>'gate','tool',d->>'tool',
 'version',d->'version','outcome',coalesce(d->>'outcome',d->>'state',d->>'phase'),
 'policy',d->>'policy','subject',CASE WHEN coalesce(d->>'digest',d->>'subject',d->'command'->>'subject') ~ '^[0-9a-f]{64}$'
 THEN coalesce(d->>'digest',d->>'subject',d->'command'->>'subject') END,
 'context',d->>'context','evidence',d->>'evidence','criterion',d->>'criterion','issue',d->>'issue',
 'command',CASE WHEN d ? 'key' OR d->'command' ? 'key' THEN encode(sha256(convert_to(coalesce(d->>'key',d->'command'->>'key'),'UTF8')),'hex') END,
 'reserved',d->'maximum','cost',coalesce(d->'billed',d->'spent'),'receipt',coalesce(d->'receipt'->>'id',d->'receipt'->>'number',
 CASE WHEN jsonb_typeof(d->'receipt')='string' THEN d->>'receipt' END)))
 FROM (SELECT a.detail AS d) s
$$;
CREATE FUNCTION queue_audit() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 INSERT INTO audit_queue(id,tenant,project,entry) VALUES(NEW.id,NEW.tenant,NEW.project,audit_projection(NEW));
 RETURN NEW;
END $$;
CREATE TRIGGER capture AFTER INSERT ON audit FOR EACH ROW EXECUTE FUNCTION queue_audit();
INSERT INTO audit_queue(id,tenant,project,entry) SELECT id,tenant,project,audit_projection(a) FROM audit a;
CREATE FUNCTION capture_event() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 INSERT INTO audit(tenant,project,actor,action,detail) VALUES(NEW.tenant,NEW.project,NEW.event->>'actor','event.'||(NEW.event->>'kind'),
 jsonb_build_object('run',NEW.id,'seq',NEW.seq,'subject',NEW.event->>'subject','outcome',NEW.event->>'kind'));
 RETURN NEW;
END $$;
CREATE TRIGGER event_audit AFTER INSERT ON events FOR EACH ROW EXECUTE FUNCTION capture_event();
INSERT INTO audit(tenant,project,actor,action,detail,created)
 SELECT tenant,project,event->>'actor','event.'||(event->>'kind'),jsonb_build_object('run',id,'seq',seq,'outcome',event->>'kind'),created FROM events;
CREATE FUNCTION capture_context() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 INSERT INTO audit(tenant,project,actor,action,detail) VALUES(NEW.tenant,NEW.project,NEW.role,'context.pinned',
 jsonb_build_object('run',NEW.id,'context',NEW.context->>'id','key',NEW.operation,'version',NEW.version,'subject',NEW.prompt_digest));
 RETURN NEW;
END $$;
CREATE TRIGGER context_audit AFTER UPDATE OF context ON calls FOR EACH ROW WHEN(OLD.context IS NULL AND NEW.context IS NOT NULL) EXECUTE FUNCTION capture_context();

-- Immutable teaching example. It is not a workflow, grant or source of operational authority.
INSERT INTO evidence_objects(tenant,project,run,ref,summary) VALUES
 ('fixture_tenant','visualizer-import-pilot','r42','proof_17','Candidate 4 created two layers after retry.');
INSERT INTO audit(tenant,project,actor,action,created,detail)
 SELECT 'fixture_tenant','visualizer-import-pilot',actor,action,
 '2026-12-21T09:31:00Z'::timestamptz+(seq-117)*interval '1 minute',
 jsonb_build_object('run','r42','issue','synthetic-import-001','seq',seq,'candidate',candidate,'criterion','AC3','outcome',outcome)||attrs::jsonb FROM
 (VALUES (117,'automation','check.failed',4,'changes_required','{"evidence":"proof_17"}'),
 (118,'backend','repair.accepted',4,'assigned','{}'),
 (119,'automation','check.passed',5,'one_layer','{}'),
 (120,'docs','guide.verified',5,'unpublished','{"version":2}'),
 (121,'maintainer','draft.approved',5,'approved','{"gate":"G3"}'),
 (122,'recorder','draft.recorded',5,'simulated','{"receipt":"draft_42"}')) v(seq,actor,action,candidate,outcome,attrs);

CREATE TABLE stop_journal(id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,stopped timestamptz NOT NULL DEFAULT clock_timestamp(),reported boolean NOT NULL DEFAULT false);
CREATE FUNCTION stop_project() RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 UPDATE projects SET open=false,version=version+1 WHERE tenant='fixture_tenant' AND project='visualizer-import-pilot';
 UPDATE runs SET version=version+1 WHERE tenant='fixture_tenant' AND project='visualizer-import-pilot' AND snapshot->>'phase'='waiting';
 INSERT INTO stop_journal DEFAULT VALUES;
END $$;
CREATE FUNCTION report_stops() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
 WITH pending AS (UPDATE stop_journal SET reported=true WHERE NOT reported RETURNING *)
 INSERT INTO audit(tenant,project,actor,action,detail,created)
 SELECT 'fixture_tenant','visualizer-import-pilot','emergency','emergency.stop',jsonb_build_object('version',id),stopped FROM pending
$$;
REVOKE ALL ON FUNCTION stop_project(),report_stops() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION stop_project() TO factorium_stop;
GRANT EXECUTE ON FUNCTION report_stops() TO factorium_forwarder;

-- Anchor incident evidence to the same immutable candidate change as the writer.
CREATE FUNCTION capture_example() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 IF NEW.version=1 AND NEW.report->'manifest'->>'evidence'='proof_17' THEN
 INSERT INTO evidence_objects(tenant,project,run,ref,summary)
 VALUES(NEW.tenant,NEW.project,NEW.id,'proof_17','AC3 failed on candidate 4 before repair.');
 INSERT INTO audit(tenant,project,actor,action,detail)
 VALUES(NEW.tenant,NEW.project,'automation','check.failed',
 jsonb_build_object('run',NEW.id,'candidate',4,'evidence','proof_17','criterion','AC3','outcome','changes_required'));
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER capture_example AFTER INSERT ON documents FOR EACH ROW EXECUTE FUNCTION capture_example();
INSERT INTO evidence_objects(tenant,project,run,ref,summary,expires)
 SELECT tenant,project,id,'proof_17','AC3 failed on candidate 4 before repair.',created+interval '7 days'
 FROM documents WHERE version=1 AND report->'manifest'->>'evidence'='proof_17';
INSERT INTO audit(tenant,project,actor,action,detail,created)
 SELECT tenant,project,'automation','check.failed',jsonb_build_object('run',id,'candidate',4,'evidence','proof_17','criterion','AC3','outcome','changes_required'),created
 FROM documents WHERE version=1 AND report->'manifest'->>'evidence'='proof_17';
