use serde_json::{json, Map, Value};

const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

pub fn directory_url() -> String {
    std::env::var("DIRECTORY_URL").unwrap_or_else(|_| "http://127.0.0.1:7402".to_string())
}

pub fn profile_from_office(raw: &Value, key_id: &str, public_key: &[u8; 32]) -> Option<Value> {
    let office = office_profile(raw)?;
    let name = text(office, "name")?;
    let specialization = specialization_ids(office)?;
    let opening_hours = opening_hours(office.get("openingHours")?)?;
    let address = office.get("address")?.clone();
    if !address_complete(&address) {
        return None;
    }
    let online_services = office.get("onlineServices")?.clone();
    if !online_services_complete(&online_services) {
        return None;
    }
    let mut profile = Map::new();
    profile.insert("name".to_string(), json!(name));
    profile.insert("specialization".to_string(), json!(specialization));
    profile.insert("openingHours".to_string(), opening_hours);
    profile.insert("address".to_string(), address);
    profile.insert("onlineServices".to_string(), online_services);
    profile.insert(
        "inbox".to_string(),
        json!({
            "keyId": key_id,
            "publicKey": public_key,
        }),
    );
    if let Some(image) = text(office, "imageUri") {
        profile.insert("imageUri".to_string(), json!(image));
    }
    if let Some(note) = text(office, "openingHoursNote") {
        profile.insert("openingHoursNote".to_string(), json!(note));
    }
    let mut contact = Map::new();
    if let Some(phone) = text(office, "phoneNumber") {
        contact.insert("phone".to_string(), json!(phone));
    }
    if let Some(email) = text(office, "email") {
        contact.insert("email".to_string(), json!(email));
    }
    if let Some(website) = text(office, "websiteUrl") {
        contact.insert("website".to_string(), json!(website));
    }
    if let Some(fax) = text(office, "faxNumber") {
        contact.insert("fax".to_string(), json!(fax));
    }
    if !contact.is_empty() {
        profile.insert("contact".to_string(), Value::Object(contact));
    }
    if office.get("temporaryNotifications").map(Value::is_object).unwrap_or(false) {
        profile.insert("temporaryNotifications".to_string(), office["temporaryNotifications"].clone());
    }
    if let Some(services) = published_services(office.get("services")) {
        profile.insert("services".to_string(), services);
    }
    if let Some(offers) = published_services(office.get("offers")) {
        profile.insert("offers".to_string(), offers);
    }
    Some(Value::Object(profile))
}

pub fn without_inbox(profile: &Value) -> Value {
    let mut profile = profile.clone();
    if let Some(object) = profile.as_object_mut() {
        object.remove("inbox");
        object.remove("id");
    }
    profile
}

pub async fn create_practice(profile: &Value) -> Result<String, String> {
    let response = client()
        .post(endpoint("/v1/practices"))
        .json(profile)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        return Err(format!("directory returned {}", response.status()));
    }
    let body: Value = response.json().await.map_err(|err| err.to_string())?;
    body["id"].as_str().map(str::to_string).ok_or_else(|| "directory id is missing".to_string())
}

pub async fn update_practice(id: &str, profile: &Value) -> Result<(), String> {
    let response = client()
        .put(endpoint(&format!("/v1/practices/{id}")))
        .json(&without_inbox(profile))
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("directory returned {}", response.status()))
    }
}

pub async fn rollover_practice(id: &str, key_id: &str, public_key: &[u8; 32]) -> Result<(), String> {
    let response = client()
        .put(endpoint(&format!("/v1/practices/{id}/rollover")))
        .json(&json!({
            "keyId": key_id,
            "publicKey": public_key,
        }))
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("directory returned {}", response.status()))
    }
}

fn office_profile(raw: &Value) -> Option<&Value> {
    for locale in ["de-DE", "en-US"] {
        if let Some(office) = raw["offices"][locale].as_array().and_then(|offices| offices.first()) {
            return Some(office);
        }
    }
    None
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    let text = value.get(key)?.as_str()?.trim();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn specialization_ids(office: &Value) -> Option<Vec<String>> {
    let ids = office.get("specializationIds")?.as_array()?;
    let ids = ids
        .iter()
        .filter_map(|id| id.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    if ids.is_empty() {
        None
    } else {
        Some(ids)
    }
}

fn opening_hours(value: &Value) -> Option<Value> {
    let source = value.as_object()?;
    let mut hours = Map::new();
    for day in WEEKDAYS {
        let mut ranges = Vec::new();
        for entry in source.get(day).and_then(Value::as_array)? {
            let text = entry.as_str()?.trim();
            if text.is_empty() {
                continue;
            }
            ranges.push(parse_range(text)?);
        }
        hours.insert(day.to_string(), Value::Array(ranges));
    }
    Some(Value::Object(hours))
}

fn parse_range(value: &str) -> Option<Value> {
    let (start, end) = value.split_once('-')?;
    Some(json!([parse_time(start)?, parse_time(end)?]))
}

fn parse_time(value: &str) -> Option<Value> {
    let (hour, minute) = value.trim().split_once(':')?;
    let hour = hour.trim().parse::<u64>().ok()?;
    let minute = minute.trim().parse::<u64>().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(json!({ "hour": hour, "minute": minute }))
}

fn address_complete(address: &Value) -> bool {
    ["country", "city", "postalCode", "street"].iter().all(|key| text(address, key).is_some())
        && address.get("streetNumber").and_then(Value::as_u64).is_some()
}

fn online_services_complete(services: &Value) -> bool {
    [
        "orderPrescriptions",
        "shipPrescriptionByMail",
        "orderReferrals",
        "receiveDocuments",
        "requestAppointments",
    ]
    .iter()
    .all(|key| services.get(*key).and_then(Value::as_bool).is_some())
}

fn published_services(value: Option<&Value>) -> Option<Value> {
    let items = value?.as_array()?;
    let services = items
        .iter()
        .filter_map(|item| {
            let name = text(item, "name")?;
            let mut service = Map::new();
            service.insert("name".to_string(), json!(name));
            if let Some(description) = text(item, "description") {
                service.insert("description".to_string(), json!(description));
            }
            if let Some(url) = text(item, "url") {
                service.insert("url".to_string(), json!(url));
            }
            Some(Value::Object(service))
        })
        .collect::<Vec<_>>();
    Some(Value::Array(services))
}

fn client() -> reqwest::Client {
    reqwest::Client::new()
}

fn endpoint(path: &str) -> String {
    format!("{}{path}", directory_url().trim_end_matches('/'))
}
