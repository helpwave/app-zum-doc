DROP INDEX IF EXISTS relay_messages_group_sequence_idx;

ALTER TABLE relay_messages DROP COLUMN sequence_number;
