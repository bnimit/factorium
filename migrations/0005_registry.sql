CREATE TABLE agent_versions(
 tenant text NOT NULL, project text NOT NULL, role text NOT NULL, version bigint NOT NULL,
 author text NOT NULL, prompt text NOT NULL, evaluation jsonb NOT NULL,
 PRIMARY KEY(tenant,project,role,version), FOREIGN KEY(tenant,project) REFERENCES projects
);
CREATE TABLE agent_heads(
 tenant text NOT NULL, project text NOT NULL, role text NOT NULL,
 active bigint NOT NULL DEFAULT 1, generation bigint NOT NULL DEFAULT 1,
 PRIMARY KEY(tenant,project,role),
 FOREIGN KEY(tenant,project,role,active) REFERENCES agent_versions
);
ALTER TABLE runs ADD COLUMN pins jsonb NOT NULL DEFAULT '{}';
ALTER TABLE agent_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_versions FORCE ROW LEVEL SECURITY;
ALTER TABLE agent_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_heads FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON agent_versions USING(scoped(tenant,project));
CREATE POLICY project_scope ON agent_heads USING(scoped(tenant,project));
GRANT SELECT, INSERT ON agent_versions TO factorium_app;
GRANT SELECT, UPDATE(active,generation) ON agent_heads TO factorium_app;
