diesel::table! {
    practices (practice) {
        practice -> Text,
        name -> Text,
        address -> Text,
        inbox_pk -> Text,
    }
}
