CREATE TABLE offices_prev (
    locale TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

INSERT INTO offices_prev (locale, body)
SELECT 'de-DE', COALESCE(jsonb_agg(body ORDER BY position), '[]'::jsonb)
FROM offices;

INSERT INTO offices_prev (locale, body)
SELECT 'en-US', COALESCE(jsonb_agg(body ORDER BY position), '[]'::jsonb)
FROM offices;

DROP TABLE offices;
ALTER TABLE offices_prev RENAME TO offices;

CREATE TABLE specializations_prev (
    locale TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

INSERT INTO specializations_prev (locale, body)
SELECT 'de-DE', COALESCE(jsonb_agg(body ORDER BY position), '[]'::jsonb)
FROM specializations;

INSERT INTO specializations_prev (locale, body)
SELECT 'en-US', COALESCE(jsonb_agg(body ORDER BY position), '[]'::jsonb)
FROM specializations;

DROP TABLE specializations;
ALTER TABLE specializations_prev RENAME TO specializations;

CREATE TABLE practice_requests_prev (
    locale TEXT PRIMARY KEY,
    body JSONB NOT NULL
);

INSERT INTO practice_requests_prev (locale, body)
SELECT 'de-DE', COALESCE(jsonb_agg(body ORDER BY position), '[]'::jsonb)
FROM practice_requests;

INSERT INTO practice_requests_prev (locale, body)
SELECT 'en-US', COALESCE(jsonb_agg(body ORDER BY position), '[]'::jsonb)
FROM practice_requests;

DROP TABLE practice_requests;
ALTER TABLE practice_requests_prev RENAME TO practice_requests;
