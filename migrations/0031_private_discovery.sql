CREATE TABLE discovery_drafts (
 tenant text NOT NULL, project text NOT NULL, author text NOT NULL, id text NOT NULL,
 version bigint NOT NULL CHECK(version BETWEEN 1 AND 100),
 source text, expires timestamptz NOT NULL DEFAULT now()+interval '30 days',
 PRIMARY KEY(tenant,project,author,id),
 FOREIGN KEY(tenant,project) REFERENCES projects,
 FOREIGN KEY(tenant,author) REFERENCES identities(tenant,actor),
 FOREIGN KEY(tenant,project,source) REFERENCES ideas(tenant,project,id) ON DELETE CASCADE,
 UNIQUE(tenant,project,author,source)
);
CREATE TABLE discovery_revisions (
 tenant text NOT NULL, project text NOT NULL, author text NOT NULL, id text NOT NULL,
 version bigint NOT NULL, data jsonb NOT NULL, digest text NOT NULL,
 saved timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(tenant,project,author,id,version),
 FOREIGN KEY(tenant,project,author,id) REFERENCES discovery_drafts ON DELETE CASCADE
);
ALTER TABLE discovery_drafts ENABLE ROW LEVEL SECURITY;
ALTER TABLE discovery_drafts FORCE ROW LEVEL SECURITY;
ALTER TABLE discovery_revisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE discovery_revisions FORCE ROW LEVEL SECURITY;
CREATE POLICY private ON discovery_drafts USING
 (scoped(tenant,project) AND author=current_setting('factorium.discovery_owner',true));
CREATE POLICY private ON discovery_revisions USING
 (scoped(tenant,project) AND author=current_setting('factorium.discovery_owner',true));
GRANT SELECT,INSERT,DELETE,UPDATE(version,expires) ON discovery_drafts TO factorium_app;
GRANT SELECT,INSERT ON discovery_revisions TO factorium_app;
CREATE INDEX discovery_expiry ON discovery_drafts(expires);
CREATE FUNCTION purge_expired_discoveries() RETURNS void LANGUAGE SQL
 SECURITY DEFINER SET search_path=pg_catalog,public AS
 'DELETE FROM public.discovery_drafts WHERE expires<=clock_timestamp()';
REVOKE ALL ON FUNCTION purge_expired_discoveries() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION purge_expired_discoveries() TO factorium_app;
