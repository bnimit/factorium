CREATE TABLE people (name text PRIMARY KEY);
CREATE TABLE tools (name text PRIMARY KEY, owner text NOT NULL REFERENCES people);
CREATE TABLE requests (tool text REFERENCES tools, borrower text REFERENCES people, status text NOT NULL CHECK(status IN ('pending','active','returned')), PRIMARY KEY(tool,borrower));
CREATE UNIQUE INDEX one_loan ON requests (tool) WHERE status='active';
CREATE TABLE deadlines(tool text PRIMARY KEY REFERENCES tools, due text NOT NULL);
