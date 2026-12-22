CREATE TABLE github_drafts(
 tenant text NOT NULL, project text NOT NULL, realm text NOT NULL, installation bigint NOT NULL,
 repository bigint NOT NULL, id text NOT NULL, creator text NOT NULL, subject jsonb NOT NULL,
 digest text NOT NULL, expires timestamptz NOT NULL DEFAULT now()+interval '30 minutes',
 created timestamptz NOT NULL DEFAULT now(),
 status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','rejected','sending','uncertain','confirmed')),
 reviewer text, receipt jsonb, PRIMARY KEY(tenant,project,id),
 FOREIGN KEY(tenant,project,realm,installation,repository) REFERENCES github_repositories,
 CHECK(creator<>reviewer), CHECK((status='pending')=(reviewer IS NULL)),
 CHECK((status='confirmed')=(receipt IS NOT NULL))
);
-- A lost reply must never allow a second submission on this branch.
CREATE UNIQUE INDEX github_one_dispatch ON github_drafts(tenant,project,realm,installation,repository,(subject->>'head'))
 WHERE status IN ('sending','uncertain');
-- A stale remote list cannot authorize resubmission of a confirmed revision.
CREATE UNIQUE INDEX github_one_revision ON github_drafts(tenant,project,realm,installation,repository,
 (subject->>'head'),(subject->'evidence'->>'head_sha'))
 WHERE status IN ('sending','uncertain','confirmed');
ALTER TABLE github_drafts ENABLE ROW LEVEL SECURITY;
ALTER TABLE github_drafts FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON github_drafts USING(scoped(tenant,project));
GRANT SELECT,INSERT,UPDATE(status,reviewer,receipt) ON github_drafts TO factorium_app;
GRANT UPDATE(login) ON github_identities TO factorium_app;
