ALTER TABLE messages_metadata
    ADD COLUMN status TEXT NOT NULL DEFAULT 'processed';
