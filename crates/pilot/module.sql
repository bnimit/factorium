-- Install only in the dedicated module database. Pre-provision module_gateway
-- as a non-owner without role inheritance. A custodian pins exactly one scope.
CREATE TABLE IF NOT EXISTS module_assignment(
 singleton boolean PRIMARY KEY CHECK(singleton),
 pin text UNIQUE NOT NULL CHECK(length(pin)=64),
 withdrawn boolean NOT NULL DEFAULT false
);
CREATE TABLE IF NOT EXISTS module_attempt(
 stage smallint PRIMARY KEY CHECK(stage IN (0,1)),
 scope text NOT NULL REFERENCES module_assignment(pin),
 lease text NOT NULL UNIQUE, quote jsonb NOT NULL,
 reserved bigint NOT NULL CHECK(reserved>0),
 state text NOT NULL CHECK(state IN ('reserved','held','settled','cancelled')),
 sent_at timestamptz, provider_id text UNIQUE, usage_digest text,
 response_digest text, source_digest text, tree_digest text,
 settled bigint CHECK(settled BETWEEN 0 AND reserved),
 settlement jsonb
);
CREATE TABLE IF NOT EXISTS module_audit(
 at timestamptz NOT NULL DEFAULT clock_timestamp(), event text NOT NULL, digest text NOT NULL
);
REVOKE ALL ON module_assignment,module_attempt,module_audit FROM PUBLIC,module_gateway;
GRANT SELECT,UPDATE(withdrawn) ON module_assignment TO module_gateway;
GRANT SELECT,INSERT,UPDATE(state,sent_at,provider_id,usage_digest,response_digest,source_digest,tree_digest,settled,settlement)
 ON module_attempt TO module_gateway;
GRANT INSERT,SELECT(event,digest) ON module_audit TO module_gateway;
