const patientRequestStatusValues = [
  'requested',
  'inProgress',
  'confirmed',
  'ready',
  'completed',
  'cancelled',
  'offered',
  'reschedule_requested',
  'elapsed',
  'declined',
  'no_show',
  'expired',
  'closed',
] as const
export type PatientRequestStatus = (typeof patientRequestStatusValues)[number]
const allowedPatientRequestStatusValues: ReadonlySet<string> = new Set(
  patientRequestStatusValues
)
function isPatientRequestStatusValue(
  value: unknown
): value is PatientRequestStatus {
  if (typeof value !== 'string') {
    return false
  }
  return allowedPatientRequestStatusValues.has(value)
}
export const PatientRequestStatusUtils = {
  array: patientRequestStatusValues,
  set: allowedPatientRequestStatusValues,
  typeCheck: isPatientRequestStatusValue,
}
