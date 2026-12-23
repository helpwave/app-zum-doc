import {
  INBOX_ENCRYPTION_ALGORITHM,
  INBOX_KEY_NAME,
  INBOX_MESSAGE_VERSION,
  type InboxEncryptedMessage,
  type InboxMessageCrypto,
} from "@app-zum-doc/inbox-core"
import { openMessage, sealMessage } from "./hpke"

type StoredKey = {
  privateKey: CryptoKey
  publicKey: CryptoKey
}

const STORE = "keys"

export const webInboxMessageCrypto: InboxMessageCrypto = {
  async encrypt(input) {
    if (input.publicKey.length !== 32) {
      throw new Error("inbox public key must be 32 bytes")
    }
    const sealed = await sealMessage(input.message, input.publicKey)
    return {
      version: INBOX_MESSAGE_VERSION,
      encryption: {
        algorithm: INBOX_ENCRYPTION_ALGORITHM,
        keyId: input.keyId,
        encapsulatedKey: sealed.encapsulatedKey,
      },
      cipherText: sealed.cipherText,
    }
  },
  async createKeyPair() {
    const generated = await crypto.subtle.generateKey({ name: "X25519" }, false, ["deriveBits"])
    if (!("privateKey" in generated) || !("publicKey" in generated)) {
      throw new Error("inbox key pair is invalid")
    }
    await writeKey({ privateKey: generated.privateKey, publicKey: generated.publicKey })
    return new Uint8Array(await crypto.subtle.exportKey("raw", generated.publicKey))
  },
  async getPublicKey() {
    const stored = await readKey()
    if (stored === null) {
      return null
    }
    return new Uint8Array(await crypto.subtle.exportKey("raw", stored.publicKey))
  },
  async deleteKeyPair() {
    const existing = await readKey()
    await deleteKey()
    return existing !== null
  },
  async decode(message: InboxEncryptedMessage) {
    const stored = await readKey()
    if (stored === null) {
      throw new Error("inbox key pair was not found")
    }
    const publicKey = new Uint8Array(await crypto.subtle.exportKey("raw", stored.publicKey))
    const plain = await openMessage(stored.privateKey, publicKey, message.encryption.encapsulatedKey, message.cipherText)
    return new TextDecoder("utf-8", { fatal: true }).decode(plain)
  },
}

async function writeKey(stored: StoredKey): Promise<void> {
  const database = await openDatabase()
  await request(database.transaction(STORE, "readwrite").objectStore(STORE).put(stored, INBOX_KEY_NAME))
  database.close()
}

async function readKey(): Promise<StoredKey | null> {
  const database = await openDatabase()
  const stored = await request<StoredKey | undefined>(database.transaction(STORE).objectStore(STORE).get(INBOX_KEY_NAME))
  database.close()
  return stored ?? null
}

async function deleteKey(): Promise<void> {
  const database = await openDatabase()
  await request(database.transaction(STORE, "readwrite").objectStore(STORE).delete(INBOX_KEY_NAME))
  database.close()
}

function openDatabase(): Promise<IDBDatabase> {
  if (typeof indexedDB === "undefined") {
    throw new Error("inbox key storage is unavailable")
  }
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(INBOX_KEY_NAME, 1)
    request.onupgradeneeded = () => {
      if (!request.result.objectStoreNames.contains(STORE)) {
        request.result.createObjectStore(STORE)
      }
    }
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error ?? new Error("inbox key storage is unavailable"))
  })
}

function request<T>(operation: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    operation.onsuccess = () => resolve(operation.result)
    operation.onerror = () => reject(operation.error ?? new Error("inbox key storage is unavailable"))
  })
}
