const groupAcknowledgementStatusValues = [
  'processed',
  'read',
  'received',
  'not-received',
] as const
export type GroupAcknowledgementStatus = (typeof groupAcknowledgementStatusValues)[number]
const allowedGroupAcknowledgementStatusValues: ReadonlySet<string> = new Set(groupAcknowledgementStatusValues)
function isGroupAcknowledgementStatusValue(value: unknown): value is GroupAcknowledgementStatus {
  if (typeof value !== 'string') {
    return false
  }
  return allowedGroupAcknowledgementStatusValues.has(value)
}
export const GroupAcknowledgementStatusUtils = {
  array: groupAcknowledgementStatusValues,
  set: allowedGroupAcknowledgementStatusValues,
  typeCheck: isGroupAcknowledgementStatusValue,
}
