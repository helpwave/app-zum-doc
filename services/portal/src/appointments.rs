use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone, Utc};
use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use serde_json::{json, Value};

use crate::schema::{appointment_request, appointment_request_slots, messages_metadata, request_messages};

const CONNECT_WAIT: Duration = Duration::from_secs(60);
const SLOT_MS: i64 = 30 * 60 * 1000;
const RESPONSE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const OFFER_MS: i64 = 48 * 60 * 60 * 1000;
const CLOSE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

type DbPool = Pool<ConnectionManager<PgConnection>>;

#[derive(Clone)]
pub struct AppointmentStore {
    pool: DbPool,
}

#[derive(Clone, Debug)]
pub struct RequestMessageRow {
    pub group_id: String,
    pub sequence_number: i64,
    pub request_type: String,
    pub request_id: String,
    pub request_sequence_number: i64,
    pub command: Value,
    pub received_at: i64,
    pub sender_id: String,
}

#[derive(Clone, Debug)]
pub struct AppointmentSlot {
    pub id: String,
    pub start: i64,
    pub duration: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct AppointmentCase {
    pub id: String,
    pub group_id: String,
    pub request_sequence_number: i64,
    pub status: Option<String>,
    pub appointment_slot_id: Option<String>,
    pub slots: Vec<AppointmentSlot>,
    pub offer_expires_at: Option<i64>,
    pub last_event_at: i64,
    pub elapsed_at: Option<i64>,
}

#[derive(Clone, Copy)]
pub enum Actor {
    Patient,
    Practice,
    Timer,
}

pub struct ApplyOk {
    pub next: AppointmentCase,
}

#[derive(Queryable, Selectable, Insertable, AsChangeset)]
#[diesel(table_name = request_messages, check_for_backend(diesel::pg::Pg))]
struct RequestMessageDb {
    group_id: String,
    sequence_number: i64,
    request_type: String,
    request_id: String,
    request_sequence_number: i64,
    command: Value,
}

#[derive(Queryable, Selectable, Insertable, AsChangeset)]
#[diesel(table_name = appointment_request, check_for_backend(diesel::pg::Pg))]
struct AppointmentDb {
    id: String,
    group_id: String,
    request_sequence_number: i64,
    status: String,
    appointment_slot_id: Option<String>,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = appointment_request_slots, check_for_backend(diesel::pg::Pg))]
struct SlotDb {
    id: String,
    appointment_request_id: String,
    start: DateTime<Utc>,
    duration: Option<i32>,
}

impl AppointmentStore {
    pub fn connect(database_url: &str) -> Result<Self, String> {
        let manager = ConnectionManager::<PgConnection>::new(database_url);
        let pool = Pool::builder()
            .max_size(8)
            .connection_timeout(Duration::from_secs(5))
            .build(manager)
            .map_err(db_err)?;
        wait_for_connection(&pool)?;
        Ok(Self { pool })
    }

