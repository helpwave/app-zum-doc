import {
  applyAppointmentCommand,
  canSendAppointmentSequence,
  dueAppointmentTimer,
  emptyAppointmentCase,
  parseAppointmentInstant,
  type AppointmentCase,
  type AppointmentGuardContext
} from './appointmentWorkflow'

const now = Date.parse('2026-12-16T09:00:00.000Z')
const later = Date.parse('2026-12-16T10:00:00.000Z')

function guards(at = now): AppointmentGuardContext {
  return {
    now: at,
    slotFree: () => true,
  }
}

function requested(): AppointmentCase {
  const created = applyAppointmentCommand(
    emptyAppointmentCase('req-1', 'group-1'),
    {
      t: 'appt.request',
      reason: 'Annual check-up',
      kind: 'checkup',
      pick: {
        token: 'slot-1',
        from: '2026-12-16T09:00:00.000Z',
        to: '2026-12-16T09:30:00.000Z',
      },
    },
    'patient',
    guards()
  )
  if (!created.ok) {
    throw new Error(created.reason)
  }
  return created.next
}

describe('appointment workflow', () => {
  it('creates a requested case from a patient request', () => {
    const current = requested()
    expect(current.status).toBe('requested')
    expect(current.requestSequenceNumber).toBe(1)
    expect(current.appointmentSlotId).toBeNull()
  })

  it('rejects a follow-up when the sequence is missing', () => {
    const current = requested()
    expect(canSendAppointmentSequence(current, 0, { t: 'appt.accept', slot: 'slot-1' })).toBe(false)
    expect(canSendAppointmentSequence(null, 1, { t: 'appt.cancel' })).toBe(false)
    expect(canSendAppointmentSequence(current, 1, { t: 'appt.cancel' })).toBe(true)
  })

  it('allows stale cancel and rejects a stale accept', () => {
    const current = requested()
    expect(canSendAppointmentSequence(current, 0, { t: 'appt.cancel' })).toBe(true)
    expect(canSendAppointmentSequence(current, 0, { t: 'appt.accept', slot: 'slot-1' })).toBe(false)
  })

  it('offers, accepts, reschedules, and cancels', () => {
    const offered = applyAppointmentCommand(
      requested(),
      {
        t: 'appt.offer',
        slots: [{
          id: 'offer-1',
          from: '2026-12-16T11:00:00.000Z',
          to: '2026-12-16T11:30:00.000Z',
        }],
      },
      'practice',
      guards()
    )
    expect(offered.ok && offered.next.status).toBe('offered')
    if (!offered.ok) {
      return
    }
    const confirmed = applyAppointmentCommand(
      offered.next,
      { t: 'appt.accept', slot: 'offer-1' },
      'patient',
      guards()
    )
    expect(confirmed.ok && confirmed.next.status).toBe('confirmed')
    if (!confirmed.ok) {
      return
    }
    const moved = applyAppointmentCommand(
      confirmed.next,
      { t: 'appt.reschedule', reason: 'I am away that week.' },
      'patient',
      guards()
    )
    expect(moved.ok && moved.next.status).toBe('reschedule_requested')
    if (!moved.ok) {
      return
    }
    const cancelled = applyAppointmentCommand(
      moved.next,
      { t: 'appt.cancel', reason: 'No longer needed.' },
      'patient',
      guards()
    )
    expect(cancelled.ok && cancelled.next.status).toBe('cancelled')
  })

  it('applies commands in receive order', () => {
    const events = [
      { receivedAt: 30, command: { t: 'appt.cancel' as const } },
      { receivedAt: 10, command: { t: 'appt.request' as const, reason: 'Check-up', kind: 'checkup' } },
      { receivedAt: 20, command: { t: 'appt.confirm' as const, slot: { id: 'slot-1', from: '2026-12-16T09:00:00.000Z', to: '2026-12-16T09:30:00.000Z' } } },
    ].sort((left, right) => left.receivedAt - right.receivedAt)
    let current = emptyAppointmentCase('req-1', 'group-1')
    for (const event of events) {
      const actor = event.command.t === 'appt.confirm' ? 'practice' : 'patient'
      const applied = applyAppointmentCommand(current, event.command, actor, guards(event.receivedAt))
      expect(applied.ok).toBe(true)
      if (applied.ok) {
        current = applied.next
      }
    }
    expect(current.status).toBe('cancelled')
  })

  it('elapses a confirmed slot after it ends', () => {
    const confirmed = applyAppointmentCommand(
      requested(),
      {
        t: 'appt.confirm',
        slot: {
          id: 'slot-1',
          from: '2026-12-16T09:00:00.000Z',
          to: '2026-12-16T09:30:00.000Z',
        },
      },
      'practice',
      guards()
    )
    expect(confirmed.ok).toBe(true)
    if (!confirmed.ok) {
      return
    }
    expect(dueAppointmentTimer(confirmed.next, later)?.t).toBe('appt.elapse')
    const elapsed = applyAppointmentCommand(
      confirmed.next,
      { t: 'appt.elapse' },
      'timer',
      guards(later)
    )
    expect(elapsed.ok && elapsed.next.status).toBe('elapsed')
  })

  it('covers every appointment transition', () => {
    const slot = {
      id: 'slot-1',
      from: '2026-12-16T09:00:00.000Z',
      to: '2026-12-16T09:30:00.000Z',
    }
    const offer = {
      t: 'appt.offer' as const,
      slots: [slot],
    }

    const startedOffer = applyAppointmentCommand(emptyAppointmentCase('a', 'g'), offer, 'practice', guards())
    expect(startedOffer.ok && startedOffer.next.status).toBe('offered')

    const startedConfirm = applyAppointmentCommand(
      emptyAppointmentCase('b', 'g'),
      { t: 'appt.confirm', slot },
      'practice',
      guards()
    )
    expect(startedConfirm.ok && startedConfirm.next.status).toBe('confirmed')

    const offered = applyAppointmentCommand(requested(), offer, 'practice', guards())
    expect(offered.ok && offered.next.status).toBe('offered')
    if (!offered.ok) {
      return
    }

    const reoffered = applyAppointmentCommand(offered.next, offer, 'practice', guards())
    expect(reoffered.ok && reoffered.next.status).toBe('offered')

    const accepted = applyAppointmentCommand(offered.next, { t: 'appt.accept', slot: 'slot-1' }, 'patient', guards())
    expect(accepted.ok && accepted.next.status).toBe('confirmed')

    const rejected = applyAppointmentCommand(offered.next, { t: 'appt.reject' }, 'patient', guards())
    expect(rejected.ok && rejected.next.status).toBe('requested')

    const confirmedFromRequested = applyAppointmentCommand(
      requested(),
      { t: 'appt.confirm', slot },
      'practice',
      guards()
    )
    expect(confirmedFromRequested.ok && confirmedFromRequested.next.status).toBe('confirmed')

    const confirmedFromOffered = applyAppointmentCommand(
      offered.next,
      { t: 'appt.confirm', slot },
      'practice',
      guards()
    )
    expect(confirmedFromOffered.ok && confirmedFromOffered.next.status).toBe('confirmed')

    const declined = applyAppointmentCommand(
      requested(),
      { t: 'appt.decline', code: 'unavailable', text: 'No slot' },
      'practice',
      guards()
    )
    expect(declined.ok && declined.next.status).toBe('declined')

    if (!accepted.ok) {
      return
    }
    const rescheduled = applyAppointmentCommand(
      accepted.next,
      { t: 'appt.reschedule', reason: 'Away' },
      'patient',
      guards()
    )
    expect(rescheduled.ok && rescheduled.next.status).toBe('reschedule_requested')
    if (!rescheduled.ok) {
      return
    }

    const kept = applyAppointmentCommand(
      rescheduled.next,
      { t: 'appt.decline', code: 'keep', text: 'Keep' },
      'practice',
      guards()
    )
    expect(kept.ok && kept.next.status).toBe('confirmed')

    const offeredFromReschedule = applyAppointmentCommand(rescheduled.next, offer, 'practice', guards())
    expect(offeredFromReschedule.ok && offeredFromReschedule.next.status).toBe('offered')
    if (!offeredFromReschedule.ok) {
      return
    }
    const rejectedKeep = applyAppointmentCommand(
      offeredFromReschedule.next,
      { t: 'appt.reject' },
      'patient',
      guards()
    )
    expect(rejectedKeep.ok && rejectedKeep.next.status).toBe('confirmed')

    const confirmedFromReschedule = applyAppointmentCommand(
      rescheduled.next,
      { t: 'appt.confirm', slot },
      'practice',
      guards()
    )
    expect(confirmedFromReschedule.ok && confirmedFromReschedule.next.status).toBe('confirmed')

    const offeredFromConfirmed = applyAppointmentCommand(accepted.next, offer, 'practice', guards())
    expect(offeredFromConfirmed.ok && offeredFromConfirmed.next.status).toBe('offered')

    const reconfirmed = applyAppointmentCommand(
      accepted.next,
      { t: 'appt.confirm', slot },
      'practice',
      guards()
    )
    expect(reconfirmed.ok && reconfirmed.next.status).toBe('confirmed')

    const reminded = applyAppointmentCommand(accepted.next, { t: 'appt.remind' }, 'practice', guards())
    expect(reminded.ok && reminded.next.status).toBe('confirmed')

    const cancelled = applyAppointmentCommand(accepted.next, { t: 'appt.cancel' }, 'practice', guards())
    expect(cancelled.ok && cancelled.next.status).toBe('cancelled')

    const completed = applyAppointmentCommand(accepted.next, { t: 'appt.complete' }, 'practice', guards(later))
    expect(completed.ok && completed.next.status).toBe('completed')

    const noShow = applyAppointmentCommand(accepted.next, { t: 'appt.no_show' }, 'practice', guards(later))
    expect(noShow.ok && noShow.next.status).toBe('no_show')

    const elapsed = applyAppointmentCommand(accepted.next, { t: 'appt.elapse' }, 'timer', guards(later))
    expect(elapsed.ok && elapsed.next.status).toBe('elapsed')
    if (!elapsed.ok) {
      return
    }
    const completedElapsed = applyAppointmentCommand(elapsed.next, { t: 'appt.complete' }, 'practice', guards(later))
    expect(completedElapsed.ok && completedElapsed.next.status).toBe('completed')
    const noShowElapsed = applyAppointmentCommand(elapsed.next, { t: 'appt.no_show' }, 'practice', guards(later))
    expect(noShowElapsed.ok && noShowElapsed.next.status).toBe('no_show')

    const closeAt = later + 7 * 24 * 60 * 60 * 1000
    const closed = applyAppointmentCommand(elapsed.next, { t: 'appt.close' }, 'timer', guards(closeAt))
    expect(closed.ok && closed.next.status).toBe('closed')

    const expireAt = now + 7 * 24 * 60 * 60 * 1000
    const expiredRequest = applyAppointmentCommand(requested(), { t: 'appt.expire' }, 'timer', guards(expireAt))
    expect(expiredRequest.ok && expiredRequest.next.status).toBe('expired')

    const expiredOffer = applyAppointmentCommand(
      offered.next,
      { t: 'appt.expire' },
      'timer',
      guards(now + 48 * 60 * 60 * 1000)
    )
    expect(expiredOffer.ok && expiredOffer.next.status).toBe('expired')
  })

  it('parses unpadded appointment instants', () => {
    expect(parseAppointmentInstant('2026-12-30T9:00:00')).toBe(Date.parse('2026-12-30T09:00:00'))
  })
})
