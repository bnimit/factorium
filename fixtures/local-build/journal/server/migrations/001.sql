CREATE TABLE check_ins (
    day date PRIMARY KEY,
    mood text NOT NULL CHECK (mood IN ('Good','Okay','Low')),
    note text CHECK (length(note)<=120),
    revision integer NOT NULL CHECK (revision>0)
);
GRANT SELECT,INSERT,UPDATE(mood,note,revision) ON check_ins TO journal;
