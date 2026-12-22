ALTER TABLE runs ADD COLUMN evidence_case text NOT NULL DEFAULT 'complete'
 CHECK(evidence_case IN ('complete','missing','disputed'));
