import { eq, sql } from "drizzle-orm"
import type { DataStore } from "@app-zum-doc/openmls-typescript-wrapper"
import { getDatabase } from "@/lib/database/client"
import { storedRecords } from "@/lib/database/schema"
import { decodeBase64, encodeBase64 } from "@/lib/mls/bytes"

function exclusive(): <T>(job: () => Promise<T>) => Promise<T> {
  let chain = Promise.resolve()
  return (job) => {
    const run = chain.then(job, job)
    chain = run.then(() => undefined, () => undefined)
    return run
  }
}

function likePrefix(prefix: string): string {
  const escaped = prefix.replaceAll("\\", "\\\\").replaceAll("%", "\\%").replaceAll("_", "\\_")
  return `${escaped}%`
}

export function createDataStore(): DataStore {
  const run = exclusive()
  return {
    get(key) {
      return run(async () => {
        const database = await getDatabase()
        const rows = await database
          .select()
          .from(storedRecords)
          .where(eq(storedRecords.key, key))
          .limit(1)
        const row = rows[0]
        return row === undefined ? null : decodeBase64(row.value)
      })
    },
    put(key, value) {
      return run(async () => {
        const database = await getDatabase()
        const encoded = encodeBase64(value)
        await database
          .insert(storedRecords)
          .values({ key, value: encoded })
          .onConflictDoUpdate({
            target: storedRecords.key,
            set: { value: encoded },
          })
      })
    },
    delete(key) {
      return run(async () => {
        const database = await getDatabase()
        await database.delete(storedRecords).where(eq(storedRecords.key, key))
      })
    },
    list(prefix) {
      return run(async () => {
        const database = await getDatabase()
        const pattern = likePrefix(prefix)
        const rows = await database
          .select({ key: storedRecords.key })
          .from(storedRecords)
          .where(sql`${storedRecords.key} LIKE ${pattern} ESCAPE '\\'`)
        return rows.map((row) => row.key)
      })
    },
  }
}
