const memberAcknowledgementStatusValues = [
  'processed',
  'read',
  'received',
  'receiving-failed',
  'processing-failed',
] as const
export type MemberAcknowledgementStatus = (typeof memberAcknowledgementStatusValues)[number]
const allowedMemberAcknowledgementStatusValues: ReadonlySet<string> = new Set(memberAcknowledgementStatusValues)
function isMemberAcknowledgementStatusValue(value: unknown): value is MemberAcknowledgementStatus {
  if (typeof value !== 'string') {
    return false
  }
  return allowedMemberAcknowledgementStatusValues.has(value)
}
export const MemberAcknowledgementStatusUtils = {
  array: memberAcknowledgementStatusValues,
  set: allowedMemberAcknowledgementStatusValues,
  typeCheck: isMemberAcknowledgementStatusValue,
}