    pub fn save_request_message(&self, row: &RequestMessageRow) -> Result<(), String> {
        let mut connection = self.connection()?;
        diesel::insert_into(request_messages::table)
            .values(RequestMessageDb {
                group_id: row.group_id.clone(),
                sequence_number: row.sequence_number,
                request_type: row.request_type.clone(),
                request_id: row.request_id.clone(),
                request_sequence_number: row.request_sequence_number,
                command: row.command.clone(),
            })
            .on_conflict((request_messages::group_id, request_messages::sequence_number))
            .do_nothing()
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn request_messages_for(&self, request_id: &str) -> Result<Vec<RequestMessageRow>, String> {
        let mut connection = self.connection()?;
        let rows = request_messages::table
            .filter(request_messages::request_id.eq(request_id))
            .order(request_messages::request_sequence_number.asc())
            .select(RequestMessageDb::as_select())
            .load::<RequestMessageDb>(&mut connection)
            .map_err(db_err)?;
        drop(connection);
        let mut mapped = Vec::new();
        for row in rows {
            mapped.push(self.with_metadata(request_from(row))?);
        }
        Ok(mapped)
    }

    pub fn pending_patient_requests(&self, portal_id: &str) -> Result<Vec<RequestMessageRow>, String> {
        let mut connection = self.connection()?;
        let rows = request_messages::table
            .order((request_messages::group_id.asc(), request_messages::sequence_number.asc()))
            .select(RequestMessageDb::as_select())
            .load::<RequestMessageDb>(&mut connection)
            .map_err(db_err)?;
        drop(connection);
        let mut pending = Vec::new();
        for row in rows {
            let mapped = self.with_metadata(request_from(row))?;
            if mapped.sender_id == portal_id || mapped.sender_id.is_empty() {
                continue;
            }
            if mapped.command.get("handled").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            pending.push(mapped);
        }
        pending.sort_by(|left, right| {
            left.received_at
                .cmp(&right.received_at)
                .then(left.sequence_number.cmp(&right.sequence_number))
        });
        Ok(pending)
    }

    pub fn mark_handled(&self, group_id: &str, sequence_number: i64) -> Result<(), String> {
        let mut connection = self.connection()?;
        let row = request_messages::table
            .find((group_id, sequence_number))
            .select(RequestMessageDb::as_select())
            .first::<RequestMessageDb>(&mut connection)
            .optional()
            .map_err(db_err)?;
        let Some(mut row) = row else {
            return Ok(());
        };
        if let Some(object) = row.command.as_object_mut() {
            object.insert("handled".to_string(), json!(true));
        }
        diesel::update(request_messages::table.find((group_id, sequence_number)))
            .set(request_messages::command.eq(row.command))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    fn with_metadata(&self, mut row: RequestMessageRow) -> Result<RequestMessageRow, String> {
        let mut connection = self.connection()?;
        let metadata = messages_metadata::table
            .find((row.group_id.clone(), row.sequence_number))
            .select((messages_metadata::received_at, messages_metadata::sender_id))
            .first::<(i64, String)>(&mut connection)
            .optional()
            .map_err(db_err)?;
        if let Some((received_at, sender_id)) = metadata {
            row.received_at = received_at;
            row.sender_id = sender_id;
        }
        Ok(row)
    }

    pub fn load_case(&self, request_id: &str) -> Result<Option<AppointmentCase>, String> {
        let mut connection = self.connection()?;
        let row = appointment_request::table
            .find(request_id)
            .select(AppointmentDb::as_select())
            .first::<AppointmentDb>(&mut connection)
            .optional()
            .map_err(db_err)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let slots = appointment_request_slots::table
            .filter(appointment_request_slots::appointment_request_id.eq(request_id))
            .select(SlotDb::as_select())
            .load::<SlotDb>(&mut connection)
            .map_err(db_err)?;
        let events = self.request_messages_for(request_id)?;
        let mut case = case_from(row, slots, &events);
        if case.last_event_at == 0 {
            case.last_event_at = Utc::now().timestamp_millis();
        }
        Ok(Some(case))
    }

    pub fn list_cases(&self) -> Result<Vec<AppointmentCase>, String> {
        let mut connection = self.connection()?;
        let rows = appointment_request::table
            .select(AppointmentDb::as_select())
            .load::<AppointmentDb>(&mut connection)
            .map_err(db_err)?;
        drop(connection);
        let mut cases = Vec::new();
        for row in rows {
            if let Some(case) = self.load_case(&row.id)? {
                cases.push(case);
            }
        }
        Ok(cases)
    }

    pub fn save_case(&self, case: &AppointmentCase) -> Result<(), String> {
        let status = case.status.clone().unwrap_or_else(|| "requested".to_string());
        let mut connection = self.connection()?;
        connection
            .transaction::<(), diesel::result::Error, _>(|connection| {
                diesel::insert_into(appointment_request::table)
                    .values(AppointmentDb {
                        id: case.id.clone(),
                        group_id: case.group_id.clone(),
                        request_sequence_number: case.request_sequence_number,
                        status: status.clone(),
                        appointment_slot_id: case.appointment_slot_id.clone(),
                    })
                    .on_conflict(appointment_request::id)
                    .do_update()
                    .set((
                        appointment_request::group_id.eq(case.group_id.clone()),
                        appointment_request::request_sequence_number.eq(case.request_sequence_number),
                        appointment_request::status.eq(status),
                        appointment_request::appointment_slot_id.eq(case.appointment_slot_id.clone()),
                    ))
                    .execute(connection)?;
                diesel::delete(
                    appointment_request_slots::table
                        .filter(appointment_request_slots::appointment_request_id.eq(case.id.clone())),
                )
                .execute(connection)?;
                for slot in &case.slots {
                    diesel::insert_into(appointment_request_slots::table)
                        .values(SlotDb {
                            id: slot.id.clone(),
                            appointment_request_id: case.id.clone(),
                            start: millis_time(slot.start),
                            duration: slot.duration,
                        })
                        .execute(connection)?;
                }
                Ok(())
            })
            .map_err(db_err)
    }

    pub fn slot_free(&self, start: i64, duration: Option<i32>, ignore_request_id: &str) -> Result<bool, String> {
        let end = start + i64::from(duration.unwrap_or(SLOT_MS as i32));
        for case in self.list_cases()? {
            if case.id == ignore_request_id {
                continue;
            }
            if case.status.as_deref() != Some("confirmed") && case.status.as_deref() != Some("elapsed") {
                continue;
            }
            let Some(slot_id) = case.appointment_slot_id.as_deref() else {
                continue;
            };
            let Some(slot) = case.slots.iter().find(|item| item.id == slot_id) else {
                continue;
            };
            let slot_end = slot.start + i64::from(slot.duration.unwrap_or(SLOT_MS as i32));
            if start < slot_end && slot.start < end {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn connection(&self) -> Result<PooledConnection<ConnectionManager<PgConnection>>, String> {
        self.pool.get().map_err(db_err)
    }
}

pub fn empty_case(id: &str, group_id: &str) -> AppointmentCase {
    AppointmentCase {
        id: id.to_string(),
        group_id: group_id.to_string(),
        request_sequence_number: 0,
        status: None,
        appointment_slot_id: None,
        slots: Vec::new(),
        offer_expires_at: None,
        last_event_at: 0,
        elapsed_at: None,
    }
}

pub fn can_send_sequence(current: Option<&AppointmentCase>, sequence: i64, command: &Value) -> bool {
    let kind = command_type(command);
    let Some(current) = current else {
        return sequence == 0 && matches!(kind, "appt.request" | "appt.offer" | "appt.confirm");
    };
    if sequence == current.request_sequence_number {
        return true;
    }
    kind == "appt.cancel" && is_open(current.status.as_deref().unwrap_or("closed"))
}

pub fn apply_command(
    current: &AppointmentCase,
    command: &Value,
    actor: Actor,
    now: i64,
    slot_free: &dyn Fn(i64, Option<i32>) -> bool,
) -> Result<ApplyOk, String> {
    let kind = command_type(command);
    if kind == "appt.conflict" {
        return Err(command.get("reason").and_then(Value::as_str).unwrap_or("conflict").to_string());
    }
    if current.status.as_deref().is_some_and(|status| !is_open(status)) && kind != "appt.remind" {
        return Err("case is closed".to_string());
    }
    match kind {
        "appt.request" => apply_request(current, command, actor, now, slot_free),
        "appt.offer" => apply_offer(current, command, actor, now),
        "appt.accept" => apply_accept(current, command, actor, now, slot_free),
        "appt.reject" => apply_reject(current, command, actor, now),
        "appt.confirm" => apply_confirm(current, command, actor, now, slot_free),
        "appt.decline" => apply_decline(current, command, actor, now),
        "appt.reschedule" => apply_reschedule(current, command, actor, now),
        "appt.cancel" => apply_cancel(current, command, actor, now),
        "appt.remind" => apply_remind(current, command, actor, now),
        "appt.elapse" => apply_elapse(current, actor, now),
        "appt.complete" => apply_complete(current, actor, now),
        "appt.no_show" => apply_no_show(current, actor, now),
        "appt.close" => apply_close(current, actor, now),
        "appt.expire" => apply_expire(current, actor, now),
        _ => Err("unknown appointment command".to_string()),
    }
}

pub fn due_timer(current: &AppointmentCase, now: i64) -> Option<Value> {
    let status = current.status.as_deref()?;
    if !is_open(status) {
        return None;
    }
    if let Some(slot) = confirmed_slot(current) {
        if matches!(status, "confirmed" | "reschedule_requested") && now >= slot_end(slot) {
            return Some(json!({ "t": "appt.elapse" }));
        }
        if status == "offered" && now >= slot_end(slot) {
            return Some(json!({ "t": "appt.elapse" }));
        }
    }
    if status == "elapsed" {
        let elapsed_at = current.elapsed_at.unwrap_or(current.last_event_at);
        if now >= elapsed_at + CLOSE_MS {
            return Some(json!({ "t": "appt.close" }));
        }
        return None;
    }
    if matches!(status, "requested" | "reschedule_requested") && now >= current.last_event_at + RESPONSE_MS {
        return Some(json!({ "t": "appt.expire" }));
    }
    if status == "offered" {
        let expires_at = current.offer_expires_at.unwrap_or(current.last_event_at + OFFER_MS);
        if now >= expires_at {
            return Some(json!({ "t": "appt.expire" }));
        }
    }
    None
}

pub fn command_type(command: &Value) -> &str {
    command.get("t").and_then(Value::as_str).unwrap_or("")
}

pub fn is_open(status: &str) -> bool {
    !matches!(status, "declined" | "cancelled" | "completed" | "no_show" | "expired" | "closed")
}

fn apply_request(
    current: &AppointmentCase,
    command: &Value,
    actor: Actor,
    now: i64,
    slot_free: &dyn Fn(i64, Option<i32>) -> bool,
) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Patient) || current.status.is_some() {
        return Err("request is not allowed".to_string());
    }
    if let Some(pick) = command.get("pick") {
        let slot = slot_from_range(
            pick.get("token").and_then(Value::as_str).unwrap_or("pick"),
            pick.get("from").and_then(Value::as_str).unwrap_or(""),
            pick.get("to").and_then(Value::as_str).unwrap_or(""),
        )
        .ok_or_else(|| "picked slot is not available".to_string())?;
        if !slot_free(slot.start, slot.duration) {
            return Err("picked slot is not available".to_string());
        }
        return Ok(accept(current, "requested", vec![slot], None, now, None));
    }
    Ok(accept(current, "requested", slots_from_windows(command.get("windows")), None, now, None))
}

fn apply_offer(current: &AppointmentCase, command: &Value, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Practice) {
        return Err("offer is not allowed".to_string());
    }
    let allowed = current.status.is_none()
        || matches!(
            current.status.as_deref(),
            Some("requested" | "offered" | "reschedule_requested" | "confirmed")
        );
    if !allowed {
        return Err("offer is not allowed".to_string());
    }
    let slots = command
        .get("slots")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|slot| {
            slot_from_range(
                slot.get("id").and_then(Value::as_str).unwrap_or(""),
                slot.get("from").and_then(Value::as_str).unwrap_or(""),
                slot.get("to").and_then(Value::as_str).unwrap_or(""),
            )
        })
        .collect::<Vec<_>>();
    if slots.is_empty() {
        return Err("offer needs a slot".to_string());
    }
    let keep = if command.get("replaces").and_then(Value::as_bool) == Some(true) {
        None
    } else {
        current.appointment_slot_id.clone()
    };
    let expires = command
        .get("exp")
        .and_then(Value::as_i64)
        .map(|exp| if exp < 1_000_000_000_000 { exp * 1000 } else { exp })
        .unwrap_or(now + OFFER_MS);
    Ok(accept(current, "offered", slots, keep, now, Some(expires)))
}

fn apply_accept(
    current: &AppointmentCase,
    command: &Value,
    actor: Actor,
    now: i64,
    slot_free: &dyn Fn(i64, Option<i32>) -> bool,
) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Patient) || current.status.as_deref() != Some("offered") {
        return Err("accept is not allowed".to_string());
    }
    let slot_id = command.get("slot").and_then(Value::as_str).unwrap_or("");
    let slot = current
        .slots
        .iter()
        .find(|item| item.id == slot_id)
        .ok_or_else(|| "slot is not in the offer".to_string())?;
    if current.offer_expires_at.is_some_and(|expires| now >= expires) {
        return Err("offer has expired".to_string());
    }
    if !slot_free(slot.start, slot.duration) {
        return Err("slot is not free".to_string());
    }
    Ok(accept(
        current,
        "confirmed",
        current.slots.clone(),
        Some(slot.id.clone()),
        now,
        None,
    ))
}

