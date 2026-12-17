diesel::table! {
    practices (id) {
        id -> Text,
        name -> Text,
        profile -> Jsonb,
    }
}
