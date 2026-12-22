-- Synthetic roles only. Never provision a live identity from these names.
INSERT INTO projects(tenant,project) VALUES
('fixture_tenant','visualizer-import-pilot'),('fixture_tenant','private'),
('other_tenant','visualizer-import-pilot') ON CONFLICT DO NOTHING;
INSERT INTO identities(actor,tenant) VALUES
('viewer','fixture_tenant'),('operator','fixture_tenant'),('editor','fixture_tenant'),
('maintainer','fixture_tenant'),('admin','fixture_tenant'),('outsider','other_tenant')
ON CONFLICT DO NOTHING;
INSERT INTO memberships(tenant,project,actor,role)
SELECT tenant,'visualizer-import-pilot',actor,CASE WHEN actor='maintainer' THEN 'approver' ELSE actor END
FROM identities WHERE tenant='fixture_tenant' AND actor IN ('viewer','operator','editor','maintainer','admin') ON CONFLICT DO NOTHING;
