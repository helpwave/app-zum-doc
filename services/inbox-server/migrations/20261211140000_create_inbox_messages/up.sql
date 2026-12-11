CREATE TABLE inbox_counters (
    inbox TEXT PRIMARY KEY,
    last_id BIGINT NOT NULL
);

CREATE TABLE inbox_messages (
    inbox TEXT NOT NULL,
    id BIGINT NOT NULL,
    message_cipher BYTEA NOT NULL,
    server_receive_date TIMESTAMPTZ NOT NULL,
    read_date TIMESTAMPTZ,
    PRIMARY KEY (inbox, id)
);
