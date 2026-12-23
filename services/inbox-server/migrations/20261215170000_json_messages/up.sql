DELETE FROM inbox_messages;
ALTER TABLE inbox_messages DROP COLUMN read_date;
ALTER TABLE inbox_messages DROP COLUMN message_cipher;
ALTER TABLE inbox_messages ADD COLUMN message JSONB NOT NULL;
