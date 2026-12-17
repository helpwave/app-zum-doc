import { decodeBase64, encodeBase64 } from "@app-zum-doc/inbox-core"
import {
  INBOX_ENCRYPTION_ALGORITHM,
  INBOX_MESSAGE_VERSION,
  type InboxEncryptedMessage,
  type InboxMessageCrypto,
} from "@app-zum-doc/inbox-core"
import { requireNativeModule } from "expo-modules-core"

type NativeSeal = {
  encapsulatedKey: string
  cipherText: string
}

type InboxNative = {
  createKeyPair(): Promise<string>
  getPublicKey(): Promise<string | null>
  deleteKeyPair(): Promise<boolean>
  encrypt(message: string, publicKey: string): Promise<NativeSeal>
  decrypt(encapsulatedKey: string, cipherText: string): Promise<string>
}

const native = requireNativeModule<InboxNative>("InboxCrypto")

export const inboxMessageCrypto: InboxMessageCrypto = {
  async encrypt(input) {
    const sealed = await native.encrypt(encodeBase64(input.message), encodeBase64(input.publicKey))
    return {
      version: INBOX_MESSAGE_VERSION,
      encryption: {
        algorithm: INBOX_ENCRYPTION_ALGORITHM,
        keyId: input.keyId,
        encapsulatedKey: decodeBase64(sealed.encapsulatedKey),
      },
      cipherText: decodeBase64(sealed.cipherText),
    }
  },
  async createKeyPair() {
    return decodeBase64(await native.createKeyPair())
  },
  async getPublicKey() {
    const value = await native.getPublicKey()
    return value === null ? null : decodeBase64(value)
  },
  async deleteKeyPair() {
    return native.deleteKeyPair()
  },
  async decode(message: InboxEncryptedMessage) {
    return native.decrypt(encodeBase64(message.encryption.encapsulatedKey), encodeBase64(message.cipherText))
  },
}
