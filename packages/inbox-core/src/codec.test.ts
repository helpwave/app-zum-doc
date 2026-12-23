import assert from "node:assert/strict"
import { inboxEncryptedMessageFromJson, inboxEncryptedMessageToJson } from "./index.ts"

const message = {
  version: 1,
  encryption: {
    algorithm: "HPKE-X25519-HKDF-SHA256-AES256GCM",
    keyId: "abc123",
    encapsulatedKey: Uint8Array.from({ length: 32 }, (_, index) => index),
  },
  cipherText: Uint8Array.from({ length: 20 }, (_, index) => index + 1),
}

const json = inboxEncryptedMessageToJson(message)
const restored = inboxEncryptedMessageFromJson(json)
assert.deepEqual(restored.encryption.encapsulatedKey, message.encryption.encapsulatedKey)
assert.deepEqual(restored.cipherText, message.cipherText)
assert.equal(json.encryption.encapsulatedKey, "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=")
assert.throws(() => inboxEncryptedMessageFromJson({ ...json, version: 2 }))
