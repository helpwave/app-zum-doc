import type { DataStore, OfficeStores, StorageProvider } from "@app-zum-doc/message-layer-security-core"

export type RecordRows = {
  get(key: string): Promise<string | null>
  put(key: string, value: string): Promise<void>
  delete(key: string): Promise<void>
  list(prefix: string): Promise<string[]>
}

export function createRecordDataStore(rows: RecordRows): DataStore {
  return {
    async get(key) {
      const value = await rows.get(key)
      return value === null ? null : decodeBase64(value)
    },
    async put(key, value) {
      await rows.put(key, encodeBase64(value))
    },
    async delete(key) {
      await rows.delete(key)
    },
    async list(prefix) {
      return rows.list(prefix)
    },
  }
}

export function createPlatformStores(data: DataStore): OfficeStores {
  return {
    data,
    secrets: data,
  }
}

export function createMemoryStore(): StorageProvider {
  const records = new Map<string, Uint8Array>()
  return {
    async get(key) {
      const value = records.get(key)
      return value === undefined ? null : value.slice()
    },
    async put(key, value) {
      records.set(key, value.slice())
    },
    async delete(key) {
      records.delete(key)
    },
    async list(prefix) {
      return [...records.keys()].filter((key) => key.startsWith(prefix)).sort()
    },
  }
}

function encodeBase64(value: Uint8Array): string {
  let text = ""
  for (const byte of value) {
    text += String.fromCharCode(byte)
  }
  return btoa(text)
}

function decodeBase64(value: string): Uint8Array {
  const text = atob(value)
  const bytes = new Uint8Array(text.length)
  for (let index = 0; index < text.length; index += 1) {
    bytes[index] = text.charCodeAt(index)
  }
  return bytes
}
