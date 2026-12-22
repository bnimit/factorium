ALTER TABLE calls ADD COLUMN verdict jsonb;
-- Only a validated, settled result can produce a current report verdict.
CREATE FUNCTION validate_result() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF NEW.context IS NOT NULL THEN
    IF NEW.context->'contract'->>'producer' IS DISTINCT FROM NEW.role OR
       NEW.context->'contract'->>'verifier' IS DISTINCT FROM 'fixture_validator'
       OR NEW.deadline<=clock_timestamp() THEN RAISE EXCEPTION 'invalid contract'; END IF;
    NEW.verdict := NEW.context->'contract' || jsonb_build_object('subject',NEW.proof,
       'verdict','pass','context',NEW.context->>'id','kind','fixture_report');
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER record_verdict BEFORE UPDATE OF billed ON calls FOR EACH ROW
 WHEN (OLD.billed IS NULL AND NEW.billed IS NOT NULL) EXECUTE FUNCTION validate_result();

ALTER FUNCTION verified_candidate(runs) RENAME TO verified_sources;
CREATE FUNCTION verified_candidate(r runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT verified_sources(r) AND coalesce(
   r.snapshot->'verification' @> '{"candidate":5,"verdict":"pass","criterion":"AC3","verifier":"automation","observations":[0,1]}'
   AND r.snapshot->'verification'->'observations'='[0,1]'::jsonb
   AND r.snapshot->'verification'->>'subject'=r.snapshot->'manifest'->>'digest'
   AND r.snapshot->'verification'->'tests'=r.policy->'tests'
   AND jsonb_array_length(r.snapshot->'failures')=1
   AND r.snapshot->'failures'->0 @> '{"candidate":4,"trace":"proof_17","verdict":"fail"}'
   AND NOT EXISTS(SELECT 1 FROM calls c WHERE c.tenant=r.tenant AND c.project=r.project AND c.id=r.id
    AND (c.verdict->>'verdict' IS DISTINCT FROM 'pass' OR c.verdict->>'subject' IS DISTINCT FROM c.proof
      OR c.verdict->>'context' IS DISTINCT FROM c.context->>'id' OR c.verdict->>'producer' IS DISTINCT FROM c.role
      OR c.verdict->>'verifier' IS DISTINCT FROM 'fixture_validator')),false)
$$;
