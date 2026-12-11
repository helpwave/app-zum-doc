import type { HighConfidentialityStore, OfficeStores } from "@app-zum-doc/openmls-typescript-wrapper"
import { Platform } from "react-native"
import { createDataStore } from "@/lib/database/data-store"
import { decodeBase64, encodeBase64 } from "@/lib/mls/bytes"

const INDEX_KEY = "azd.mls.index"
const WEB_KEY = "azd.mls.secrets"
const CHUNK = 1800

function exclusive(): <T>(job: () => Promise<T>) => Promise<T> {
  let chain = Promise.resolve()
  return (job) => {
    const run = chain.then(job, job)
    chain = run.then(() => undefined, () => undefined)
    return run
  }
}

function itemKey(key: string): string {
  return `azd.mls.${key.replaceAll("/", ".")}`
}

function parseKeys(value: string): string[] {
  const parsed: unknown = JSON.parse(value)
  if (!Array.isArray(parsed) || parsed.some((key) => typeof key !== "string")) {
    return []
  }
  return parsed
}

function createWebSecretStore(): HighConfidentialityStore {
  const run = exclusive()
  const read = (): Record<string, string> => {
    const raw = globalThis.localStorage?.getItem(WEB_KEY)
    if (!raw) {
      return {}
    }
    const parsed: unknown = JSON.parse(raw)
    if (parsed === null || typeof parsed !== "object") {
      return {}
    }
    return Object.fromEntries(Object.entries(parsed).filter((entry): entry is [string, string] => typeof entry[1] === "string"))
  }
  const write = (record: Record<string, string>) => {
    globalThis.localStorage?.setItem(WEB_KEY, JSON.stringify(record))
  }
  return {
    get(key) {
      return run(async () => {
        const value = read()[key]
        return value === undefined ? null : decodeBase64(value)
      })
    },
    put(key, value) {
      return run(async () => {
        const record = read()
        record[key] = encodeBase64(value)
        write(record)
      })
    },
    delete(key) {
      return run(async () => {
        const record = read()
        delete record[key]
        write(record)
      })
    },
    list(prefix) {
      return run(async () => Object.keys(read()).filter((key) => key.startsWith(prefix)))
    },
  }
}

function createSecureStore(): HighConfidentialityStore {
  const run = exclusive()
  const module = import("expo-secure-store")
  const options = Platform.OS === "ios"
    ? module.then((SecureStore) => ({ keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY }))
    : Promise.resolve(undefined)

  const readText = async (key: string): Promise<string | null> => {
    const SecureStore = await module
    const access = await options
    const countText = await SecureStore.getItemAsync(`${key}.count`, access)
    if (countText === null) {
      return null
    }
    const count = Number(countText)
    if (!Number.isInteger(count) || count < 1) {
      return null
    }
    let value = ""
    for (let index = 0; index < count; index += 1) {
      const chunk = await SecureStore.getItemAsync(`${key}.${index}`, access)
      if (chunk === null) {
        return null
      }
      value += chunk
    }
    return value
  }

  const writeText = async (key: string, value: string): Promise<void> => {
    const SecureStore = await module
    const access = await options
    const previous = await SecureStore.getItemAsync(`${key}.count`, access)
    const chunks: string[] = []
    for (let index = 0; index < value.length; index += CHUNK) {
      chunks.push(value.slice(index, index + CHUNK))
    }
    if (chunks.length === 0) {
      chunks.push("")
    }
    await SecureStore.setItemAsync(`${key}.count`, String(chunks.length), access)
    for (let index = 0; index < chunks.length; index += 1) {
      await SecureStore.setItemAsync(`${key}.${index}`, chunks[index] ?? "", access)
    }
    const previousCount = previous === null ? 0 : Number(previous)
    for (let index = chunks.length; index < previousCount; index += 1) {
      await SecureStore.deleteItemAsync(`${key}.${index}`, access)
    }
  }

  const deleteText = async (key: string): Promise<void> => {
    const SecureStore = await module
    const access = await options
    const previous = await SecureStore.getItemAsync(`${key}.count`, access)
    const previousCount = previous === null ? 0 : Number(previous)
    await SecureStore.deleteItemAsync(`${key}.count`, access)
    for (let index = 0; index < previousCount; index += 1) {
      await SecureStore.deleteItemAsync(`${key}.${index}`, access)
    }
  }

  const readIndex = async (): Promise<string[]> => {
    const raw = await readText(INDEX_KEY)
    return raw === null ? [] : parseKeys(raw)
  }

  return {
    get(key) {
      return run(async () => {
        const value = await readText(itemKey(key))
        return value === null ? null : decodeBase64(value)
      })
    },
    put(key, value) {
      return run(async () => {
        await writeText(itemKey(key), encodeBase64(value))
        const keys = await readIndex()
        if (!keys.includes(key)) {
          keys.push(key)
          await writeText(INDEX_KEY, JSON.stringify(keys))
        }
      })
    },
    delete(key) {
      return run(async () => {
        await deleteText(itemKey(key))
        const keys = (await readIndex()).filter((stored) => stored !== key)
        await writeText(INDEX_KEY, JSON.stringify(keys))
      })
    },
    list(prefix) {
      return run(async () => (await readIndex()).filter((key) => key.startsWith(prefix)))
    },
  }
}

export function createPlatformStores(): OfficeStores {
  const secrets = Platform.OS === "ios" || Platform.OS === "android"
    ? createSecureStore()
    : createWebSecretStore()
  return {
    data: createDataStore(),
    secrets,
  }
}
