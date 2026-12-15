# Prescription

## Purpose

This workflow models one request for medicine. The patient names the products, or the practice issues a prescription during a visit without a prior request. The practice can take the request into review, ask a question, and then issue or reject it. The patient can answer a question or cancel while the request is still open. An unanswered request expires. The workflow carries the request and the practice's decision. The electronic prescription itself stays outside this machine.

The patient can end it from `requested`, `in_review`, and `needs_info`. Terminal states: `issued`, `rejected`, `cancelled`, `expired`.

<!-- BEGIN GRAPH -->

```mermaid
stateDiagram-v2
    [*] --> requested: rx.request (patient)
    requested --> in_review: rx.review (practice)
    requested --> needs_info: rx.query (practice)
    in_review --> needs_info: rx.query (practice)
    needs_info --> in_review: rx.answer (patient)
    [*] --> issued: rx.issue (practice)
    requested --> issued: rx.issue (practice)
    in_review --> issued: rx.issue (practice)
    needs_info --> issued: rx.issue (practice)
    requested --> rejected: rx.reject (practice)
    in_review --> rejected: rx.reject (practice)
    needs_info --> rejected: rx.reject (practice)
    requested --> cancelled: rx.cancel (patient)
    in_review --> cancelled: rx.cancel (patient)
    needs_info --> cancelled: rx.cancel (patient)
    requested --> expired: rx.expire (timer) [deadline_passed]
    in_review --> expired: rx.expire (timer) [deadline_passed]
    needs_info --> expired: rx.expire (timer) [deadline_passed]
    issued --> [*]
    rejected --> [*]
    cancelled --> [*]
    expired --> [*]
```

<!-- END GRAPH -->

## Transitions

### `rx.request` — `requested`

Sent by the patient. Creates the case. Each item names the medicine by PZN, by label, or by a photo. At least one of those three is present.

**Parameters**

```json
{
  "t": "rx.request",
  "items": [
    { "pzn": "12345678", "label": "Ibuprofen 400", "qty": "1 pack" }
  ],
  "note": "The same dose as last time."
}
```

**Response**

```json
{
  "state": "requested",
  "case": "b2c3d4e5f6071829",
  "event": "rx.request",
  "items": [{ "pzn": "12345678", "label": "Ibuprofen 400" }]
}
```

### `rx.review` — `in_review`

Sent by the practice, from `requested`. Marks that someone is looking at the request.

**Parameters**

```json
{ "t": "rx.review" }
```

**Response**

```json
{
  "state": "in_review",
  "case": "b2c3d4e5f6071829",
  "event": "rx.review"
}
```

### `rx.query` — `needs_info`

Sent by the practice, from `requested` or `in_review`. Asks the patient a question.

**Parameters**

```json
{ "t": "rx.query", "text": "Is this the 400 mg strength?" }
```

**Response**

```json
{
  "state": "needs_info",
  "case": "b2c3d4e5f6071829",
  "event": "rx.query",
  "thread": [{ "t": "rx.query", "text": "Is this the 400 mg strength?" }]
}
```

### `rx.answer` — `in_review`

Sent by the patient, from `needs_info`. Answers the open question and returns the case to review.

**Parameters**

```json
{
  "t": "rx.answer",
  "text": "Yes, 400 mg.",
  "files": [{ "blob": "ccddeeff00112233", "k": "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff" }]
}
```

`files` is optional, at most five attachments.

**Response**

```json
{
  "state": "in_review",
  "case": "b2c3d4e5f6071829",
  "event": "rx.answer"
}
```

### `rx.issue` — `issued`

Sent by the practice, from no case, `requested`, `in_review`, or `needs_info`. Each outcome is `issued`, `changed`, or `denied`. `delivery` is `erezept`, `pickup`, or `post`. Ends the case. If every item is denied, the practice uses `rx.reject` instead.

**Parameters**

```json
{
  "t": "rx.issue",
  "items": [{ "status": "issued", "item": 0, "label": "Ibuprofen 400" }],
  "delivery": "erezept",
  "note": "Available in the electronic prescription."
}
```

**Response**

```json
{
  "state": "issued",
  "case": "b2c3d4e5f6071829",
  "event": "rx.issue",
  "delivery": "erezept"
}
```

### `rx.reject` — `rejected`

Sent by the practice, from `requested`, `in_review`, or `needs_info`. Ends the case.

**Parameters**

```json
{
  "t": "rx.reject",
  "code": "appointment_required",
  "text": "Please book a visit first."
}
```

`code` is `appointment_required`, `card_required`, `not_indicated`, `too_early`, `not_our_patient`, `not_offered`, `full`, or `other`.

**Response**

```json
{
  "state": "rejected",
  "case": "b2c3d4e5f6071829",
  "event": "rx.reject",
  "code": "appointment_required"
}
```

### `rx.cancel` — `cancelled`

Sent by the patient, from `requested`, `in_review`, or `needs_info`. Stale-ok. Ends the case.

**Parameters**

```json
{ "t": "rx.cancel", "reason": "I still have some left." }
```

**Response**

```json
{
  "state": "cancelled",
  "case": "b2c3d4e5f6071829",
  "event": "rx.cancel"
}
```

### `rx.expire` — `expired`

Portal timer, from `requested`, `in_review`, or `needs_info`, when `deadline_passed`. Ends the case.

**Parameters**

```json
{ "t": "rx.expire" }
```

**Response**

```json
{
  "state": "expired",
  "case": "b2c3d4e5f6071829",
  "event": "rx.expire"
}
```
