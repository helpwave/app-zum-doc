ALTER TABLE relay_messages ADD COLUMN sequence_number BIGINT;

UPDATE relay_messages AS message
SET sequence_number = numbered.seq
FROM (
    SELECT id, ROW_NUMBER() OVER (PARTITION BY group_id ORDER BY id) AS seq
    FROM relay_messages
) AS numbered
WHERE message.id = numbered.id;

ALTER TABLE relay_messages ALTER COLUMN sequence_number SET NOT NULL;

CREATE UNIQUE INDEX relay_messages_group_sequence_idx
    ON relay_messages (group_id, sequence_number);
