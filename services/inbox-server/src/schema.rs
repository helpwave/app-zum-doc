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
        message -> Jsonb,
        server_receive_date -> Timestamptz,
    }
}
