-- Fail closed at review, relay and consumption. A descriptor without a
-- matching, settled independent check is insufficient for a managed receipt.
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean
LANGUAGE sql STABLE SET search_path=pg_catalog,public AS $$
 SELECT coalesce(
    r.snapshot->'manifest'->>'verdict'='pass'
    AND r.snapshot->'manifest'->>'verifier'='automation'
    AND r.snapshot->'manifest'->>'egress'='denied'
    AND r.snapshot->'manifest'->>'digest'=
        encode(sha256(convert_to(r.snapshot->'manifest'->>'patch','UTF8')),'hex')
    AND (SELECT count(*)=8 AND count(billed)=8 AND sum(billed)<=r.cap
          AND bool_and(version=(r.pins->>role)::bigint)
          AND bool_or(role='automation' AND operation='verify' AND tool='sandbox.test'
            AND proof=r.snapshot->'manifest'->>'digest')
         FROM calls c WHERE c.tenant=r.tenant AND c.project=r.project AND c.id=r.id),
    false)
$$;

CREATE FUNCTION enforce_verification() RETURNS trigger
LANGUAGE plpgsql SET search_path=pg_catalog,public AS $$
BEGIN
 IF NOT EXISTS (SELECT 1 FROM runs r WHERE r.tenant=NEW.tenant AND r.project=NEW.project
                 AND r.id=NEW.id AND verified_candidate(r)) THEN
   RAISE EXCEPTION 'missing candidate verification';
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER require_verified BEFORE UPDATE OF consumed ON grants
 FOR EACH ROW WHEN (NEW.consumed IS NOT NULL AND OLD.consumed IS NULL)
 EXECUTE FUNCTION enforce_verification();
