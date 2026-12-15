import { drizzle, type ExpoSQLiteDatabase } from "drizzle-orm/expo-sqlite"
import { openDatabaseAsync } from "expo-sqlite"
import { Platform } from "react-native"
import { databasePassword } from "@/lib/database/preferences"
import * as schema from "@/lib/database/schema"

export type AppDatabase = ExpoSQLiteDatabase<typeof schema>

let databasePromise: Promise<AppDatabase> | null = null

export function getDatabase(): Promise<AppDatabase> {
  databasePromise ??= openAppDatabase()
  return databasePromise
}

async function openAppDatabase(): Promise<AppDatabase> {
  const password = await databasePassword()
  const sqlite = await openDatabaseAsync("app-zum-doc.db")
  if (Platform.OS === "ios" || Platform.OS === "android") {
    await sqlite.execAsync(`PRAGMA key = '${password}'`)
  }
  await sqlite.execAsync(`
    CREATE TABLE IF NOT EXISTS stored_records (
      key TEXT PRIMARY KEY NOT NULL,
      value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS doctor_communication_requests (
      id TEXT PRIMARY KEY NOT NULL,
      doctor_id TEXT NOT NULL,
      requested_at TEXT NOT NULL
    )
  `)
  return drizzle(sqlite, { schema })
}
