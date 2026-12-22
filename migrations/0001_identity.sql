CREATE ROLE factorium_app LOGIN NOSUPERUSER NOBYPASSRLS;
CREATE TABLE projects(
    tenant text NOT NULL, project text NOT NULL,
    version bigint NOT NULL DEFAULT 1, open boolean NOT NULL DEFAULT true,
    PRIMARY KEY(tenant,project)
);
CREATE TABLE identities(actor text PRIMARY KEY, tenant text NOT NULL, UNIQUE(tenant,actor));
CREATE TABLE memberships(
    tenant text NOT NULL, project text NOT NULL, actor text NOT NULL,
    role text NOT NULL CHECK(role IN ('viewer','operator','editor','approver','admin')),
    PRIMARY KEY(tenant,project,actor),
    FOREIGN KEY(tenant,actor) REFERENCES identities(tenant,actor),
    FOREIGN KEY(tenant,project) REFERENCES projects
);
CREATE TABLE sessions(
    token_hash bytea PRIMARY KEY, nonce text NOT NULL UNIQUE,
    actor text NOT NULL REFERENCES identities(actor), expires timestamptz NOT NULL
);
CREATE TABLE audit(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, tenant text NOT NULL,
    project text NOT NULL, actor text NOT NULL, action text NOT NULL, detail jsonb NOT NULL,
    created timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE outbox(
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, tenant text NOT NULL,
    project text NOT NULL, topic text NOT NULL, payload jsonb NOT NULL,
    created timestamptz NOT NULL DEFAULT now(), delivered timestamptz,
    FOREIGN KEY(tenant,project) REFERENCES projects
);
CREATE TABLE commands(
    tenant text NOT NULL, project text NOT NULL, key text NOT NULL,
    actor text NOT NULL, request jsonb NOT NULL, result jsonb NOT NULL,
    PRIMARY KEY(tenant,project,key), FOREIGN KEY(tenant,project) REFERENCES projects
);
CREATE FUNCTION scoped(t text,p text) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT t=current_setting('factorium.tenant',true) AND p=current_setting('factorium.project',true)
$$;
DO $$
DECLARE tbl text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY['projects','memberships','audit','outbox','commands'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',tbl);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',tbl);
        EXECUTE format('CREATE POLICY project_scope ON %I USING (scoped(tenant,project))',tbl);
    END LOOP;
END $$;
GRANT SELECT ON projects,memberships,identities,sessions,commands,outbox TO factorium_app;
GRANT INSERT ON sessions,commands,outbox,audit TO factorium_app;
GRANT UPDATE(open,version) ON projects TO factorium_app;
GRANT UPDATE(delivered) ON outbox TO factorium_app;
