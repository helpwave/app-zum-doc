use chrono::{Duration, Utc};
use rand::RngCore;
use serde_json::{json, Value};

use crate::inbox_crypto::PairIdentification;

const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 8;

pub fn duration_seconds(value: &str) -> Option<i64> {
    match value {
        "15min" => Some(15 * 60),
        "6h" => Some(6 * 60 * 60),
        "1day" => Some(24 * 60 * 60),
        _ => None,
    }
}

pub fn random_code() -> String {
    let mut bytes = [0u8; CODE_LENGTH];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes
        .iter()
        .map(|byte| CODE_ALPHABET[(*byte as usize) % CODE_ALPHABET.len()] as char)
        .collect()
}

pub fn patient_identification(patient: &Value) -> Value {
    json!({
        "personalInformation": {
            "firstName": patient["firstName"].as_str().unwrap_or(""),
            "lastName": patient["lastName"].as_str().unwrap_or(""),
            "birthDate": patient["dateOfBirth"].clone(),
        }
    })
}

pub fn with_patient_identification(patient: &Value) -> Value {
    let mut next = patient.clone();
    next["identification"] = patient_identification(patient);
    next
}

pub fn identification_json(identification: &PairIdentification) -> Value {
    let mut body = json!({});
    if identification.has_personal_information() {
        body["personalInformation"] = json!({
            "firstName": identification.first_name.clone().unwrap_or_default(),
            "lastName": identification.last_name.clone().unwrap_or_default(),
            "birthDate": tagged_birth_date(identification.birth_date.as_deref().unwrap_or("")),
        });
    }
    if identification.has_patient_code() {
        body["patientCode"] = json!(identification.patient_code.clone().unwrap_or_default().trim());
    }
    body
}

pub fn display_fields(identification: &PairIdentification) -> (String, String, Value) {
    if identification.has_personal_information() {
        (
            identification.first_name.clone().unwrap_or_default().trim().to_string(),
            identification.last_name.clone().unwrap_or_default().trim().to_string(),
            tagged_birth_date(identification.birth_date.as_deref().unwrap_or("")),
        )
    } else {
        (
            "Unknown".to_string(),
            "patient".to_string(),
            json!({ "$date": "1990-01-01T00:00:00.000Z" }),
        )
    }
}

pub fn unknown_patient(identification: &Value) -> Value {
    let personal = &identification["personalInformation"];
    let first_name = personal["firstName"].as_str().unwrap_or("").trim();
    let last_name = personal["lastName"].as_str().unwrap_or("").trim();
    let birth = if personal["birthDate"].is_null() {
        json!({ "$date": "1990-01-01T00:00:00.000Z" })
    } else {
        personal["birthDate"].clone()
    };
    if first_name.is_empty() && last_name.is_empty() {
        json!({
            "id": "",
            "firstName": "Unknown",
            "lastName": "patient",
            "dateOfBirth": birth,
        })
    } else {
        json!({
            "id": "",
            "firstName": first_name,
            "lastName": last_name,
            "dateOfBirth": birth,
        })
    }
}

pub fn expires_at(seconds: i64) -> chrono::DateTime<Utc> {
    Utc::now() + Duration::seconds(seconds)
}

fn tagged_birth_date(value: &str) -> Value {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return json!({ "$date": "1990-01-01T00:00:00.000Z" });
    }
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return json!({ "$date": parsed.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true) });
    }
    if trimmed.len() >= 10 {
        return json!({ "$date": format!("{}T00:00:00.000Z", &trimmed[..10]) });
    }
    json!({ "$date": trimmed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbox_crypto::PairIdentification;

    #[test]
    fn duration_values_match_the_dashboard_choices() {
        assert_eq!(duration_seconds("15min"), Some(15 * 60));
        assert_eq!(duration_seconds("6h"), Some(6 * 60 * 60));
        assert_eq!(duration_seconds("1day"), Some(24 * 60 * 60));
        assert_eq!(duration_seconds("2h"), None);
    }

    #[test]
    fn identification_requires_personal_information_or_a_code() {
        let empty = PairIdentification::default();
        assert!(!empty.is_valid());
        let coded = PairIdentification {
            patient_code: Some("AB12CD34".to_string()),
            ..PairIdentification::default()
        };
        assert!(coded.is_valid());
        let named = PairIdentification {
            first_name: Some("Ada".to_string()),
            last_name: Some("Berger".to_string()),
            birth_date: Some("1984-03-12T00:00:00.000Z".to_string()),
            patient_code: None,
        };
        assert!(named.is_valid());
    }
}
