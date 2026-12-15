# Appointment

## Purpose

This workflow models one visit between a patient and a practice. The patient asks for a time, or the practice offers slots or books a slot directly. The patient accepts or rejects an offer, can ask to move a confirmed visit, and either side can cancel before the slot has passed. After the slot, the practice records that the visit happened, that the patient did not attend, or leaves it closed when no outcome is written. A request or an offer can also expire.

The patient can end it from `requested`, `offered`, `confirmed`, and `reschedule_requested`. Terminal states: `declined`, `cancelled`, `completed`, `no_show`, `expired`, `closed`.

<!-- BEGIN GRAPH -->

```mermaid
stateDiagram-v2
    [*] --> requested: appt.request (patient) [pick_available]
    [*] --> offered: appt.offer (practice)
    requested --> offered: appt.offer (practice)
    offered --> offered: appt.offer (practice)
    reschedule_requested --> offered: appt.offer (practice)
    confirmed --> offered: appt.offer (practice)
    offered --> confirmed: appt.accept (patient) [slot_in_offer]
    offered --> requested: appt.reject (patient) [no_slot]
    offered --> confirmed: appt.reject (patient) [has_slot]
    [*] --> confirmed: appt.confirm (practice)
    requested --> confirmed: appt.confirm (practice)
    offered --> confirmed: appt.confirm (practice)
    reschedule_requested --> confirmed: appt.confirm (practice)
    confirmed --> confirmed: appt.confirm (practice)
    requested --> declined: appt.decline (practice)
    reschedule_requested --> confirmed: appt.decline (practice)
    confirmed --> reschedule_requested: appt.reschedule (patient)
    requested --> cancelled: appt.cancel (either)
    offered --> cancelled: appt.cancel (either)
    confirmed --> cancelled: appt.cancel (either)
    reschedule_requested --> cancelled: appt.cancel (either)
    confirmed --> confirmed: appt.remind (practice)
    confirmed --> elapsed: appt.elapse (timer) [slot_ended]
    reschedule_requested --> elapsed: appt.elapse (timer) [slot_ended]
    offered --> elapsed: appt.elapse (timer) [has_slot, slot_ended]
    confirmed --> completed: appt.complete (practice) [slot_started]
    elapsed --> completed: appt.complete (practice)
    confirmed --> no_show: appt.no_show (practice) [slot_started]
    elapsed --> no_show: appt.no_show (practice)
    elapsed --> closed: appt.close (timer) [deadline_passed]
    requested --> expired: appt.expire (timer) [deadline_passed]
    offered --> expired: appt.expire (timer) [no_slot, deadline_passed]
    offered --> confirmed: appt.expire (timer) [has_slot, deadline_passed]
    declined --> [*]
    cancelled --> [*]
    completed --> [*]
    no_show --> [*]
    expired --> [*]
    closed --> [*]
```

<!-- END GRAPH -->

## Transitions

### `appt.request` — `requested`

Sent by the patient. Creates the case. Guard `pick_available`: omit `pick`, or send a slot that is still free.

**Parameters**

```json
{
  "t": "appt.request",
  "reason": "Annual check-up",
  "kind": "checkup",
  "windows": [
    { "from": "2026-12-14T08:00:00", "to": "2026-12-14T12:00:00" }
  ]
}
```

`unit` names a practice unit. `pick` is `{ "token", "from", "to" }` when the patient takes an open slot instead of naming windows.

**Response**

```json
{
  "state": "requested",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.request"
}
```

### `appt.offer` — `offered`

Sent by the practice, from no case, `requested`, `offered`, `reschedule_requested`, or `confirmed`. Replaces any earlier offer. `replaces: true` voids a confirmed slot immediately.

**Parameters**

```json
{
  "t": "appt.offer",
  "slots": [
    {
      "id": 1,
      "from": "2026-12-16T09:00:00",
      "to": "2026-12-16T09:20:00",
      "with": "Dr. Moser"
    }
  ],
  "exp": 1765900800,
  "replaces": false,
  "note": "Please bring your insurance card."
}
```

**Response**

```json
{
  "state": "offered",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.offer",
  "offer": { "slots": [1], "exp": 1765900800 }
}
```

### `appt.accept` — `confirmed`

Sent by the patient, from `offered`. Guard `slot_in_offer`. `slot` is the id of one slot in the current offer.

**Parameters**

```json
{ "t": "appt.accept", "slot": 1 }
```

**Response**

```json
{
  "state": "confirmed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.accept",
  "slot": { "id": 1, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```

### `appt.reject` — `requested`

Sent by the patient, from `offered`, when `no_slot` holds. The offer is cleared and the case returns to the request. Optional `windows` replace the patient's free time.

**Parameters**

```json
{
  "t": "appt.reject",
  "windows": [
    { "from": "2026-12-18T13:00:00", "to": "2026-12-18T16:00:00" }
  ],
  "note": "Those times are during work."
}
```

