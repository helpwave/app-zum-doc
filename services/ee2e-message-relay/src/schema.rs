diesel::table! {
    relay_groups (group_id) {
        group_id -> Bytea,
        epoch -> Int8,
        owner -> Bytea,
    }
}

diesel::table! {
    relay_members (group_id, member) {
        group_id -> Bytea,
        member -> Bytea,
    }
}

diesel::table! {
    relay_welcomes (device, group_id) {
        device -> Bytea,
        group_id -> Bytea,
        epoch -> Int8,
        welcome -> Bytea,
    }
}

diesel::table! {
    relay_messages (id) {
        id -> Int8,
        group_id -> Bytea,
        epoch -> Int8,
        sender -> Bytea,
        message_cipher -> Bytea,
        server_receive_date -> Timestamptz,
        sequence_number -> Int8,
    }
}
