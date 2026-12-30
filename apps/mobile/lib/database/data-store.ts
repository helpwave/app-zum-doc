import { eq, sql } from "drizzle-orm"
import {
  createRecordDataStore,
  type HighConfidentialityStore,
  type RecordRows,
} from "@app-zum-doc/message-layer-security-react-native"
import { getDatabase } from "@/lib/database/client"
import { storedRecords } from "@/lib/database/schema"

function likePrefix(prefix: string): string {
  const escaped = prefix.replaceAll("\\", "\\\\").replaceAll("%", "\\%").replaceAll("_", "\\_")
  return `${escaped}%`
}

function recordRows(): RecordRows {
  return {
    async get(key) {
      const database = await getDatabase()
      const rows = await database.select().from(storedRecords).where(eq(storedRecords.key, key)).limit(1)
      return rows[0]?.value ?? null
    },
    async put(key, value) {
      const database = await getDatabase()
      await database
        .insert(storedRecords)
        .values({ key, value })
        .onConflictDoUpdate({
          target: storedRecords.key,
          set: { value },
        })
    },
    async delete(key) {
      const database = await getDatabase()
      await database.delete(storedRecords).where(eq(storedRecords.key, key))
    },
    async list(prefix) {
      const database = await getDatabase()
      const pattern = likePrefix(prefix)
      const rows = await database
        .select({ key: storedRecords.key })
        .from(storedRecords)
        .where(sql`${storedRecords.key} LIKE ${pattern} ESCAPE '\\'`)
      return rows.map((row) => row.key)
    },
  }
}

export function createDataStore(): HighConfidentialityStore {
  return createRecordDataStore(recordRows())
}
