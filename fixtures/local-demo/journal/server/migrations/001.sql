CREATE TABLE entries (
    day date PRIMARY KEY,
    mood integer NOT NULL CHECK (mood BETWEEN 1 AND 5),
    note text NOT NULL CHECK (length(note) <= 280),
    revision integer NOT NULL CHECK (revision > 0)
);
GRANT SELECT, INSERT, UPDATE ON entries TO journal;
