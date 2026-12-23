DROP TABLE practices;

CREATE TABLE practices (
    practice TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    address TEXT NOT NULL,
    inbox_pk TEXT NOT NULL,
    inbox_key_id TEXT NOT NULL DEFAULT ''
);

CREATE INDEX practices_name_idx ON practices (name);
