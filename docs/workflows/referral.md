# Referral

## Purpose

This workflow models one request to be referred to another specialty. The patient names the specialty and the reason, or the practice issues the referral during a visit. The practice can review the request, ask for missing detail, and then issue or reject it. The patient can answer and can cancel while it is still open. An unanswered referral expires.

The patient can end it from `requested`, `in_review`, and `needs_info`. Terminal states: `issued`, `rejected`, `cancelled`, `expired`.

<!-- BEGIN GRAPH -->

```mermaid
stateDiagram-v2
    [*] --> requested: referral.request (patient)
    requested --> in_review: referral.review (practice)
    requested --> needs_info: referral.query (practice)
    in_review --> needs_info: referral.query (practice)
    needs_info --> in_review: referral.answer (patient)
    [*] --> issued: referral.issue (practice)
    requested --> issued: referral.issue (practice)
    in_review --> issued: referral.issue (practice)
    needs_info --> issued: referral.issue (practice)
    requested --> rejected: referral.reject (practice)
    in_review --> rejected: referral.reject (practice)
    needs_info --> rejected: referral.reject (practice)
    requested --> cancelled: referral.cancel (patient)
    in_review --> cancelled: referral.cancel (patient)
    needs_info --> cancelled: referral.cancel (patient)
    requested --> expired: referral.expire (timer) [deadline_passed]
    in_review --> expired: referral.expire (timer) [deadline_passed]
    needs_info --> expired: referral.expire (timer) [deadline_passed]
    issued --> [*]
    rejected --> [*]
    cancelled --> [*]
    expired --> [*]
```

<!-- END GRAPH -->

## Transitions

### `referral.request` — `requested`

Sent by the patient. Creates the case.

**Parameters**

```json
{
  "t": "referral.request",
  "specialty": "Cardiology",
  "reason": "Recurring chest pain on exertion.",
  "note": "The last ECG was in March."
}
```

**Response**

```json
{
  "state": "requested",
  "case": "c3d4e5f60718293a",
  "event": "referral.request",
  "specialty": "Cardiology"
}
```

### `referral.review` — `in_review`

Sent by the practice, from `requested`.

**Parameters**

```json
{ "t": "referral.review" }
```

**Response**

```json
{
  "state": "in_review",
  "case": "c3d4e5f60718293a",
  "event": "referral.review"
}
```

### `referral.query` — `needs_info`

Sent by the practice, from `requested` or `in_review`.

**Parameters**

```json
{ "t": "referral.query", "text": "Which cardiologist should receive this?" }
```

**Response**

```json
{
  "state": "needs_info",
  "case": "c3d4e5f60718293a",
  "event": "referral.query"
}
```

### `referral.answer` — `in_review`

Sent by the patient, from `needs_info`.

**Parameters**

```json
{
  "t": "referral.answer",
  "text": "Please address it to the cardiology clinic at Charité."
}
```

**Response**

```json
{
  "state": "in_review",
  "case": "c3d4e5f60718293a",
  "event": "referral.answer"
}
```

### `referral.issue` — `issued`

Sent by the practice, from no case, `requested`, `in_review`, or `needs_info`. `delivery` is `document`, `pickup`, or `post`. Ends the case.

**Parameters**

```json
{
  "t": "referral.issue",
  "specialty": "Cardiology",
  "delivery": "document",
  "to": "Charité Cardiology",
  "note": "The letter is attached."
}
```

**Response**

```json
{
  "state": "issued",
  "case": "c3d4e5f60718293a",
  "event": "referral.issue",
  "specialty": "Cardiology",
  "delivery": "document"
}
```

### `referral.reject` — `rejected`

Sent by the practice, from `requested`, `in_review`, or `needs_info`. Ends the case.

**Parameters**

```json
{
  "t": "referral.reject",
  "code": "not_indicated",
  "text": "A referral is not indicated for this complaint."
}
```

**Response**

```json
{
  "state": "rejected",
  "case": "c3d4e5f60718293a",
  "event": "referral.reject",
  "code": "not_indicated"
}
```

### `referral.cancel` — `cancelled`

Sent by the patient, from `requested`, `in_review`, or `needs_info`. Stale-ok. Ends the case.

**Parameters**

```json
{ "t": "referral.cancel", "reason": "I already have an appointment there." }
```

**Response**

```json
{
  "state": "cancelled",
  "case": "c3d4e5f60718293a",
  "event": "referral.cancel"
}
```

### `referral.expire` — `expired`

Portal timer, from `requested`, `in_review`, or `needs_info`, when `deadline_passed`. Ends the case.

**Parameters**

```json
{ "t": "referral.expire" }
```

**Response**

```json
{
  "state": "expired",
  "case": "c3d4e5f60718293a",
  "event": "referral.expire"
}
```
