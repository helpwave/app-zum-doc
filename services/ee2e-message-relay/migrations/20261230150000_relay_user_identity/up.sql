DROP TABLE IF EXISTS relay_welcomes;
DROP TABLE IF EXISTS relay_members;
DROP TABLE IF EXISTS relay_messages;
DROP TABLE IF EXISTS relay_groups;

CREATE TABLE users (
    id BYTEA PRIMARY KEY,
    public_key BYTEA NOT NULL UNIQUE
);

CREATE TABLE devices (
    id BYTEA PRIMARY KEY,
    user_id BYTEA NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    public_key BYTEA NOT NULL UNIQUE
);

CREATE INDEX devices_user_id_idx ON devices (user_id);

CREATE TABLE groups (
    group_id BYTEA PRIMARY KEY,
    epoch BIGINT NOT NULL,
    owner BYTEA NOT NULL REFERENCES users (id)
);

CREATE TABLE members (
    group_id BYTEA NOT NULL REFERENCES groups (group_id) ON DELETE CASCADE,
    member BYTEA NOT NULL REFERENCES users (id),
    PRIMARY KEY (group_id, member)
);

CREATE TABLE welcomes (
    device BYTEA NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    group_id BYTEA NOT NULL REFERENCES groups (group_id) ON DELETE CASCADE,
    epoch BIGINT NOT NULL,
    welcome BYTEA NOT NULL,
    PRIMARY KEY (device, group_id)
);

CREATE TABLE messages (
    id BIGSERIAL PRIMARY KEY,
    group_id BYTEA NOT NULL,
    epoch BIGINT NOT NULL,
    sender BYTEA NOT NULL,
    message_cipher BYTEA NOT NULL,
    server_receive_date TIMESTAMPTZ NOT NULL,
    sequence_number BIGINT NOT NULL
);

CREATE INDEX messages_group_idx ON messages (group_id, id);

CREATE UNIQUE INDEX messages_group_sequence_idx
    ON messages (group_id, sequence_number);
