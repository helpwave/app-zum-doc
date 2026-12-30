CREATE TABLE identification_codes (
    code TEXT PRIMARY KEY,
    patient_id TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ
);

CREATE INDEX identification_codes_patient_idx
    ON identification_codes (patient_id);