fn apply_reject(current: &AppointmentCase, command: &Value, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Patient) || current.status.as_deref() != Some("offered") {
        return Err("reject is not allowed".to_string());
    }
    if confirmed_slot(current).is_some() {
        return Ok(accept(
            current,
            "confirmed",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    let windows = if command.get("windows").is_some() {
        slots_from_windows(command.get("windows"))
    } else {
        current.slots.clone()
    };
    Ok(accept(current, "requested", windows, None, now, None))
}

fn apply_confirm(
    current: &AppointmentCase,
    command: &Value,
    actor: Actor,
    now: i64,
    slot_free: &dyn Fn(i64, Option<i32>) -> bool,
) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Practice) {
        return Err("confirm is not allowed".to_string());
    }
    let allowed = current.status.is_none()
        || matches!(
            current.status.as_deref(),
            Some("requested" | "offered" | "reschedule_requested" | "confirmed")
        );
    if !allowed {
        return Err("confirm is not allowed".to_string());
    }
    let slot_value = command.get("slot").cloned().unwrap_or(Value::Null);
    let slot = slot_from_range(
        slot_value.get("id").and_then(Value::as_str).unwrap_or("confirm"),
        slot_value.get("from").and_then(Value::as_str).unwrap_or(""),
        slot_value.get("to").and_then(Value::as_str).unwrap_or(""),
    )
    .ok_or_else(|| "slot is not available".to_string())?;
    if !slot_free(slot.start, slot.duration) {
        return Err("slot is not available".to_string());
    }
    let slot_id = slot.id.clone();
    Ok(accept(current, "confirmed", vec![slot], Some(slot_id), now, None))
}

