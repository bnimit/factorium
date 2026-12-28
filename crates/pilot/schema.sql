CREATE TABLE IF NOT EXISTS pilot_control(
 singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
 tenant text NOT NULL, project text NOT NULL, policy text NOT NULL,
 enabled boolean NOT NULL DEFAULT true, generation bigint NOT NULL DEFAULT 1
);
ALTER TABLE pilot_control ADD COLUMN IF NOT EXISTS settings jsonb NOT NULL DEFAULT '{}';
ALTER TABLE pilot_control ADD COLUMN IF NOT EXISTS direct_catalog jsonb;
CREATE TABLE IF NOT EXISTS pilot_jobs(
 digest text PRIMARY KEY, subject jsonb NOT NULL, requested_by text NOT NULL,
 created timestamptz NOT NULL DEFAULT now(), expires timestamptz NOT NULL DEFAULT now()+interval '10 minutes',
 maximum bigint NOT NULL CHECK(maximum>0), charged bigint CHECK(charged BETWEEN 0 AND maximum),
 state text NOT NULL DEFAULT 'review' CHECK(state IN ('review','rejected','sending','complete','uncertain')),
 result jsonb, reviewer text,
 CHECK((state='complete')=(charged IS NOT NULL AND result IS NOT NULL))
);
ALTER TABLE pilot_jobs ADD COLUMN IF NOT EXISTS comparison jsonb;
ALTER TABLE pilot_jobs ADD COLUMN IF NOT EXISTS reserved_at timestamptz;
-- Use a conservative upgrade window for old rows without rewriting history.
ALTER TABLE pilot_control ADD COLUMN IF NOT EXISTS accounting_since timestamptz NOT NULL DEFAULT statement_timestamp();
ALTER TABLE pilot_jobs ADD COLUMN IF NOT EXISTS kind text NOT NULL DEFAULT 'legacy'
 CHECK(kind IN ('legacy','discovery'));
CREATE TABLE IF NOT EXISTS pilot_discovery(
 tenant text NOT NULL, project text NOT NULL,
 digest text PRIMARY KEY REFERENCES pilot_jobs, command_id text UNIQUE NOT NULL,
 phase text NOT NULL DEFAULT 'review' CHECK(phase IN
 ('review','queued','sending','rejected','withdrawn','stale','failed','complete','uncertain','reconciled')),
 owner_until bigint NOT NULL, reviewer_until bigint, sent timestamptz,
 payload jsonb, candidate jsonb, purge_at timestamptz NOT NULL DEFAULT now()+interval '24 hours'
);
ALTER TABLE pilot_discovery ADD COLUMN IF NOT EXISTS settled timestamptz;
ALTER TABLE pilot_discovery ENABLE ROW LEVEL SECURITY;
ALTER TABLE pilot_discovery FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS discovery_project ON pilot_discovery;
CREATE POLICY discovery_project ON pilot_discovery TO pilot_api USING (
 tenant=current_setting('factorium.discovery_tenant',true)
 AND project=current_setting('factorium.discovery_project',true)
);
CREATE INDEX IF NOT EXISTS pilot_discovery_queue ON pilot_discovery(phase) WHERE phase IN ('queued','sending');
REVOKE ALL ON pilot_discovery FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT,UPDATE(phase,reviewer_until,sent,payload,candidate,settled) ON pilot_discovery TO pilot_api;
CREATE TABLE IF NOT EXISTS discovery_versions(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 id text NOT NULL, revision integer NOT NULL CHECK(revision>0),
 saved timestamptz NOT NULL DEFAULT clock_timestamp(), content jsonb,
 PRIMARY KEY(tenant,project,owner,id,revision)
);
ALTER TABLE discovery_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE discovery_versions FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS scoped_versions ON discovery_versions;
CREATE POLICY scoped_versions ON discovery_versions TO pilot_api USING(
 tenant=current_setting('factorium.discovery_tenant',true)
 AND project=current_setting('factorium.discovery_project',true));
REVOKE ALL ON discovery_versions FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT,UPDATE(content) ON discovery_versions TO pilot_api;
CREATE INDEX IF NOT EXISTS discovery_subject ON pilot_jobs ((subject->>'book')) WHERE kind='discovery';
CREATE TABLE IF NOT EXISTS product_commands(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 command_id uuid NOT NULL, fingerprint text NOT NULL, product text NOT NULL,
 revision integer NOT NULL, action text NOT NULL, recorded timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(tenant, project, owner, command_id)
);
ALTER TABLE product_commands ENABLE ROW LEVEL SECURITY;
ALTER TABLE product_commands FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS product_scope ON product_commands;
CREATE POLICY product_scope ON product_commands TO pilot_api USING(
 tenant=current_setting('factorium.discovery_tenant',true)
 AND project=current_setting('factorium.discovery_project',true)
 AND owner=current_setting('factorium.product_owner',true));
