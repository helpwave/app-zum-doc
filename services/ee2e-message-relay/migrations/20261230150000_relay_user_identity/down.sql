DROP TABLE IF EXISTS welcomes;
DROP TABLE IF EXISTS members;
DROP TABLE IF EXISTS messages;
DROP TABLE IF EXISTS groups;
DROP TABLE IF EXISTS devices;
DROP TABLE IF EXISTS users;

CREATE TABLE relay_groups (
    group_id BYTEA PRIMARY KEY,
    epoch BIGINT NOT NULL,
    owner BYTEA NOT NULL
);

CREATE TABLE relay_members (
    group_id BYTEA NOT NULL REFERENCES relay_groups (group_id) ON DELETE CASCADE,
    member BYTEA NOT NULL,
    PRIMARY KEY (group_id, member)
);

CREATE TABLE relay_messages (
    id BIGSERIAL PRIMARY KEY,
    group_id BYTEA NOT NULL,
    epoch BIGINT NOT NULL,
    sender BYTEA NOT NULL,
    message_cipher BYTEA NOT NULL,
    server_receive_date TIMESTAMPTZ NOT NULL,
    sequence_number BIGINT NOT NULL
);

CREATE INDEX relay_messages_group_idx ON relay_messages (group_id, id);

CREATE UNIQUE INDEX relay_messages_group_sequence_idx
    ON relay_messages (group_id, sequence_number);

CREATE TABLE relay_welcomes (
    device BYTEA NOT NULL,
    group_id BYTEA NOT NULL REFERENCES relay_groups (group_id) ON DELETE CASCADE,
    epoch BIGINT NOT NULL,
    welcome BYTEA NOT NULL,
    PRIMARY KEY (device, group_id)
);
