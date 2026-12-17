DROP TABLE practices;

CREATE TABLE practices (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    profile JSONB NOT NULL
);

CREATE INDEX practices_name_idx ON practices (name);
