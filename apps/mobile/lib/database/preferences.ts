import { randomBytes } from "@noble/hashes/utils.js"
import { Platform } from "react-native"
import { hex } from "@/lib/mls/bytes"

const PASSWORD_KEY = "databasePassword"
const PREFERENCE_NAME = "app_zum_doc"

export async function databasePassword(): Promise<string> {
  if (Platform.OS === "web") {
    return webPassword()
  }
  const SecureStore = await import("expo-secure-store")
  const options = Platform.OS === "ios"
    ? {
      keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY,
      keychainService: PREFERENCE_NAME,
    }
    : { keychainService: PREFERENCE_NAME }
  const existing = await SecureStore.getItemAsync(PASSWORD_KEY, options)
  if (existing !== null && /^[0-9a-f]+$/.test(existing)) {
    return existing
  }
  const migrated = await readLegacyPassword()
  const password = migrated ?? hex(randomBytes(32))
  await SecureStore.setItemAsync(PASSWORD_KEY, password, options)
  return password
}

function webPassword(): string {
  const existing = globalThis.localStorage?.getItem(PASSWORD_KEY)
  if (existing !== undefined && existing !== null && /^[0-9a-f]+$/.test(existing)) {
    return existing
  }
  const created = hex(randomBytes(32))
  globalThis.localStorage?.setItem(PASSWORD_KEY, created)
  return created
}

async function readLegacyPassword(): Promise<string | null> {
  try {
    const preferences = (await import("react-native-default-preference")).default
    if (Platform.OS === "android") {
      await preferences.setName(PREFERENCE_NAME)
    }
    const value = await preferences.get(PASSWORD_KEY)
    if (value === undefined || value === null || !/^[0-9a-f]+$/.test(value)) {
      return null
    }
    await preferences.clear(PASSWORD_KEY)
    return value
  } catch {
    return null
  }
}
