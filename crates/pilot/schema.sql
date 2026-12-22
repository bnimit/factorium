CREATE TABLE IF NOT EXISTS pilot_control(
 singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
 tenant text NOT NULL, project text NOT NULL, policy text NOT NULL,
 enabled boolean NOT NULL DEFAULT true, generation bigint NOT NULL DEFAULT 1
);
ALTER TABLE pilot_control ADD COLUMN IF NOT EXISTS settings jsonb NOT NULL DEFAULT '{}';
CREATE TABLE IF NOT EXISTS pilot_jobs(
 digest text PRIMARY KEY, subject jsonb NOT NULL, requested_by text NOT NULL,
 created timestamptz NOT NULL DEFAULT now(), expires timestamptz NOT NULL DEFAULT now()+interval '10 minutes',
 maximum bigint NOT NULL CHECK(maximum>0), charged bigint CHECK(charged BETWEEN 0 AND maximum),
 state text NOT NULL DEFAULT 'review' CHECK(state IN ('review','rejected','sending','complete','uncertain')),
 result jsonb, reviewer text,
 CHECK((state='complete')=(charged IS NOT NULL AND result IS NOT NULL))
);
CREATE TABLE IF NOT EXISTS pilot_audit(
 seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, at timestamptz NOT NULL DEFAULT clock_timestamp(),
 actor text NOT NULL, event text NOT NULL, subject text NOT NULL
);
REVOKE ALL ON pilot_control,pilot_jobs,pilot_audit FROM PUBLIC,pilot_api;
GRANT SELECT,UPDATE(enabled,generation,settings) ON pilot_control TO pilot_api;
GRANT SELECT,INSERT(digest,subject,requested_by,maximum),UPDATE(state,reviewer,result,charged) ON pilot_jobs TO pilot_api;
GRANT INSERT(actor,event,subject) ON pilot_audit TO pilot_api;
