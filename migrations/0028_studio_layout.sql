ALTER TABLE studio_previews ADD COLUMN layouts jsonb NOT NULL DEFAULT '[]'
  CHECK (jsonb_typeof(layouts)='array' AND jsonb_array_length(layouts)<=19);
GRANT UPDATE (layouts) ON studio_previews TO factorium_app;
