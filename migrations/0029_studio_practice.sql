ALTER TABLE studio_previews ADD COLUMN practice jsonb,
 ADD COLUMN evidence_version bigint NOT NULL DEFAULT 0,
 ADD COLUMN repeat_task boolean NOT NULL DEFAULT false;
GRANT UPDATE (practice,evidence_version,repeat_task) ON studio_previews TO factorium_app;
