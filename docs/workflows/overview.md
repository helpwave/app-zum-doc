# Workflows

Appointments, prescriptions, referrals, forms, and the relationship between a patient and a practice are state machines. The portal accepts a transition or rejects it. A patient device derives the same state from the same events.

| Workflow | File |
| --- | --- |
| Relationship | [relationship.md](relationship.md) |
| Appointment | [appointment.md](appointment.md) |
| Prescription | [prescription.md](prescription.md) |
| Referral | [referral.md](referral.md) |
| Form | [form.md](form.md) |

## Meaning

A **case** is one instance of an appointment, a prescription, a referral, or a form. It has an id, a state, and data taken from its events. A case in a terminal state never changes. Anything that follows is a new case.

The **relationship** is one machine per patient and practice. Its events do not name a case.

A **state** is where the case sits. Live states can still move. Terminal states are drawn back to the end of the diagram.

A **transition** is one event from a set of states to one state. `from: none` creates the case; the diagram draws that edge from `[*]`. The same event can have several transitions when the source state or a guard differs. The response of every transition includes `state`, the state after that transition has been applied.

**Sent by** is who may cause the event.

- `patient` — a device of the patient. The portal writes the event only if it accepts the command.
- `practice` — the practice, through its portal.
- `either` — the patient or the practice.
- `timer` — only the portal, when a deadline has passed. Devices show the deadline and do not apply it themselves.

A **guard** must hold or the portal rejects the transition. Data guards are decided from the case log, so every replica picks the same target. Portal guards need the portal's clock or its knowledge, such as whether a slot is still free. They do not choose between two targets. They only decide whether this transition is accepted.

**Stale base.** A patient command names the latest event its device had seen. If the case moved on, the portal usually answers `conflict` and leaves the state unchanged. Events marked stale-ok are applied anyway when they are a valid transition. Those are the events with which the patient ends a case or the relationship. Their response still carries the state after the ending event.

## Edge labels

Each arrow is one transition. The label is:

```text
event (who) [guard, guard]
```

`who` is `patient`, `practice`, `either`, or `timer`. The bracket is omitted when the transition has no guard. Several guards in one bracket must all hold.

```text
offered --> confirmed: appt.accept (patient) [slot_in_offer]
```

That arrow is the event `appt.accept`, sent by the patient, and only while `slot_in_offer` holds. The case leaves `offered` and is then `confirmed`.

`[*]` at the start of an arrow is "no case yet". `[*]` at the end of an arrow is a terminal state: `declined --> [*]`.

An arrow from a state back to itself records the event and leaves the state unchanged. The response still names that state.

## Guards

| Guard | Kind | Holds when |
| --- | --- | --- |
| `has_slot` | data | The case holds a confirmed slot. |
| `no_slot` | data | The case holds no confirmed slot. |
| `slot_in_offer` | portal | The slot id is in the current offer, the offer has not expired, and the slot is still free. |
| `pick_available` | portal | No `pick` is given, or the picked slot is still free. |
| `slot_started` | portal | The start of the confirmed slot has passed. |
| `slot_ended` | portal | The end of the confirmed slot has passed. |
| `deadline_passed` | portal | The deadline for this state has passed: the offer `exp`, the form `due`, or the practice's response time. |

`has_slot` and `no_slot` are complements. Two transitions of the same event from the same state use them so only one can apply.

## Editing

The diagram in each workflow file sits between the markers. Replace that block as a whole. Leave the markers in place.

```text
<!-- BEGIN GRAPH -->
…diagram…
<!-- END GRAPH -->
```

Below the markers, each transition has parameters and a response. The response always includes `state` after the transition.

1. Change the machine first: add, remove, or retarget a transition, and replace the diagram between the markers so every arrow matches a transition section.
2. Give each transition parameters that match the event, and a response whose `state` is the target of that arrow.
3. A new event, state, or workflow is a minor change. Removing a transition, or sending an existing event to a different state, is a major change.
4. Keep the two complements `has_slot` and `no_slot` paired, so two arrows with the same event and the same source cannot both apply.
5. A timer transition stays on `practice` in the machine and is drawn as `timer`. It needs a portal guard that is its deadline.
6. A stale-ok transition is a patient or either-side event, and its target is a terminal state.
