import { isAppointmentCommand } from './appointmentWorkflow'

export type AppointmentChatCommandName =
  | 'request'
  | 'offer'
  | 'accept'
  | 'reject'
  | 'confirm'
  | 'decline'
  | 'reschedule'
  | 'cancel'
  | 'remind'
  | 'elapse'
  | 'complete'
  | 'no_show'
  | 'close'
  | 'expire'
  | 'conflict'
  | 'other'

export type AppointmentRequestEnvelope = {
  requestId: string,
  requestType?: string,
  command: unknown,
}

const appointmentChatCommandNames: ReadonlySet<string> = new Set([
  'request',
  'offer',
  'accept',
  'reject',
  'confirm',
  'decline',
  'reschedule',
  'cancel',
  'remind',
  'elapse',
  'complete',
  'no_show',
  'close',
  'expire',
  'conflict',
])

export function appointmentCommandTypeOf(value: unknown): string | null {
  if (typeof value === 'string') {
    if (value.startsWith('appt.')) {
      return value
    }
    if (appointmentChatCommandNames.has(value)) {
      return `appt.${value}`
    }
    return null
  }
  if (isAppointmentCommand(value)) {
    return value.t
  }
  if (value != null && typeof value === 'object' && 't' in value) {
    const type = (value as { t: unknown }).t
    if (typeof type === 'string' && type.startsWith('appt.')) {
      return type
    }
  }
  return null
}

export function appointmentChatCommandName(value: unknown): AppointmentChatCommandName {
  const type = appointmentCommandTypeOf(value)
  if (type == null) {
    return 'other'
  }
  const name = type.startsWith('appt.') ? type.slice('appt.'.length) : type
  if (appointmentChatCommandNames.has(name)) {
    return name as AppointmentChatCommandName
  }
  return 'other'
}

export function isAppointmentChatPreview(preview: string): boolean {
  return preview === 'request' || appointmentCommandTypeOf(preview) != null
}

export function appointmentChatDetail(command: unknown): string {
  if (command == null || typeof command !== 'object') {
    return ''
  }
  const record = command as Record<string, unknown>
  for (const key of ['reason', 'note', 'text'] as const) {
    const value = record[key]
    if (typeof value === 'string' && value.trim().length > 0) {
      return value.trim()
    }
  }
  return ''
}

export function appointmentRequestEnvelopeOf(value: unknown): AppointmentRequestEnvelope | null {
  const parsed = parseUnknownJson(value)
  if (parsed == null || typeof parsed !== 'object') {
    return null
  }
  const record = parsed as Record<string, unknown>
  if (typeof record['requestId'] !== 'string' || record['requestId'].length === 0) {
    return null
  }
  if (record['command'] == null) {
    return null
  }
  return {
    requestId: record['requestId'],
    requestType: typeof record['requestType'] === 'string' ? record['requestType'] : undefined,
    command: record['command'],
  }
}

function parseUnknownJson(value: unknown): unknown {
  if (typeof value !== 'string') {
    return value
  }
  const trimmed = value.trim()
  if (!trimmed.startsWith('{')) {
    return value
  }
  try {
    return JSON.parse(trimmed) as unknown
  } catch {
    return value
  }
}
