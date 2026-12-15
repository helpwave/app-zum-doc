import { sqliteTable, text } from "drizzle-orm/sqlite-core"

export const storedRecords = sqliteTable("stored_records", {
  key: text("key").primaryKey(),
  value: text("value").notNull(),
})

export const doctorCommunicationRequests = sqliteTable("doctor_communication_requests", {
  id: text("id").primaryKey(),
  doctorId: text("doctor_id").notNull(),
  requestedAt: text("requested_at").notNull(),
})
