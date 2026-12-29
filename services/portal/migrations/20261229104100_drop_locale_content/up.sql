DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'offices'
          AND column_name = 'locale'
    ) THEN
        RETURN;
    END IF;

    CREATE TABLE offices_next (
        id TEXT PRIMARY KEY,
        position INTEGER NOT NULL,
        body JSONB NOT NULL
    );

    INSERT INTO offices_next (id, position, body)
    SELECT office->>'id', (ordinality - 1)::INTEGER, office - 'specialization'
    FROM offices,
    LATERAL jsonb_array_elements(body) WITH ORDINALITY AS items(office, ordinality)
    WHERE locale = 'de-DE'
      AND office->>'id' IS NOT NULL;

    INSERT INTO offices_next (id, position, body)
    SELECT office->>'id', (ordinality - 1)::INTEGER, office - 'specialization'
    FROM offices,
    LATERAL jsonb_array_elements(body) WITH ORDINALITY AS items(office, ordinality)
    WHERE locale = 'en-US'
      AND office->>'id' IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM offices_next);

    DROP TABLE offices;
    ALTER TABLE offices_next RENAME TO offices;

    CREATE TABLE specializations_next (
        id TEXT PRIMARY KEY,
        position INTEGER NOT NULL,
        body JSONB NOT NULL
    );

    INSERT INTO specializations_next (id, position, body)
    SELECT item->>'id', (ordinality - 1)::INTEGER, item
    FROM specializations,
    LATERAL jsonb_array_elements(body) WITH ORDINALITY AS items(item, ordinality)
    WHERE locale = 'en-US'
      AND item->>'id' IS NOT NULL;

    INSERT INTO specializations_next (id, position, body)
    SELECT item->>'id', (ordinality - 1)::INTEGER, item
    FROM specializations,
    LATERAL jsonb_array_elements(body) WITH ORDINALITY AS items(item, ordinality)
    WHERE locale = 'de-DE'
      AND item->>'id' IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM specializations_next);

    DROP TABLE specializations;
    ALTER TABLE specializations_next RENAME TO specializations;

    CREATE TABLE practice_requests_next (
        id TEXT PRIMARY KEY,
        position INTEGER NOT NULL,
        body JSONB NOT NULL
    );

    INSERT INTO practice_requests_next (id, position, body)
    SELECT item->>'id',
           (ordinality - 1)::INTEGER,
           CASE
             WHEN item->>'kind' = 'chat' THEN jsonb_set(item, '{title}', '"chatRequest"'::jsonb)
             ELSE item
           END
    FROM practice_requests,
    LATERAL jsonb_array_elements(body) WITH ORDINALITY AS items(item, ordinality)
    WHERE locale = 'de-DE'
      AND item->>'id' IS NOT NULL;

    INSERT INTO practice_requests_next (id, position, body)
    SELECT item->>'id',
           (ordinality - 1)::INTEGER,
           CASE
             WHEN item->>'kind' = 'chat' THEN jsonb_set(item, '{title}', '"chatRequest"'::jsonb)
             ELSE item
           END
    FROM practice_requests,
    LATERAL jsonb_array_elements(body) WITH ORDINALITY AS items(item, ordinality)
    WHERE locale = 'en-US'
      AND item->>'id' IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM practice_requests_next);

    DROP TABLE practice_requests;
    ALTER TABLE practice_requests_next RENAME TO practice_requests;
END $$;
