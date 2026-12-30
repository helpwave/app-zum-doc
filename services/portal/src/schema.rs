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
    offices (id) {
        id -> Text,
        position -> Int4,
        body -> Jsonb,
    }
}

diesel::table! {
    practice_requests (id) {
        id -> Text,
        position -> Int4,
        body -> Jsonb,
    }
}

diesel::table! {
    specializations (id) {
        id -> Text,
        position -> Int4,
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

diesel::table! {
    messages_metadata (group_id, sequence_number) {
        group_id -> Text,
        sequence_number -> Int8,
        epoch -> Int8,
        server_received_at -> Int8,
        received_at -> Int8,
        send_at -> Int8,
        sender_id -> Text,
        #[sql_name = "type"]
        type_ -> Text,
    }
}

diesel::table! {
    acknowledgement_messages (group_id, sequence_number) {
        group_id -> Text,
        sequence_number -> Int8,
        acknowledged_from -> Int8,
        acknowledged_until -> Int8,
        user_id -> Text,
        status -> Text,
    }
}

diesel::table! {
    text_messages (group_id, sequence_number) {
        group_id -> Text,
        sequence_number -> Int8,
        text -> Text,
    }
}

diesel::table! {
    file_messages (group_id, sequence_number) {
        group_id -> Text,
        sequence_number -> Int8,
        location -> Text,
        size -> Int8,
        name -> Text,
        mime_type -> Text,
    }
}

diesel::table! {
    image_messages (group_id, sequence_number) {
        group_id -> Text,
        sequence_number -> Int8,
        location -> Text,
        mime_type -> Text,
    }
}

diesel::table! {
    group_members (group_id, epoch, user_id) {
        group_id -> Text,
        epoch -> Int8,
        user_id -> Text,
    }
}

diesel::table! {
    member_acknowledgements (group_id, epoch, member_id) {
        group_id -> Text,
        epoch -> Int8,
        member_id -> Text,
        status -> Text,
        acknowledged_from -> Int8,
        acknowledged_until -> Int8,
    }
}

diesel::table! {
    group_acknowledgements (group_id, epoch) {
        group_id -> Text,
        epoch -> Int8,
        status -> Text,
        acknowledged_from -> Int8,
        acknowledged_until -> Int8,
    }
}

diesel::table! {
    outgoing_messages (id) {
        id -> Text,
        group_id -> Text,
        #[sql_name = "type"]
        type_ -> Text,
        payload -> Text,
        cipher -> Text,
        created_at -> Int8,
        state -> Text,
    }
}

diesel::table! {
    portal_runtime (id) {
        id -> Text,
        relay_cursor -> Int8,
    }
}

diesel::table! {
    request_messages (group_id, sequence_number) {
        group_id -> Text,
        sequence_number -> Int8,
        request_type -> Text,
        request_id -> Text,
        request_sequence_number -> Int8,
        command -> Jsonb,
    }
}

diesel::table! {
    appointment_request (id) {
        id -> Text,
        group_id -> Text,
        request_sequence_number -> Int8,
        status -> Text,
        appointment_slot_id -> Nullable<Text>,
    }
}

diesel::table! {
    appointment_request_slots (id) {
        id -> Text,
        appointment_request_id -> Text,
        start -> Timestamptz,
        duration -> Nullable<Int4>,
    }
}

diesel::table! {
    identification_codes (code) {
        code -> Text,
        patient_id -> Text,
        expires_at -> Timestamptz,
        created_at -> Timestamptz,
        used_at -> Nullable<Timestamptz>,
    }
}

diesel::allow_tables_to_appear_in_same_query!(
    request_messages,
    appointment_request,
    appointment_request_slots,
    messages_metadata,
);

