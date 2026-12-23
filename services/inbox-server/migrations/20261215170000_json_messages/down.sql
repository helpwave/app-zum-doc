ALTER TABLE inbox_messages DROP COLUMN message;
ALTER TABLE inbox_messages ADD COLUMN message_cipher BYTEA NOT NULL;
ALTER TABLE inbox_messages ADD COLUMN read_date TIMESTAMPTZ;
