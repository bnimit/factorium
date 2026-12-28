CREATE TABLE line_items (
    id uuid PRIMARY KEY,
    label text NOT NULL CHECK (length(trim(label)) BETWEEN 1 AND 80),
    amount_cents integer NOT NULL CHECK (amount_cents BETWEEN 1 AND 99999999),
    people integer NOT NULL CHECK (people=__COUNT__),
    added bigint GENERATED ALWAYS AS IDENTITY
);
GRANT SELECT,INSERT ON line_items TO journal;
