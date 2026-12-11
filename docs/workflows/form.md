# Form

## Purpose

This workflow models one questionnaire the practice sends to a patient, such as a pre-admission form. The practice sends the definition. The patient submits answers or declines. The practice accepts the answers, sends them back for a correction, or withdraws the form. A form that is still with the patient can expire when its due time has passed. The patient does not start this workflow.

The patient can end it from `sent` and `returned`. Terminal states: `accepted`, `declined`, `withdrawn`, `expired`.

<!-- BEGIN GRAPH -->

```mermaid
stateDiagram-v2
    [*] --> sent: form.send (practice)
    sent --> submitted: form.submit (patient)
    returned --> submitted: form.submit (patient)
    submitted --> returned: form.return (practice)
    submitted --> accepted: form.accept (practice)
    sent --> declined: form.decline (patient)
    returned --> declined: form.decline (patient)
    sent --> withdrawn: form.withdraw (practice)
    submitted --> withdrawn: form.withdraw (practice)
    returned --> withdrawn: form.withdraw (practice)
    sent --> sent: form.remind (practice)
    returned --> returned: form.remind (practice)
    sent --> expired: form.expire (timer) [deadline_passed]
    returned --> expired: form.expire (timer) [deadline_passed]
    accepted --> [*]
    declined --> [*]
    withdrawn --> [*]
    expired --> [*]
```

<!-- END GRAPH -->

## Transitions

### `form.send` — `sent`

Sent by the practice. Creates the case. `def` is a FHIR R4 Questionnaire, inline or as an attachment. `due` is the unix time after which the form can expire.

**Parameters**

```json
{
  "t": "form.send",
  "title": "Pre-admission questionnaire",
  "def": { "json": "<utf-8 FHIR Questionnaire>" },
  "due": 1765900800,
  "note": "Please complete this before the visit."
}
```

**Response**

```json
{
  "state": "sent",
  "case": "d4e5f60718293a4b",
  "event": "form.send",
  "title": "Pre-admission questionnaire",
  "due": 1765900800
}
```

### `form.submit` — `submitted`

Sent by the patient, from `sent` or `returned`. `answers` is a FHIR QuestionnaireResponse.

**Parameters**

```json
{
  "t": "form.submit",
  "answers": { "json": "<utf-8 FHIR QuestionnaireResponse>" }
}
```

`files` lists up to ten attachments. An answer points at one with `azd:file:<index>`.

**Response**

```json
{
  "state": "submitted",
  "case": "d4e5f60718293a4b",
  "event": "form.submit"
}
```

### `form.return` — `returned`

Sent by the practice, from `submitted`. Asks the patient to correct the answers.

**Parameters**

```json
{ "t": "form.return", "note": "Please add the name of your insurer." }
```

**Response**

```json
{
  "state": "returned",
  "case": "d4e5f60718293a4b",
  "event": "form.return",
  "correction": "Please add the name of your insurer."
}
```

### `form.accept` — `accepted`

Sent by the practice, from `submitted`. Ends the case.

**Parameters**

```json
{ "t": "form.accept" }
```

**Response**

```json
{
  "state": "accepted",
  "case": "d4e5f60718293a4b",
  "event": "form.accept"
}
```

### `form.decline` — `declined`

Sent by the patient, from `sent` or `returned`. Stale-ok. Ends the case.

**Parameters**

```json
{ "t": "form.decline", "reason": "I will fill this in on paper at the desk." }
```

**Response**

```json
{
  "state": "declined",
  "case": "d4e5f60718293a4b",
  "event": "form.decline"
}
```

### `form.withdraw` — `withdrawn`

Sent by the practice, from `sent`, `submitted`, or `returned`. Ends the case.

**Parameters**

```json
{ "t": "form.withdraw", "reason": "The visit was cancelled." }
```

**Response**

```json
{
  "state": "withdrawn",
  "case": "d4e5f60718293a4b",
  "event": "form.withdraw"
}
```

### `form.remind` — `sent`

Sent by the practice, from `sent`. The state stays `sent`.

**Parameters**

```json
{ "t": "form.remind", "note": "The questionnaire is still open." }
```

**Response**

```json
{
  "state": "sent",
  "case": "d4e5f60718293a4b",
  "event": "form.remind"
}
```

### `form.remind` — `returned`

Sent by the practice, from `returned`. The state stays `returned`.

**Parameters**

```json
{ "t": "form.remind", "note": "Please send the corrected answers." }
```

**Response**

```json
{
  "state": "returned",
  "case": "d4e5f60718293a4b",
  "event": "form.remind",
  "correction": "Please add the name of your insurer."
}
```

### `form.expire` — `expired`

Portal timer, from `sent` or `returned`, when `deadline_passed` (the form's `due`). Ends the case.

**Parameters**

```json
{ "t": "form.expire" }
```

**Response**

```json
{
  "state": "expired",
  "case": "d4e5f60718293a4b",
  "event": "form.expire"
}
```
