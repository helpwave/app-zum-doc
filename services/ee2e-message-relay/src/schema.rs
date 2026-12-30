diesel::table! {
    users (id) {
        id -> Bytea,
        public_key -> Bytea,
        role -> Text,
    }
}

diesel::table! {
    grants (id) {
        id -> Bytea,
        expires_at -> Timestamptz,
        used_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    devices (id) {
        id -> Bytea,
        user_id -> Bytea,
        public_key -> Bytea,
    }
}

diesel::table! {
    groups (group_id) {
        group_id -> Bytea,
        epoch -> Int8,
        owner -> Bytea,
    }
}

diesel::table! {
    members (group_id, member) {
        group_id -> Bytea,
        member -> Bytea,
    }
}

diesel::table! {
    welcomes (device, group_id) {
        device -> Bytea,
        group_id -> Bytea,
        epoch -> Int8,
        welcome -> Bytea,
    }
}

diesel::table! {
    messages (id) {
        id -> Int8,
        group_id -> Bytea,
        epoch -> Int8,
        sender -> Bytea,
        message_cipher -> Bytea,
        server_receive_date -> Timestamptz,
        sequence_number -> Int8,
    }
}

diesel::joinable!(devices -> users (user_id));
diesel::allow_tables_to_appear_in_same_query!(users, devices, grants, groups, members, welcomes, messages);
