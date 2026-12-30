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
  const outgoingColumns = await sqlite.getAllAsync<{ name: string }>("PRAGMA table_info(outgoing_messages)")
  if (outgoingColumns.length > 0 && !outgoingColumns.some((column) => column.name === "group_id")) {
    await sqlite.execAsync("DROP TABLE outgoing_messages")
  }
  const metadataColumns = await sqlite.getAllAsync<{ name: string }>("PRAGMA table_info(messages_metadata)")
  if (metadataColumns.some((column) => column.name === "status")) {
    await sqlite.execAsync("ALTER TABLE messages_metadata DROP COLUMN status")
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
    );
    CREATE TABLE IF NOT EXISTS patient_profiles (
      id TEXT PRIMARY KEY NOT NULL,
      body TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS patient_medications (
      id TEXT PRIMARY KEY NOT NULL,
      body TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS saved_doctors (
      id TEXT PRIMARY KEY NOT NULL
    );
    CREATE TABLE IF NOT EXISTS patient_requests (
      id TEXT PRIMARY KEY NOT NULL,
      kind TEXT NOT NULL,
      body TEXT NOT NULL,
      created_at INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS conversations (
      id TEXT PRIMARY KEY NOT NULL,
      position INTEGER NOT NULL,
      body TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS conversation_messages (
      conversation_id TEXT PRIMARY KEY NOT NULL,
      body TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS outgoing_messages (
      id TEXT PRIMARY KEY NOT NULL,
      conversation_id TEXT NOT NULL,
      group_id TEXT NOT NULL,
      type TEXT NOT NULL,
      payload TEXT NOT NULL,
      cipher TEXT NOT NULL,
      created_at INTEGER NOT NULL,
      state TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS messages_metadata (
      group_id TEXT NOT NULL,
      sequence_number INTEGER NOT NULL,
      epoch INTEGER NOT NULL,
      server_received_at INTEGER NOT NULL,
      received_at INTEGER NOT NULL,
      send_at INTEGER NOT NULL,
      sender_id TEXT NOT NULL,
      type TEXT NOT NULL,
      PRIMARY KEY (group_id, sequence_number)
    );
    CREATE TABLE IF NOT EXISTS acknowledgement_messages (
      group_id TEXT NOT NULL,
      sequence_number INTEGER NOT NULL,
      acknowledged_from INTEGER NOT NULL,
      acknowledged_until INTEGER NOT NULL,
      user_id TEXT NOT NULL,
      status TEXT NOT NULL,
      PRIMARY KEY (group_id, sequence_number)
    );
    CREATE TABLE IF NOT EXISTS text_messages (
      group_id TEXT NOT NULL,
      sequence_number INTEGER NOT NULL,
      text TEXT NOT NULL,
      PRIMARY KEY (group_id, sequence_number)
    );
    CREATE TABLE IF NOT EXISTS file_messages (
      group_id TEXT NOT NULL,
      sequence_number INTEGER NOT NULL,
      location TEXT NOT NULL,
      size INTEGER NOT NULL,
      name TEXT NOT NULL,
      mime_type TEXT NOT NULL,
      PRIMARY KEY (group_id, sequence_number)
    );
    CREATE TABLE IF NOT EXISTS image_messages (
      group_id TEXT NOT NULL,
      sequence_number INTEGER NOT NULL,
      location TEXT NOT NULL,
      mime_type TEXT NOT NULL,
      PRIMARY KEY (group_id, sequence_number)
    );
    CREATE TABLE IF NOT EXISTS group_members (
      group_id TEXT NOT NULL,
      epoch INTEGER NOT NULL,
      user_id TEXT NOT NULL,
      PRIMARY KEY (group_id, epoch, user_id)
    );
    CREATE TABLE IF NOT EXISTS member_acknowledgements (
      group_id TEXT NOT NULL,
      epoch INTEGER NOT NULL,
      member_id TEXT NOT NULL,
      status TEXT NOT NULL,
      acknowledged_from INTEGER NOT NULL,
      acknowledged_until INTEGER NOT NULL,
      PRIMARY KEY (group_id, epoch, member_id)
    );
    CREATE TABLE IF NOT EXISTS group_acknowledgements (
      group_id TEXT NOT NULL,
      epoch INTEGER NOT NULL,
      status TEXT NOT NULL,
      acknowledged_from INTEGER NOT NULL,
      acknowledged_until INTEGER NOT NULL,
      PRIMARY KEY (group_id, epoch)
    );
    CREATE TABLE IF NOT EXISTS message_user (
      id INTEGER PRIMARY KEY NOT NULL,
      user_id TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS message_profiles (
      group_id TEXT PRIMARY KEY NOT NULL,
      practice TEXT NOT NULL,
      name TEXT NOT NULL,
      address TEXT NOT NULL,
      epoch INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS message_cursor (
      id INTEGER PRIMARY KEY NOT NULL,
      cursor TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS message_pending_request (
      id INTEGER PRIMARY KEY NOT NULL,
      practice_id TEXT NOT NULL,
      name TEXT NOT NULL,
      address TEXT NOT NULL,
      text TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS request_messages (
      group_id TEXT NOT NULL,
      sequence_number INTEGER NOT NULL,
      request_type TEXT NOT NULL,
      request_id TEXT NOT NULL,
      request_sequence_number INTEGER NOT NULL,
      command TEXT NOT NULL,
      PRIMARY KEY (group_id, sequence_number)
    );
    CREATE TABLE IF NOT EXISTS appointment_request (
      id TEXT PRIMARY KEY NOT NULL,
      group_id TEXT NOT NULL,
      request_sequence_number INTEGER NOT NULL,
      status TEXT NOT NULL,
      appointment_slot_id TEXT
    );
    CREATE TABLE IF NOT EXISTS appointment_request_slots (
      id TEXT PRIMARY KEY NOT NULL,
      appointment_request_id TEXT NOT NULL,
      start INTEGER NOT NULL,
      duration INTEGER
    )
  `)
  return drizzle(sqlite, { schema })
}
