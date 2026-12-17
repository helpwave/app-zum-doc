diesel::table! {
    portal_settings (id) {
        id -> Text,
        default_office_id -> Text,
        has_doctors_office -> Bool,
        public_key -> Nullable<Jsonb>,
        directory_practice_id -> Nullable<Text>,
    }
}

diesel::table! {
    patients (id) {
        id -> Text,
        position -> Int4,
        body -> Jsonb,
    }
}

diesel::table! {
    conversations (id) {
        id -> Text,
        position -> Int4,
        body -> Jsonb,
    }
}

diesel::table! {
    conversation_messages (conversation_id) {
        conversation_id -> Text,
        body -> Jsonb,
    }
}

diesel::table! {
    offices (locale) {
        locale -> Text,
        body -> Jsonb,
    }
}

diesel::table! {
    practice_requests (locale) {
        locale -> Text,
        body -> Jsonb,
    }
}

diesel::table! {
    specializations (locale) {
        locale -> Text,
        body -> Jsonb,
    }
}

diesel::table! {
    roster_entries (id) {
        id -> Text,
        position -> Int4,
        body -> Jsonb,
    }
}

diesel::table! {
    key_store_index (key_id) {
        key_id -> Text,
        public_key -> Bytea,
        store_name -> Text,
        current -> Bool,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    insurers (id) {
        id -> Text,
        body -> Jsonb,
    }
}
