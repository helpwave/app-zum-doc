const acknowledgementStatusValues = [
  'processed',
  'read',
  'received',
  'received-failed',
  'processing-failed',
] as const
export type AcknowledgementStatus = (typeof acknowledgementStatusValues)[number]
const allowedAcknowledgementStatusValues: ReadonlySet<string> = new Set(acknowledgementStatusValues)
function isAcknowledgementStatusValue(value: unknown): value is AcknowledgementStatus {
  if (typeof value !== 'string') {
    return false
  }
  return allowedAcknowledgementStatusValues.has(value)
}
export const AcknowledgementStatusUtils = {
  array: acknowledgementStatusValues,
  set: allowedAcknowledgementStatusValues,
  typeCheck: isAcknowledgementStatusValue,
}
