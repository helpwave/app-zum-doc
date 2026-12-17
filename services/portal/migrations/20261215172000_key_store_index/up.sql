CREATE TABLE key_store_index (
    key_id TEXT PRIMARY KEY,
    public_key BYTEA NOT NULL,
    store_name TEXT NOT NULL,
    current BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL
);
