export const INBOX_MESSAGE_VERSION = 1
export const INBOX_ENCRYPTION_ALGORITHM = "HPKE-X25519-HKDF-SHA256-AES256GCM"
export const INBOX_KEY_NAME = "inbox-keypair"

const MAX_CIPHER_BYTES = 131072

export type InboxEncryptedMessage = {
  version: number
  encryption: {
    algorithm: string
    keyId: string
    encapsulatedKey: Uint8Array
  }
  cipherText: Uint8Array
}

export type InboxEncryptedMessageJson = {
  version: number
  encryption: {
    algorithm: string
    keyId: string
    encapsulatedKey: string
  }
  cipherText: string
}

export type InboxEncryptInput = {
  message: Uint8Array
  publicKey: Uint8Array
  keyId: string
}

export type InboxMessageCrypto = {
  encrypt(input: InboxEncryptInput): Promise<InboxEncryptedMessage>
  createKeyPair(): Promise<Uint8Array>
  getPublicKey(): Promise<Uint8Array | null>
  deleteKeyPair(): Promise<boolean>
  decode(message: InboxEncryptedMessage): Promise<string>
}

export function inboxEncryptedMessageToJson(message: InboxEncryptedMessage): InboxEncryptedMessageJson {
  assertInboxEncryptedMessage(message)
  return {
    version: message.version,
    encryption: {
      algorithm: message.encryption.algorithm,
      keyId: message.encryption.keyId,
      encapsulatedKey: encodeBase64(message.encryption.encapsulatedKey),
    },
    cipherText: encodeBase64(message.cipherText),
  }
}

export function inboxEncryptedMessageFromJson(value: unknown): InboxEncryptedMessage {
  if (!isRecord(value) || !isRecord(value.encryption)) {
    throw new Error("inbox message is invalid")
  }
  const message: InboxEncryptedMessage = {
    version: typeof value.version === "number" ? value.version : Number.NaN,
    encryption: {
      algorithm: typeof value.encryption.algorithm === "string" ? value.encryption.algorithm : "",
      keyId: typeof value.encryption.keyId === "string" ? value.encryption.keyId : "",
      encapsulatedKey: decodeBase64(typeof value.encryption.encapsulatedKey === "string" ? value.encryption.encapsulatedKey : ""),
    },
    cipherText: decodeBase64(typeof value.cipherText === "string" ? value.cipherText : ""),
  }
  assertInboxEncryptedMessage(message)
  return message
}

export function assertInboxEncryptedMessage(message: InboxEncryptedMessage): void {
  if (message.version !== INBOX_MESSAGE_VERSION) {
    throw new Error("inbox message version is invalid")
  }
  if (message.encryption.algorithm !== INBOX_ENCRYPTION_ALGORITHM) {
    throw new Error("inbox message algorithm is invalid")
  }
  if (!validKeyId(message.encryption.keyId)) {
    throw new Error("inbox message key id is invalid")
  }
  if (message.encryption.encapsulatedKey.length !== 32) {
    throw new Error("inbox message key is invalid")
  }
  if (message.cipherText.length < 16 || message.cipherText.length > MAX_CIPHER_BYTES) {
    throw new Error("inbox message ciphertext is invalid")
  }
}

export function encodeBase64(bytes: Uint8Array): string {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
  let output = ""
  for (let index = 0; index < bytes.length; index += 3) {
    const first = bytes[index] ?? 0
    const second = bytes[index + 1] ?? 0
    const third = bytes[index + 2] ?? 0
    const chunk = (first << 16) | (second << 8) | third
    output += alphabet[(chunk >> 18) & 63]
    output += alphabet[(chunk >> 12) & 63]
    output += index + 1 < bytes.length ? alphabet[(chunk >> 6) & 63] : "="
    output += index + 2 < bytes.length ? alphabet[chunk & 63] : "="
  }
  return output
}

export function decodeBase64(value: string): Uint8Array {
  const trimmed = value.trim()
  if (trimmed.length === 0 || trimmed.length % 4 !== 0 || /[^A-Za-z0-9+/=]/.test(trimmed)) {
    throw new Error("inbox message encoding is invalid")
  }
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
  const bytes: number[] = []
  for (let index = 0; index < trimmed.length; index += 4) {
    const chunk = trimmed.slice(index, index + 4)
    const values = chunk.split("").map((character) => (character === "=" ? 0 : alphabet.indexOf(character)))
    if (values.some((item) => item < 0)) {
      throw new Error("inbox message encoding is invalid")
    }
    bytes.push((values[0]! << 2) | (values[1]! >> 4))
    if (chunk[2] !== "=") {
      bytes.push(((values[1]! & 15) << 4) | (values[2]! >> 2))
    }
    if (chunk[3] !== "=") {
      bytes.push(((values[2]! & 3) << 6) | values[3]!)
    }
  }
  return Uint8Array.from(bytes)
}

function validKeyId(value: string): boolean {
  return /^[A-Za-z0-9](?:[A-Za-z0-9_-]{0,78}[A-Za-z0-9])?$/.test(value) || /^[A-Za-z0-9]$/.test(value)
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null
}
