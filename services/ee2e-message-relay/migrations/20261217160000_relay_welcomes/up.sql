CREATE TABLE relay_welcomes (
    device BYTEA NOT NULL,
    group_id BYTEA NOT NULL REFERENCES relay_groups (group_id) ON DELETE CASCADE,
    epoch BIGINT NOT NULL,
    welcome BYTEA NOT NULL,
    PRIMARY KEY (device, group_id)
);
