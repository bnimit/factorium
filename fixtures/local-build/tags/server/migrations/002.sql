ALTER TABLE check_ins ADD COLUMN tag text CHECK (length(tag) BETWEEN 1 AND 24 AND tag = btrim(tag));
GRANT UPDATE(tag) ON check_ins TO journal;