REVOKE ALL ON product_commands FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT ON product_commands TO pilot_api;
CREATE TABLE IF NOT EXISTS pilot_audit(
 seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, at timestamptz NOT NULL DEFAULT clock_timestamp(),
 actor text NOT NULL, event text NOT NULL, subject text NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS research_once ON pilot_audit(subject) WHERE event='research.read';
CREATE UNIQUE INDEX IF NOT EXISTS research_limit ON pilot_audit(subject) WHERE event='research.slot';
REVOKE ALL ON pilot_control,pilot_jobs,pilot_audit FROM PUBLIC,pilot_api;
GRANT SELECT,UPDATE(enabled,generation,settings) ON pilot_control TO pilot_api;
GRANT SELECT,INSERT(digest,subject,requested_by,maximum,kind,comparison),UPDATE(state,reviewer,result,charged,reserved_at) ON pilot_jobs TO pilot_api;
GRANT INSERT(actor,event,subject) ON pilot_audit TO pilot_api;

-- The engineering runner has no provider keys, session keys, or GitHub credentials.
CREATE TABLE IF NOT EXISTS pilot_checks(
 digest text PRIMARY KEY REFERENCES pilot_jobs, evidence jsonb NOT NULL,
 created timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE OR REPLACE VIEW pilot_pending AS
 SELECT j.digest, j.subject->'inspection' AS inspection,
 j.result#>>'{answer,replacement}' AS replacement
 FROM pilot_jobs j CROSS JOIN pilot_control c
 WHERE j.kind='legacy' AND c.enabled AND c.policy=j.subject->>'policy'
 AND c.generation=(j.subject->>'generation')::bigint
 AND j.state='complete' AND j.result#>>'{answer,replacement}' IS NOT NULL AND j.subject->>'agent'='backend'
 AND j.subject ? 'inspection' AND NOT EXISTS(SELECT 1 FROM pilot_checks x WHERE x.digest=j.digest);
REVOKE ALL ON pilot_checks,pilot_pending FROM PUBLIC,pilot_api;
GRANT SELECT ON pilot_checks TO pilot_api;

CREATE OR REPLACE FUNCTION pilot_record_check(key text, report jsonb) RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
BEGIN
 PERFORM 1 FROM pilot_control WHERE enabled FOR SHARE;
 IF NOT EXISTS(SELECT 1 FROM pilot_pending WHERE digest=key) THEN RETURN false; END IF;
 INSERT INTO pilot_checks(digest,evidence) VALUES(key,report) ON CONFLICT DO NOTHING;
 IF NOT FOUND THEN RETURN false; END IF;
 INSERT INTO pilot_audit(actor,event,subject) VALUES(session_user,'verification.'||(report->>'status'),key);
 RETURN true;
END $$;
REVOKE ALL ON FUNCTION pilot_record_check(text,jsonb) FROM PUBLIC,pilot_api;

CREATE TABLE IF NOT EXISTS pilot_delivery(
 subject text PRIMARY KEY, job text NOT NULL REFERENCES pilot_checks,
 kind text NOT NULL CHECK(kind IN ('branch','draft')), proposal jsonb NOT NULL,
 state text NOT NULL DEFAULT 'review' CHECK(state IN ('review','sending','confirmed','rejected')),
 expires timestamptz NOT NULL DEFAULT now()+interval '10 minutes', requester text NOT NULL,
 reviewer text, reason text, receipt jsonb, CHECK(requester<>reviewer),
 CHECK((state='confirmed')=(receipt IS NOT NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS pilot_dispatch ON pilot_delivery(job,kind)
 WHERE state IN ('sending','confirmed');
REVOKE ALL ON pilot_delivery FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT(subject,job,kind,proposal,requester),UPDATE(state,reviewer,reason,receipt) ON pilot_delivery TO pilot_api;

-- The run row is also the transactional outbox. Only opaque IDs leave for Temporal.
CREATE TABLE IF NOT EXISTS product_builds(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 revision integer NOT NULL, generation bigint NOT NULL, subject text NOT NULL,
 command uuid NOT NULL, run uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 state text NOT NULL DEFAULT 'queued' CHECK(state IN ('queued','building','created','cancelled','blocked')),
 attempt integer NOT NULL DEFAULT 0 CHECK(attempt BETWEEN 0 AND 3),
 lease uuid, heartbeat timestamptz, deadline timestamptz NOT NULL,
 received timestamptz NOT NULL DEFAULT clock_timestamp(), finished timestamptz,
 input_hash text NOT NULL, manifest jsonb, artifact jsonb, cancellation uuid,
 UNIQUE(tenant,project,owner,command), UNIQUE(tenant,project,owner,subject)
);
ALTER TABLE product_builds ADD COLUMN IF NOT EXISTS parent uuid REFERENCES product_builds(run),
 ADD COLUMN IF NOT EXISTS task_slots bigint[] NOT NULL DEFAULT '{}',
 ADD COLUMN IF NOT EXISTS edits jsonb,
 ADD COLUMN IF NOT EXISTS preview jsonb,
 ADD COLUMN IF NOT EXISTS preview_until timestamptz,
 ADD COLUMN IF NOT EXISTS preview_job uuid,
 ADD COLUMN IF NOT EXISTS next_render timestamptz;
ALTER TABLE product_builds ENABLE ROW LEVEL SECURITY;
ALTER TABLE product_builds FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS build_scope ON product_builds;
CREATE POLICY build_scope ON product_builds TO pilot_api USING(
 tenant=current_setting('factorium.discovery_tenant',true)
 AND project=current_setting('factorium.discovery_project',true)
 AND owner=current_setting('factorium.product_owner',true));
REVOKE ALL ON product_builds FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT,UPDATE(state,attempt,lease,heartbeat,finished,manifest,artifact,cancellation,task_slots,edits,preview,preview_until,preview_job,next_render)
 ON product_builds TO pilot_api;

-- Per-project agent state. The outbox is the ready row and its dispatch UUID.
ALTER TABLE pilot_jobs DROP CONSTRAINT IF EXISTS pilot_jobs_kind_check;
ALTER TABLE pilot_jobs ADD CONSTRAINT pilot_jobs_kind_check CHECK(kind IN ('legacy','discovery','agent','probe'));
CREATE TABLE IF NOT EXISTS agent_runs(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 run uuid PRIMARY KEY, product text NOT NULL, revision integer NOT NULL, snapshot jsonb NOT NULL,
 payload jsonb, result jsonb, expires timestamptz NOT NULL, sent timestamptz
);
CREATE UNIQUE INDEX IF NOT EXISTS agent_dispatch ON agent_runs((snapshot->>'dispatch'));
CREATE INDEX IF NOT EXISTS agent_ready ON agent_runs((snapshot->>'state'),expires);
CREATE TABLE IF NOT EXISTS creator_previews(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 sealed jsonb, PRIMARY KEY(tenant,project,owner,product)
);
CREATE TABLE IF NOT EXISTS source_events(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 revision integer NOT NULL, seq bigint NOT NULL, event jsonb NOT NULL,
 PRIMARY KEY(tenant,project,owner,product,revision,seq)
);
CREATE TABLE IF NOT EXISTS agent_events(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 run uuid REFERENCES agent_runs NOT NULL, seq bigint NOT NULL, event jsonb NOT NULL,
 PRIMARY KEY(run,seq)
);
CREATE TABLE IF NOT EXISTS agent_commands(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 command uuid PRIMARY KEY, fingerprint text NOT NULL, receipt jsonb NOT NULL
);
CREATE TABLE IF NOT EXISTS agent_prompts(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 agent text NOT NULL, sealed jsonb NOT NULL, PRIMARY KEY(tenant,project,owner,agent)
);
CREATE TABLE IF NOT EXISTS agent_labs(
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 revision bigint NOT NULL, generation bigint NOT NULL, sealed jsonb, deadline timestamptz,
 PRIMARY KEY(tenant,project,owner,product)
);

-- Creation rehearsals have no provider job or billable effect.
CREATE TABLE IF NOT EXISTS creation_runs (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL,
 product text NOT NULL, run uuid NOT NULL, revision bigint NOT NULL,
 snapshot jsonb NOT NULL, PRIMARY KEY(tenant,project,owner,product,run)
);
CREATE UNIQUE INDEX IF NOT EXISTS creation_writer ON creation_runs(tenant,project,owner,product,revision)
 WHERE snapshot->>'state' IN ('waiting','ready','held');
CREATE TABLE IF NOT EXISTS creation_steps (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, trial uuid NOT NULL, effect uuid NOT NULL, approval text NOT NULL,
 expires bigint NOT NULL, balance jsonb NOT NULL, recorded timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(tenant,project,owner,product,run),
 UNIQUE(tenant,project,owner,effect),
 FOREIGN KEY(tenant,project,owner,product,run) REFERENCES creation_runs
);
CREATE TABLE IF NOT EXISTS creation_outbox (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, lease uuid, deadline timestamptz, result text,
 PRIMARY KEY(tenant,project,owner,product,run),
 FOREIGN KEY(tenant,project,owner,product,run) REFERENCES creation_steps
);
-- Append-only content with a separate erasure privilege for the owner.
CREATE TABLE IF NOT EXISTS trial_revisions (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 revision bigint NOT NULL, run uuid NOT NULL, seq bigint NOT NULL CHECK(seq>0),
 command uuid NOT NULL, fingerprint text NOT NULL, action text NOT NULL,
 origin text NOT NULL CHECK(origin IN ('manual','simulated','live')),
 saved timestamptz NOT NULL DEFAULT clock_timestamp(), sealed jsonb,
 PRIMARY KEY(tenant,project,owner,product,run,seq),
 UNIQUE(tenant,project,owner,command)
);
ALTER TABLE trial_revisions ADD COLUMN IF NOT EXISTS effect uuid;
-- Review decisions and their parent digests remain inside the encrypted revision.
CREATE INDEX IF NOT EXISTS trial_owner_current ON trial_revisions
 (tenant,project,owner,product,revision,seq DESC) WHERE sealed IS NOT NULL;
CREATE TABLE IF NOT EXISTS trial_outbox (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, effect uuid NOT NULL, seq bigint NOT NULL, plan text NOT NULL,
 lease uuid, deadline timestamptz, result text CHECK(result IN ('blocked','cancelled')),
 PRIMARY KEY(tenant,project,owner,effect),
 FOREIGN KEY(tenant,project,owner,product,run,seq) REFERENCES trial_revisions DEFERRABLE INITIALLY DEFERRED
);
-- Keep rights-limited material out of the retained intake revision.
CREATE TABLE IF NOT EXISTS trial_evidence (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, seq bigint NOT NULL, source_id text NOT NULL,
 expires bigint NOT NULL, sealed jsonb,
 PRIMARY KEY(tenant,project,owner,product,run,seq),
 FOREIGN KEY(tenant,project,owner,product,run,seq) REFERENCES trial_revisions
 DEFERRABLE INITIALLY DEFERRED
);
CREATE TABLE IF NOT EXISTS creation_commands (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, command uuid NOT NULL, fingerprint text NOT NULL, receipt jsonb NOT NULL,
 PRIMARY KEY(tenant,project,owner,command),
 FOREIGN KEY(tenant,project,owner,product,run) REFERENCES creation_runs
);
CREATE TABLE IF NOT EXISTS creation_events (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, seq bigint NOT NULL, event jsonb NOT NULL,
 PRIMARY KEY(tenant,project,owner,product,run,seq),
 FOREIGN KEY(tenant,project,owner,product,run) REFERENCES creation_runs
);
CREATE TABLE IF NOT EXISTS creation_artifacts (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, digest text NOT NULL, kind text NOT NULL, dependencies text[] NOT NULL,
 PRIMARY KEY(tenant,project,owner,product,run,digest),
 FOREIGN KEY(tenant,project,owner,product,run) REFERENCES creation_runs
);
CREATE TABLE IF NOT EXISTS creation_versions (
 tenant text NOT NULL, project text NOT NULL, owner text NOT NULL, product text NOT NULL,
 run uuid NOT NULL, tree text NOT NULL, parent_tree text, verification text NOT NULL,
 PRIMARY KEY(tenant,project,owner,product,run,tree),
 FOREIGN KEY(tenant,project,owner,product,run,tree) REFERENCES creation_artifacts
);
DO $$
DECLARE tab text;
BEGIN
 FOREACH tab IN ARRAY ARRAY['trial_outbox','trial_evidence','trial_revisions','creation_runs','creation_commands','creation_events','creation_steps','creation_outbox','creation_artifacts','creation_versions','agent_runs','agent_events','source_events','agent_commands','agent_prompts','agent_labs','creator_previews'] LOOP
  EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',tab);
  EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',tab);
  EXECUTE format('DROP POLICY IF EXISTS agent_scope ON %I',tab);
  EXECUTE format('CREATE POLICY agent_scope ON %I TO pilot_api USING(
    tenant=current_setting(''factorium.discovery_tenant'',true)
    AND project=current_setting(''factorium.discovery_project'',true)
    AND owner=current_setting(''factorium.product_owner'',true))',tab);
  EXECUTE format('REVOKE ALL ON %I FROM PUBLIC,pilot_api',tab);
  EXECUTE format('GRANT SELECT,INSERT ON %I TO pilot_api',tab);
 END LOOP;
END $$;
GRANT UPDATE(sealed) ON trial_revisions,trial_evidence TO pilot_api;
DROP POLICY IF EXISTS evidence_erase ON trial_evidence;
CREATE POLICY evidence_erase ON trial_evidence AS RESTRICTIVE FOR UPDATE TO pilot_api
 USING (true) WITH CHECK (sealed IS NULL);
DROP POLICY IF EXISTS trial_erase ON trial_revisions;
CREATE POLICY trial_erase ON trial_revisions AS RESTRICTIVE FOR UPDATE TO pilot_api
 USING (true) WITH CHECK (sealed IS NULL);
GRANT UPDATE(snapshot) ON creation_runs TO pilot_api;
GRANT UPDATE(balance) ON creation_steps TO pilot_api;
GRANT UPDATE(lease,deadline,result) ON trial_outbox,creation_outbox TO pilot_api;
GRANT UPDATE(snapshot,payload,result,sent) ON agent_runs TO pilot_api;
GRANT UPDATE(sealed) ON agent_prompts,creator_previews TO pilot_api;
GRANT UPDATE(revision,generation,sealed,deadline) ON agent_labs TO pilot_api;

-- Enrollment is independent of the active direct menu and its approval generation.
CREATE TABLE IF NOT EXISTS pilot_wrappers(
 version integer PRIMARY KEY CHECK(version>0), fingerprint text UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS pilot_connections(
 id text PRIMARY KEY, owner text NOT NULL, issuer text NOT NULL,
 scope text NOT NULL CHECK(scope IN ('personal','project')),
 provider text NOT NULL CHECK(provider IN ('anthropic','openai','openrouter')),
 revision bigint NOT NULL CHECK(revision>0), key_version integer NOT NULL REFERENCES pilot_wrappers,
 state text NOT NULL CHECK(state IN ('saved','disabled','disconnected')), secret jsonb,
 CHECK((state='saved')=(secret IS NOT NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS connection_slot ON pilot_connections(scope,owner,provider)
 WHERE state <> 'disconnected';
CREATE TABLE IF NOT EXISTS pilot_oauth(
 actor text PRIMARY KEY, ticket text UNIQUE NOT NULL, session_hash text NOT NULL,
 generation bigint NOT NULL, expires timestamptz NOT NULL, key_version integer NOT NULL REFERENCES pilot_wrappers,
 phase text NOT NULL CHECK(phase IN ('pending','returned','exchanging')),
 payload jsonb, CHECK((phase='exchanging')=(payload IS NULL))
);
REVOKE ALL ON pilot_wrappers,pilot_connections,pilot_oauth FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT ON pilot_wrappers TO pilot_api;
GRANT SELECT,INSERT,UPDATE(revision,key_version,state,secret) ON pilot_connections TO pilot_api;
GRANT SELECT,INSERT,UPDATE(phase,payload),DELETE ON pilot_oauth TO pilot_api;

-- Local provider evidence is versioned separately from the execution ledger.
CREATE TABLE IF NOT EXISTS pilot_catalogs(
 connection text NOT NULL REFERENCES pilot_connections, revision bigint NOT NULL,
 token text NOT NULL, snapshot jsonb, expires timestamptz NOT NULL,
 phase text NOT NULL CHECK(phase IN ('refreshing','fresh','checking','verified','quarantined')),
 receipt jsonb, PRIMARY KEY(connection,revision)
);
REVOKE ALL ON pilot_catalogs FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT,UPDATE(token,snapshot,expires,phase,receipt) ON pilot_catalogs TO pilot_api;
CREATE TABLE IF NOT EXISTS pilot_provider_receipts(
 attempt text PRIMARY KEY, connection text NOT NULL REFERENCES pilot_connections,
 revision bigint NOT NULL, evidence jsonb NOT NULL, at timestamptz NOT NULL DEFAULT clock_timestamp()
);
REVOKE ALL ON pilot_provider_receipts FROM PUBLIC,pilot_api;
GRANT INSERT ON pilot_provider_receipts TO pilot_api;

-- Reserve one fixed capability check before sending. Count interrupted attempts.
CREATE TABLE IF NOT EXISTS pilot_endpoint_checks(
 endpoint text NOT NULL, day bigint NOT NULL, digest text NOT NULL, feature text NOT NULL,
 checked timestamptz NOT NULL DEFAULT clock_timestamp(), result jsonb,
 PRIMARY KEY(endpoint,day,digest,feature)
);
REVOKE ALL ON pilot_endpoint_checks FROM PUBLIC,pilot_api;
GRANT SELECT,INSERT,UPDATE(result) ON pilot_endpoint_checks TO pilot_api;
