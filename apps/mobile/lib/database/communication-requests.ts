import { desc, eq } from "drizzle-orm"
import { getDatabase } from "@/lib/database/client"
import { doctorCommunicationRequests } from "@/lib/database/schema"

const requestWindowMs = 30 * 24 * 60 * 60 * 1000

export async function latestCommunicationRequest(doctorId: string): Promise<Date | null> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(doctorCommunicationRequests)
    .where(eq(doctorCommunicationRequests.doctorId, doctorId))
    .orderBy(desc(doctorCommunicationRequests.requestedAt))
    .limit(1)
  const requestedAt = rows[0]?.requestedAt
  if (requestedAt === undefined) {
    return null
  }
  const date = new Date(requestedAt)
  return Number.isNaN(date.getTime()) ? null : date
}

export function isRecentCommunicationRequest(requestedAt: Date, now = new Date()): boolean {
  return now.getTime() - requestedAt.getTime() < requestWindowMs
}

export async function recordCommunicationRequest(doctorId: string, requestedAt: Date): Promise<void> {
  const database = await getDatabase()
  const value = requestedAt.toISOString()
  await database.insert(doctorCommunicationRequests).values({
    id: `${doctorId}:${value}`,
    doctorId,
    requestedAt: value,
  })
}