fn apply_decline(current: &AppointmentCase, _command: &Value, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Practice) {
        return Err("decline is not allowed".to_string());
    }
    if current.status.as_deref() == Some("requested") {
        return Ok(accept(
            current,
            "declined",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    if current.status.as_deref() == Some("reschedule_requested") {
        return Ok(accept(
            current,
            "confirmed",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    Err("decline is not allowed".to_string())
}

fn apply_reschedule(current: &AppointmentCase, command: &Value, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Patient) || current.status.as_deref() != Some("confirmed") {
        return Err("reschedule is not allowed".to_string());
    }
    let windows = if command.get("windows").is_some() {
        slots_from_windows(command.get("windows"))
    } else {
        current.slots.clone()
    };
    Ok(accept(
        current,
        "reschedule_requested",
        windows,
        current.appointment_slot_id.clone(),
        now,
        None,
    ))
}

fn apply_cancel(current: &AppointmentCase, _command: &Value, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Patient | Actor::Practice) {
        return Err("cancel is not allowed".to_string());
    }
    if !matches!(
        current.status.as_deref(),
        Some("requested" | "offered" | "confirmed" | "reschedule_requested")
    ) {
        return Err("cancel is not allowed".to_string());
    }
    Ok(accept(
        current,
        "cancelled",
        current.slots.clone(),
        current.appointment_slot_id.clone(),
        now,
        None,
    ))
}

fn apply_remind(current: &AppointmentCase, _command: &Value, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Practice) || current.status.as_deref() != Some("confirmed") {
        return Err("remind is not allowed".to_string());
    }
    Ok(accept(
        current,
        "confirmed",
        current.slots.clone(),
        current.appointment_slot_id.clone(),
        now,
        None,
    ))
}

fn apply_elapse(current: &AppointmentCase, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Timer) {
        return Err("elapse is not allowed".to_string());
    }
    let slot = confirmed_slot(current).ok_or_else(|| "slot has not ended".to_string())?;
    let allowed = matches!(current.status.as_deref(), Some("confirmed" | "reschedule_requested"))
        || (current.status.as_deref() == Some("offered") && confirmed_slot(current).is_some());
    if !allowed || now < slot_end(slot) {
        return Err("slot has not ended".to_string());
    }
    let mut next = accept(
        current,
        "elapsed",
        current.slots.clone(),
        current.appointment_slot_id.clone(),
        now,
        None,
    );
    next.next.elapsed_at = Some(now);
    Ok(next)
}

fn apply_complete(current: &AppointmentCase, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Practice) {
        return Err("complete is not allowed".to_string());
    }
    if current.status.as_deref() == Some("elapsed") {
        return Ok(accept(
            current,
            "completed",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    let slot = confirmed_slot(current).ok_or_else(|| "slot has not started".to_string())?;
    if current.status.as_deref() != Some("confirmed") || now < slot.start {
        return Err("slot has not started".to_string());
    }
    Ok(accept(
        current,
        "completed",
        current.slots.clone(),
        current.appointment_slot_id.clone(),
        now,
        None,
    ))
}

fn apply_no_show(current: &AppointmentCase, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Practice) {
        return Err("no show is not allowed".to_string());
    }
    if current.status.as_deref() == Some("elapsed") {
        return Ok(accept(
            current,
            "no_show",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    let slot = confirmed_slot(current).ok_or_else(|| "slot has not started".to_string())?;
    if current.status.as_deref() != Some("confirmed") || now < slot.start {
        return Err("slot has not started".to_string());
    }
    Ok(accept(
        current,
        "no_show",
        current.slots.clone(),
        current.appointment_slot_id.clone(),
        now,
        None,
    ))
}

fn apply_close(current: &AppointmentCase, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Timer) || current.status.as_deref() != Some("elapsed") {
        return Err("close is not allowed".to_string());
    }
    let elapsed_at = current.elapsed_at.unwrap_or(current.last_event_at);
    if now < elapsed_at + CLOSE_MS {
        return Err("deadline has not passed".to_string());
    }
    Ok(accept(
        current,
        "closed",
        current.slots.clone(),
        current.appointment_slot_id.clone(),
        now,
        None,
    ))
}

fn apply_expire(current: &AppointmentCase, actor: Actor, now: i64) -> Result<ApplyOk, String> {
    if !matches!(actor, Actor::Timer) {
        return Err("expire is not allowed".to_string());
    }
    if current.status.as_deref() == Some("offered") && confirmed_slot(current).is_some() {
        let expires_at = current.offer_expires_at.unwrap_or(current.last_event_at + OFFER_MS);
        if now < expires_at {
            return Err("deadline has not passed".to_string());
        }
        return Ok(accept(
            current,
            "confirmed",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    if matches!(current.status.as_deref(), Some("requested" | "reschedule_requested")) {
        if now < current.last_event_at + RESPONSE_MS {
            return Err("deadline has not passed".to_string());
        }
        return Ok(accept(
            current,
            "expired",
            current.slots.clone(),
            current.appointment_slot_id.clone(),
            now,
            None,
        ));
    }
    if current.status.as_deref() == Some("offered") && confirmed_slot(current).is_none() {
        let expires_at = current.offer_expires_at.unwrap_or(current.last_event_at + OFFER_MS);
        if now < expires_at {
            return Err("deadline has not passed".to_string());
        }
        return Ok(accept(current, "expired", current.slots.clone(), None, now, None));
    }
    Err("expire is not allowed".to_string())
}

fn accept(
    current: &AppointmentCase,
    status: &str,
    slots: Vec<AppointmentSlot>,
    appointment_slot_id: Option<String>,
    now: i64,
    offer_expires_at: Option<i64>,
) -> ApplyOk {
    ApplyOk {
        next: AppointmentCase {
            id: current.id.clone(),
            group_id: current.group_id.clone(),
            request_sequence_number: current.request_sequence_number + 1,
            status: Some(status.to_string()),
            appointment_slot_id,
            slots,
            offer_expires_at: if status == "offered" { offer_expires_at } else { None },
            last_event_at: if now == 0 { current.last_event_at } else { now },
            elapsed_at: current.elapsed_at,
        },
    }
}

fn confirmed_slot(current: &AppointmentCase) -> Option<&AppointmentSlot> {
    let slot_id = current.appointment_slot_id.as_deref()?;
    current.slots.iter().find(|slot| slot.id == slot_id)
}

fn slot_end(slot: &AppointmentSlot) -> i64 {
    slot.start + i64::from(slot.duration.unwrap_or(SLOT_MS as i32))
}

fn slots_from_windows(windows: Option<&Value>) -> Vec<AppointmentSlot> {
    windows
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .filter_map(|(index, window)| {
            slot_from_range(
                &format!("window-{}", index + 1),
                window.get("from").and_then(Value::as_str).unwrap_or(""),
                window.get("to").and_then(Value::as_str).unwrap_or(""),
            )
        })
        .collect()
}

fn slot_from_range(id: &str, from: &str, to: &str) -> Option<AppointmentSlot> {
    let start = parse_instant(from)?;
    let end = parse_instant(to)?;
    if id.is_empty() || end < start {
        return None;
    }
    let duration = if end == start { SLOT_MS as i32 } else { (end - start) as i32 };
    Some(AppointmentSlot {
        id: id.to_string(),
        start,
        duration: Some(duration),
    })
}

fn parse_instant(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|time| time.timestamp_millis())
        .or_else(|| parse_naive_instant(value))
        .or_else(|| parse_naive_instant(&pad_naive_instant(value)))
}

fn parse_naive_instant(value: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S")
        .ok()
        .map(|time| Utc.from_utc_datetime(&time).timestamp_millis())
}

fn pad_naive_instant(value: &str) -> String {
    let Some((date, time)) = value.split_once('T') else {
        return value.to_string();
    };
    let mut parts = time.split(':');
    let hours = parts.next().unwrap_or("0");
    let minutes = parts.next().unwrap_or("00");
    let seconds = parts.next().unwrap_or("00");
    format!("{date}T{hours:0>2}:{minutes}:{seconds}")
}

fn case_from(row: AppointmentDb, slots: Vec<SlotDb>, events: &[RequestMessageRow]) -> AppointmentCase {
    let last = events.iter().rev().find(|event| command_type(&event.command) != "appt.conflict");
    let offer_expires_at = events.iter().rev().find_map(|event| {
        if command_type(&event.command) != "appt.offer" {
            return None;
        }
        Some(
            event
                .command
                .get("exp")
                .and_then(Value::as_i64)
                .map(|exp| if exp < 1_000_000_000_000 { exp * 1000 } else { exp })
                .unwrap_or(event.received_at + OFFER_MS),
        )
    });
    let elapsed_at = events.iter().rev().find_map(|event| {
        if command_type(&event.command) == "appt.elapse" {
            Some(event.received_at)
        } else {
            None
        }
    });
    AppointmentCase {
        id: row.id,
        group_id: row.group_id,
        request_sequence_number: row.request_sequence_number,
        status: Some(row.status),
        appointment_slot_id: row.appointment_slot_id,
        slots: slots
            .into_iter()
            .map(|slot| AppointmentSlot {
                id: slot.id,
                start: slot.start.timestamp_millis(),
                duration: slot.duration,
            })
            .collect(),
        offer_expires_at,
        last_event_at: last.map(|event| event.received_at).unwrap_or(0),
        elapsed_at,
    }
}

fn request_from(row: RequestMessageDb) -> RequestMessageRow {
    RequestMessageRow {
        group_id: row.group_id,
        sequence_number: row.sequence_number,
        request_type: row.request_type,
        request_id: row.request_id,
        request_sequence_number: row.request_sequence_number,
        command: row.command,
        received_at: 0,
        sender_id: String::new(),
    }
}

pub fn visible_command(command: &Value) -> Value {
    let mut next = command.clone();
    if let Some(object) = next.as_object_mut() {
        object.remove("handled");
    }
    next
}

fn millis_time(millis: i64) -> DateTime<Utc> {
    Utc.timestamp_millis_opt(millis).single().unwrap_or_else(Utc::now)
}

fn wait_for_connection(pool: &DbPool) -> Result<(), String> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match pool.get() {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn db_err(error: impl std::fmt::Display) -> String {
    eprintln!("portal appointments: {error}");
    "portal is unavailable".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(_start: i64, _duration: Option<i32>) -> bool {
        true
    }

    #[test]
    fn request_creates_a_case() {
        let current = empty_case("req-1", "group-1");
        let command = json!({
            "t": "appt.request",
            "reason": "Annual check-up",
            "kind": "checkup",
            "pick": {
                "token": "slot-1",
                "from": "2026-12-16T09:00:00Z",
                "to": "2026-12-16T09:30:00Z"
            }
        });
        assert!(can_send_sequence(None, 0, &command));
        let next = apply_command(&current, &command, Actor::Patient, 1, &free).unwrap();
        assert_eq!(next.next.status.as_deref(), Some("requested"));
        assert_eq!(next.next.request_sequence_number, 1);
    }

    #[test]
    fn receive_order_sorts_by_received_at() {
        let mut rows = vec![
            RequestMessageRow {
                group_id: "g".to_string(),
                sequence_number: 3,
                request_type: "appointment".to_string(),
                request_id: "r".to_string(),
                request_sequence_number: 2,
                command: json!({ "t": "appt.cancel" }),
                received_at: 30,
                sender_id: "patient".to_string(),
            },
            RequestMessageRow {
                group_id: "g".to_string(),
                sequence_number: 1,
                request_type: "appointment".to_string(),
                request_id: "r".to_string(),
                request_sequence_number: 0,
                command: json!({ "t": "appt.request", "reason": "Check-up", "kind": "checkup" }),
                received_at: 10,
                sender_id: "patient".to_string(),
            },
        ];
        rows.sort_by(|left, right| left.received_at.cmp(&right.received_at).then(left.sequence_number.cmp(&right.sequence_number)));
        assert_eq!(rows[0].received_at, 10);
        assert_eq!(rows[1].received_at, 30);
    }

    #[test]
    fn stale_cancel_is_allowed() {
        let mut current = empty_case("req-1", "group-1");
        current.status = Some("requested".to_string());
        current.request_sequence_number = 2;
        assert!(can_send_sequence(Some(&current), 1, &json!({ "t": "appt.cancel" })));
        assert!(!can_send_sequence(Some(&current), 1, &json!({ "t": "appt.accept", "slot": "slot-1" })));
    }

    #[test]
    fn covers_every_appointment_transition() {
        let slot = json!({
            "id": "slot-1",
            "from": "2026-12-16T09:00:00Z",
            "to": "2026-12-16T09:30:00Z"
        });
        let offer = json!({ "t": "appt.offer", "slots": [slot.clone()] });
        let now = parse_instant("2026-12-16T08:00:00Z").unwrap();
        let later = parse_instant("2026-12-16T10:00:00Z").unwrap();

        let requested = apply_command(
            &empty_case("req-1", "group-1"),
            &json!({ "t": "appt.request", "reason": "Check-up", "kind": "checkup" }),
            Actor::Patient,
            now,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(requested.status.as_deref(), Some("requested"));

        let offered = apply_command(&requested, &offer, Actor::Practice, now, &free).unwrap().next;
        assert_eq!(offered.status.as_deref(), Some("offered"));
        let accepted = apply_command(
            &offered,
            &json!({ "t": "appt.accept", "slot": "slot-1" }),
            Actor::Patient,
            now,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(accepted.status.as_deref(), Some("confirmed"));

        let rejected = apply_command(&offered, &json!({ "t": "appt.reject" }), Actor::Patient, now, &free)
            .unwrap()
            .next;
        assert_eq!(rejected.status.as_deref(), Some("requested"));

        let declined = apply_command(
            &requested,
            &json!({ "t": "appt.decline", "code": "unavailable", "text": "No slot" }),
            Actor::Practice,
            now,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(declined.status.as_deref(), Some("declined"));

        let rescheduled = apply_command(
            &accepted,
            &json!({ "t": "appt.reschedule", "reason": "Away" }),
            Actor::Patient,
            now,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(rescheduled.status.as_deref(), Some("reschedule_requested"));
        let kept = apply_command(
            &rescheduled,
            &json!({ "t": "appt.decline", "code": "keep", "text": "Keep" }),
            Actor::Practice,
            now,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(kept.status.as_deref(), Some("confirmed"));

        let reminded = apply_command(&accepted, &json!({ "t": "appt.remind" }), Actor::Practice, now, &free)
            .unwrap()
            .next;
        assert_eq!(reminded.status.as_deref(), Some("confirmed"));

        let cancelled = apply_command(&accepted, &json!({ "t": "appt.cancel" }), Actor::Practice, now, &free)
            .unwrap()
            .next;
        assert_eq!(cancelled.status.as_deref(), Some("cancelled"));

        let elapsed = apply_command(&accepted, &json!({ "t": "appt.elapse" }), Actor::Timer, later, &free)
            .unwrap()
            .next;
        assert_eq!(elapsed.status.as_deref(), Some("elapsed"));
        let completed = apply_command(&elapsed, &json!({ "t": "appt.complete" }), Actor::Practice, later, &free)
            .unwrap()
            .next;
        assert_eq!(completed.status.as_deref(), Some("completed"));
        let no_show = apply_command(&elapsed, &json!({ "t": "appt.no_show" }), Actor::Practice, later, &free)
            .unwrap()
            .next;
        assert_eq!(no_show.status.as_deref(), Some("no_show"));
        let closed = apply_command(
            &elapsed,
            &json!({ "t": "appt.close" }),
            Actor::Timer,
            later + CLOSE_MS,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(closed.status.as_deref(), Some("closed"));

        let expired = apply_command(
            &requested,
            &json!({ "t": "appt.expire" }),
            Actor::Timer,
            now + RESPONSE_MS,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(expired.status.as_deref(), Some("expired"));

        let started = apply_command(
            &empty_case("req-2", "group-1"),
            &json!({ "t": "appt.confirm", "slot": slot }),
            Actor::Practice,
            now,
            &free,
        )
        .unwrap()
        .next;
        assert_eq!(started.status.as_deref(), Some("confirmed"));
    }
}