**Response**

```json
{
  "state": "requested",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.reject"
}
```

### `appt.reject` — `confirmed`

Sent by the patient, from `offered`, when `has_slot` holds. The patient declines the new offer and the confirmed slot stands.

**Parameters**

```json
{ "t": "appt.reject", "note": "Please keep the original time." }
```

**Response**

```json
{
  "state": "confirmed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.reject",
  "slot": { "id": 1, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```

### `appt.confirm` — `confirmed`

Sent by the practice, from no case, `requested`, `offered`, `reschedule_requested`, or `confirmed`. Sets the slot directly.

**Parameters**

```json
{
  "t": "appt.confirm",
  "slot": {
    "id": 4,
    "from": "2026-12-16T09:00:00",
    "to": "2026-12-16T09:20:00",
    "with": "Dr. Moser"
  },
  "note": "Booked by phone."
}
```

**Response**

```json
{
  "state": "confirmed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.confirm",
  "slot": { "id": 4, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```

### `appt.decline` — `declined`

Sent by the practice, from `requested`. Ends the case.

**Parameters**

```json
{
  "t": "appt.decline",
  "code": "full",
  "text": "No capacity in the requested period."
}
```

**Response**

```json
{
  "state": "declined",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.decline",
  "code": "full"
}
```

### `appt.decline` — `confirmed`

Sent by the practice, from `reschedule_requested`. The reschedule is refused and the confirmed slot stands.

**Parameters**

```json
{
  "t": "appt.decline",
  "code": "full",
  "text": "The original slot stays."
}
```

**Response**

```json
{
  "state": "confirmed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.decline",
  "slot": { "id": 1, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```

### `appt.reschedule` — `reschedule_requested`

Sent by the patient, from `confirmed`. The confirmed slot stays until the practice answers.

**Parameters**

```json
{
  "t": "appt.reschedule",
  "reason": "I am away that week.",
  "windows": [
    { "from": "2026-12-21T08:00:00", "to": "2026-12-21T12:00:00" }
  ]
}
```

**Response**

```json
{
  "state": "reschedule_requested",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.reschedule",
  "slot": { "id": 1, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```

### `appt.cancel` — `cancelled`

Sent by either side, from `requested`, `offered`, `confirmed`, or `reschedule_requested`. Stale-ok. Ends the case.

**Parameters**

```json
{ "t": "appt.cancel", "reason": "No longer needed." }
```

**Response**

```json
{
  "state": "cancelled",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.cancel"
}
```

### `appt.remind` — `confirmed`

Sent by the practice, from `confirmed`. Records a reminder. The state stays `confirmed`.

**Parameters**

```json
{ "t": "appt.remind", "note": "Please arrive ten minutes early." }
```

**Response**

```json
{
  "state": "confirmed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.remind",
  "slot": { "id": 1, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```

### `appt.elapse` — `elapsed`

Portal timer, from `confirmed` or `reschedule_requested`, when `slot_ended` holds. Also from `offered` when `has_slot` and `slot_ended` both hold. No parameters beyond the event.

**Parameters**

```json
{ "t": "appt.elapse" }
```

**Response**

```json
{
  "state": "elapsed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.elapse"
}
```

### `appt.complete` — `completed`

Sent by the practice, from `confirmed` when `slot_started` holds, or from `elapsed` with no extra guard. Ends the case.

**Parameters**

```json
{ "t": "appt.complete" }
```

**Response**

```json
{
  "state": "completed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.complete"
}
```

### `appt.no_show` — `no_show`

Sent by the practice, from `confirmed` when `slot_started` holds, or from `elapsed`. Ends the case.

**Parameters**

```json
{ "t": "appt.no_show" }
```

**Response**

```json
{
  "state": "no_show",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.no_show"
}
```

### `appt.close` — `closed`

Portal timer, from `elapsed`, when `deadline_passed` holds. No outcome was recorded. Ends the case.

**Parameters**

```json
{ "t": "appt.close" }
```

**Response**

```json
{
  "state": "closed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.close"
}
```

### `appt.expire` — `expired`

Portal timer. From `requested` when `deadline_passed`. From `offered` when `no_slot` and `deadline_passed`. Ends the case.

**Parameters**

```json
{ "t": "appt.expire" }
```

**Response**

```json
{
  "state": "expired",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.expire"
}
```

### `appt.expire` — `confirmed`

Portal timer, from `offered`, when `has_slot` and `deadline_passed`. The offer expired and the confirmed slot stands.

**Parameters**

```json
{ "t": "appt.expire" }
```

**Response**

```json
{
  "state": "confirmed",
  "case": "a1b2c3d4e5f60718",
  "event": "appt.expire",
  "slot": { "id": 1, "from": "2026-12-16T09:00:00", "to": "2026-12-16T09:20:00" }
}
```
