# Relationship

## Purpose

This workflow models whether a patient and one practice are connected. The practice can open that connection from a pairing attempt, or name the patient record directly. The patient claims who they are, the practice confirms that identity, and the patient accepts the practice terms. Either side can close the connection. The practice can reject a pairing that does not match a record. There is one relationship per patient and practice, and its events do not belong to a case.

The patient can end it from `pending`, `unconfirmed`, and `active`. Terminal states: `rejected`, `closed`.

<!-- BEGIN GRAPH -->

```mermaid
stateDiagram-v2
    [*] --> pending: rel.pending (practice)
    pending --> pending: rel.claim (patient)
    [*] --> unconfirmed: rel.identify (practice)
    pending --> unconfirmed: rel.identify (practice)
    unconfirmed --> unconfirmed: rel.identify (practice)
    unconfirmed --> active: rel.confirm (patient)
    [*] --> rejected: rel.reject (practice)
    pending --> rejected: rel.reject (practice)
    pending --> closed: rel.close (either)
    unconfirmed --> closed: rel.close (either)
    active --> closed: rel.close (either)
    pending --> pending: rel.reset (practice)
    unconfirmed --> unconfirmed: rel.reset (practice)
    active --> active: rel.reset (practice)
    rejected --> [*]
    closed --> [*]
```

<!-- END GRAPH -->

## Transitions

### `rel.pending` — `pending`

Sent by the practice. Creates the relationship.

**Parameters**

```json
{ "t": "rel.pending" }
```

**Response**

```json
{ "state": "pending", "event": "rel.pending" }
```

### `rel.claim` — `pending`

Sent by the patient, from `pending`. Records who the patient says they are. The state stays `pending` until the practice identifies them.

**Parameters**

```json
{
  "t": "rel.claim",
  "name": "Ada Berger",
  "born": "1984-03-12",
  "role": "self"
}
```

`role` may be `representative`, and then `rep_name` names the person who acts.

**Response**

```json
{
  "state": "pending",
  "event": "rel.claim",
  "claim": { "name": "Ada Berger", "born": "1984-03-12", "role": "self" }
}
```

### `rel.identify` — `unconfirmed`

Sent by the practice, from no relationship, from `pending`, or again from `unconfirmed` to correct the record.

**Parameters**

```json
{
  "t": "rel.identify",
  "name": "Ada Berger",
  "born": "1984-03-12"
}
```

**Response**

```json
{
  "state": "unconfirmed",
  "event": "rel.identify",
  "identity": { "name": "Ada Berger", "born": "1984-03-12" }
}
```

### `rel.confirm` — `active`

Sent by the patient, from `unconfirmed`. `terms` is the profile revision the patient was shown.

**Parameters**

```json
{ "t": "rel.confirm", "terms": 3 }
```

**Response**

```json
{ "state": "active", "event": "rel.confirm", "terms": 3 }
```

### `rel.reject` — `rejected`

Sent by the practice, from no relationship or from `pending`. Ends the relationship.

**Parameters**

```json
{
  "t": "rel.reject",
  "code": "not_found",
  "text": "No matching patient record."
}
```

`code` is `code_invalid`, `code_expired`, `not_found`, `pairing_disabled`, or `other`.

**Response**

```json
{ "state": "rejected", "event": "rel.reject", "code": "not_found" }
```

### `rel.close` — `closed`

Sent by either side, from `pending`, `unconfirmed`, or `active`. Stale-ok: a close is applied even when the sender's base is behind. Ends the relationship.

**Parameters**

```json
{ "t": "rel.close", "code": "left", "text": "The patient left the practice." }
```

`code` is `left`, `wrong_person`, `moved`, `practice_closed`, `blocked`, `superseded`, or `other`.

**Response**

```json
{ "state": "closed", "event": "rel.close", "code": "left" }
```

### `rel.reset` — `pending`

Sent by the practice, from `pending`. The group was replaced. The state stays `pending`.

**Parameters**

```json
{
  "t": "rel.reset",
  "prev": "00112233445566778899aabbccddeeff",
  "era": 2,
  "base": 18,
  "reason": "rekey"
}
```

`reason` is `rekey`, `restore`, or `repair`. `prev` is the group this one replaces. `base` is the last sequence that is still valid.

**Response**

```json
{ "state": "pending", "event": "rel.reset", "era": 2 }
```

### `rel.reset` — `unconfirmed`

Same parameters as the reset from `pending`. The state stays `unconfirmed`.

**Response**

```json
{ "state": "unconfirmed", "event": "rel.reset", "era": 2 }
```

### `rel.reset` — `active`

Same parameters as the reset from `pending`. The state stays `active`.

**Response**

```json
{ "state": "active", "event": "rel.reset", "era": 2 }
```
