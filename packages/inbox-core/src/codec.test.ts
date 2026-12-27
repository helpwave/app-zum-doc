import { inboxEncryptedMessageFromJson, inboxEncryptedMessageToJson } from "./index"

const message = {
  version: 1,
  encryption: {
    algorithm: "HPKE-X25519-HKDF-SHA256-AES256GCM",
    keyId: "abc123",
    encapsulatedKey: Uint8Array.from({ length: 32 }, (_, index) => index),
  },
  cipherText: Uint8Array.from({ length: 20 }, (_, index) => index + 1),
}

describe("inbox encrypted message codec", () => {
  it("round-trips encrypted messages through JSON", () => {
    const json = inboxEncryptedMessageToJson(message)
    const restored = inboxEncryptedMessageFromJson(json)

    expect(restored.encryption.encapsulatedKey).toEqual(message.encryption.encapsulatedKey)
    expect(restored.cipherText).toEqual(message.cipherText)
    expect(json.encryption.encapsulatedKey).toBe("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=")
  })

  it("rejects unsupported versions", () => {
    const json = inboxEncryptedMessageToJson(message)

    expect(() => inboxEncryptedMessageFromJson({ ...json, version: 2 })).toThrow()
  })
})
