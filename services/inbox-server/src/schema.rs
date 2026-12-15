diesel::table! {
    inbox_counters (inbox) {
        inbox -> Text,
        last_id -> Int8,
    }
}

diesel::table! {
    inbox_messages (inbox, id) {
        inbox -> Text,
        id -> Int8,
        message_cipher -> Bytea,
        server_receive_date -> Timestamptz,
        read_date -> Nullable<Timestamptz>,
    }
}
