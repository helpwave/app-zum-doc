const appointmentRequestStatusValues = [
  'requested',
  'offered',
  'confirmed',
  'reschedule_requested',
  'elapsed',
  'declined',
  'cancelled',
  'completed',
  'no_show',
  'expired',
  'closed',
] as const
export type AppointmentRequestStatus = (typeof appointmentRequestStatusValues)[number]
const allowedAppointmentRequestStatusValues: ReadonlySet<string> = new Set(
  appointmentRequestStatusValues
)
function isAppointmentRequestStatusValue(
  value: unknown
): value is AppointmentRequestStatus {
  if (typeof value !== 'string') {
    return false
  }
  return allowedAppointmentRequestStatusValues.has(value)
}
export const AppointmentRequestStatusUtils = {
  array: appointmentRequestStatusValues,
  set: allowedAppointmentRequestStatusValues,
  typeCheck: isAppointmentRequestStatusValue,
}

export const appointmentTerminalStatuses: ReadonlySet<AppointmentRequestStatus> = new Set([
  'declined',
  'cancelled',
  'completed',
  'no_show',
  'expired',
  'closed',
])

export function isOpenAppointmentStatus(
  status: AppointmentRequestStatus
): boolean {
  return !appointmentTerminalStatuses.has(status)
}
