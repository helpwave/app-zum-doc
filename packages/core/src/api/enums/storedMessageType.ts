const storedMessageTypeValues = [
  'text',
  'file',
  'image',
  'request',
  'acknowledgement',
] as const
export type StoredMessageType = (typeof storedMessageTypeValues)[number]
const allowedStoredMessageTypeValues: ReadonlySet<string> = new Set(storedMessageTypeValues)
function isStoredMessageTypeValue(value: unknown): value is StoredMessageType {
  if (typeof value !== 'string') {
    return false
  }
  return allowedStoredMessageTypeValues.has(value)
}
export const StoredMessageTypeUtils = {
  array: storedMessageTypeValues,
  set: allowedStoredMessageTypeValues,
  typeCheck: isStoredMessageTypeValue,
}
