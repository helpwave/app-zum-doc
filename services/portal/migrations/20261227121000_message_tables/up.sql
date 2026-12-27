CREATE TABLE messages_metadata (
    group_id TEXT NOT NULL,
    sequence_number BIGINT NOT NULL,
    epoch BIGINT NOT NULL,
    server_received_at BIGINT NOT NULL,
    received_at BIGINT NOT NULL,
    send_at BIGINT NOT NULL,
    sender_id TEXT NOT NULL,
    type TEXT NOT NULL,
    PRIMARY KEY (group_id, sequence_number)
);

CREATE INDEX messages_metadata_received_idx
    ON messages_metadata (group_id, received_at DESC);

CREATE TABLE acknowledgement_messages (
    group_id TEXT NOT NULL,
    sequence_number BIGINT NOT NULL,
    acknowledged_from BIGINT NOT NULL,
    acknowledged_until BIGINT NOT NULL,
    user_id TEXT NOT NULL,
    status TEXT NOT NULL,
    PRIMARY KEY (group_id, sequence_number)
);

CREATE TABLE text_messages (
    group_id TEXT NOT NULL,
    sequence_number BIGINT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (group_id, sequence_number)
);

CREATE TABLE file_messages (
    group_id TEXT NOT NULL,
    sequence_number BIGINT NOT NULL,
    location TEXT NOT NULL,
    size BIGINT NOT NULL,
    name TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    PRIMARY KEY (group_id, sequence_number)
);

CREATE TABLE image_messages (
    group_id TEXT NOT NULL,
    sequence_number BIGINT NOT NULL,
    location TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    PRIMARY KEY (group_id, sequence_number)
);

CREATE TABLE group_members (
    group_id TEXT NOT NULL,
    epoch BIGINT NOT NULL,
    user_id TEXT NOT NULL,
    PRIMARY KEY (group_id, epoch, user_id)
);

CREATE TABLE member_acknowledgements (
    group_id TEXT NOT NULL,
    epoch BIGINT NOT NULL,
    member_id TEXT NOT NULL,
    status TEXT NOT NULL,
    acknowledged_from BIGINT NOT NULL,
    acknowledged_until BIGINT NOT NULL,
    PRIMARY KEY (group_id, epoch, member_id)
);

CREATE TABLE group_acknowledgements (
    group_id TEXT NOT NULL,
    epoch BIGINT NOT NULL,
    status TEXT NOT NULL,
    acknowledged_from BIGINT NOT NULL,
    acknowledged_until BIGINT NOT NULL,
    PRIMARY KEY (group_id, epoch)
);

CREATE TABLE outgoing_messages (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    type TEXT NOT NULL,
    payload TEXT NOT NULL,
    cipher TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    state TEXT NOT NULL
);

CREATE TABLE portal_runtime (
    id TEXT PRIMARY KEY,
    relay_cursor BIGINT NOT NULL
);
