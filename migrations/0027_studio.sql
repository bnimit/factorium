-- The preview is private even after the approved task becomes visible to reviewers.
-- An immutable definition and bounded sample rows share a single transaction lock.
CREATE TABLE studio_previews (
    tenant text NOT NULL, project text NOT NULL, idea text NOT NULL,
    owner text NOT NULL, run text NOT NULL, revision text NOT NULL,
    definition jsonb NOT NULL CHECK (jsonb_typeof(definition) = 'object'),
    data_version bigint NOT NULL DEFAULT 0 CHECK (data_version >= 0),
    records jsonb NOT NULL CHECK (jsonb_typeof(records) = 'array' AND jsonb_array_length(records) <= 500),
    check_results jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(check_results) = 'array'),
    PRIMARY KEY (tenant, project, idea, run),
    FOREIGN KEY (tenant, project, idea) REFERENCES ideas ON DELETE CASCADE,
    FOREIGN KEY (tenant, owner) REFERENCES identities (tenant, actor)
);
ALTER TABLE studio_previews ENABLE ROW LEVEL SECURITY;
ALTER TABLE studio_previews FORCE ROW LEVEL SECURITY;
CREATE POLICY private_preview ON studio_previews USING (
    scoped(tenant, project)
    AND owner = current_setting('factorium.preview_owner', true)
    AND run = current_setting('factorium.preview_run', true)
    AND EXISTS (SELECT 1 FROM ideas i WHERE i.id=idea AND i.tenant=studio_previews.tenant
        AND i.project=studio_previews.project AND i.author=studio_previews.owner
        AND i.state->>'run'=studio_previews.run)
);
GRANT SELECT,INSERT,DELETE ON studio_previews TO factorium_app;
GRANT UPDATE (data_version,records,check_results) ON studio_previews TO factorium_app;
