CREATE TABLE practices (
    practice TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    address TEXT NOT NULL,
    inbox_pk TEXT NOT NULL
);

CREATE INDEX practices_name_idx ON practices (name);
