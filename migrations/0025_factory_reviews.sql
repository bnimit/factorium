CREATE UNIQUE INDEX one_active_factory_run ON runs(tenant,project,issue)
 WHERE issue LIKE 'brief-%' AND snapshot->>'phase' NOT IN ('completed','blocked','cancelled');
CREATE TABLE factory_reviews(
 tenant text NOT NULL, project text NOT NULL, id text NOT NULL, subject text NOT NULL,
 gate text NOT NULL CHECK(gate IN ('G1','G2','G3')), actor text NOT NULL,
 generation bigint NOT NULL, action text NOT NULL CHECK(action IN ('approve','reject','cancel')),
 reason text NOT NULL, created timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(tenant,project,id,subject), FOREIGN KEY(tenant,project,id) REFERENCES runs
);
ALTER TABLE factory_reviews ENABLE ROW LEVEL SECURITY;
ALTER TABLE factory_reviews FORCE ROW LEVEL SECURITY;
CREATE POLICY project_scope ON factory_reviews USING(scoped(tenant,project));
GRANT SELECT,INSERT ON factory_reviews TO factorium_app;
