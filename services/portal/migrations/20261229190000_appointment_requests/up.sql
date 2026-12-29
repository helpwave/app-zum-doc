CREATE TABLE request_messages (
    group_id TEXT NOT NULL,
    sequence_number BIGINT NOT NULL,
    request_type TEXT NOT NULL,
    request_id TEXT NOT NULL,
    request_sequence_number BIGINT NOT NULL,
    command JSONB NOT NULL,
    PRIMARY KEY (group_id, sequence_number)
);

CREATE INDEX request_messages_request_idx
    ON request_messages (request_id, request_sequence_number);

CREATE TABLE appointment_request (
    id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    request_sequence_number BIGINT NOT NULL,
    status TEXT NOT NULL,
    appointment_slot_id TEXT
);

CREATE INDEX appointment_request_group_idx
    ON appointment_request (group_id);

CREATE TABLE appointment_request_slots (
    id TEXT PRIMARY KEY,
    appointment_request_id TEXT NOT NULL,
    start TIMESTAMPTZ NOT NULL,
    duration INTEGER
);

CREATE INDEX appointment_request_slots_request_idx
    ON appointment_request_slots (appointment_request_id);
