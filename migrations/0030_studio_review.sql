ALTER TABLE studio_previews ADD COLUMN review jsonb;
GRANT UPDATE (review) ON studio_previews TO factorium_app;
