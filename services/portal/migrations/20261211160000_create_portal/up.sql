CREATE TABLE portal_settings (
    id TEXT PRIMARY KEY,
    default_office_id TEXT NOT NULL,
    has_doctors_office BOOLEAN NOT NULL,
    public_key JSONB
);

CREATE TABLE patients (
    id TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    body JSONB NOT NULL
);

CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    body JSONB NOT NULL
);

CREATE TABLE conversation_messages (
    conversation_id TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

CREATE TABLE offices (
    locale TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

CREATE TABLE practice_requests (
    locale TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

CREATE TABLE specializations (
    locale TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

CREATE TABLE roster_entries (
    id TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    body JSONB NOT NULL
);

CREATE TABLE insurers (
    id TEXT PRIMARY KEY,
    body JSONB NOT NULL
);
