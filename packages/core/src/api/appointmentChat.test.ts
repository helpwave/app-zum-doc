import {
  appointmentChatCommandName,
  appointmentChatDetail,
  appointmentRequestEnvelopeOf,
  isAppointmentChatPreview,
} from './appointmentChat'

describe('appointment chat cards', () => {
  test('maps command types to chat update names', () => {
    expect(appointmentChatCommandName({ t: 'appt.request', reason: 'Check-up', kind: 'checkup' })).toBe('request')
    expect(appointmentChatCommandName('appt.offer')).toBe('offer')
    expect(appointmentChatCommandName('no_show')).toBe('no_show')
    expect(appointmentChatCommandName('hello')).toBe('other')
  })

  test('reads the human detail from a command', () => {
    expect(appointmentChatDetail({ t: 'appt.request', reason: ' Annual check-up ', kind: 'checkup' })).toBe('Annual check-up')
    expect(appointmentChatDetail({ t: 'appt.decline', code: 'full', text: 'No slots left' })).toBe('No slots left')
    expect(appointmentChatDetail({ t: 'appt.complete' })).toBe('')
  })

  test('detects appointment previews and pending request payloads', () => {
    expect(isAppointmentChatPreview('appt.confirm')).toBe(true)
    expect(isAppointmentChatPreview('request')).toBe(true)
    expect(isAppointmentChatPreview('See you tomorrow')).toBe(false)
    expect(appointmentRequestEnvelopeOf(JSON.stringify({
      requestType: 'appointment',
      requestId: 'req-1',
      command: { t: 'appt.cancel' },
    }))).toEqual({
      requestId: 'req-1',
      requestType: 'appointment',
      command: { t: 'appt.cancel' },
    })
  })
})
