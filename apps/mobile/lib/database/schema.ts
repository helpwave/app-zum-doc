import { integer, sqliteTable, text } from "drizzle-orm/sqlite-core"

export const storedRecords = sqliteTable("stored_records", {
  key: text("key").primaryKey(),
  value: text("value").notNull(),
})

export const doctorCommunicationRequests = sqliteTable("doctor_communication_requests", {
  id: text("id").primaryKey(),
  doctorId: text("doctor_id").notNull(),
  requestedAt: text("requested_at").notNull(),
})

export const patientProfiles = sqliteTable("patient_profiles", {
  id: text("id").primaryKey(),
  body: text("body").notNull(),
})

export const patientMedications = sqliteTable("patient_medications", {
  id: text("id").primaryKey(),
  body: text("body").notNull(),
})

export const savedDoctors = sqliteTable("saved_doctors", {
  id: text("id").primaryKey(),
})

export const patientRequests = sqliteTable("patient_requests", {
  id: text("id").primaryKey(),
  kind: text("kind").notNull(),
  body: text("body").notNull(),
  createdAt: integer("created_at").notNull(),
})

export const conversations = sqliteTable("conversations", {
  id: text("id").primaryKey(),
  position: integer("position").notNull(),
  body: text("body").notNull(),
})

export const conversationMessages = sqliteTable("conversation_messages", {
  conversationId: text("conversation_id").primaryKey(),
  body: text("body").notNull(),
})

export const outgoingMessages = sqliteTable("outgoing_messages", {
  id: text("id").primaryKey(),
  conversationId: text("conversation_id").notNull(),
  cipher: text("cipher").notNull(),
  createdAt: integer("created_at").notNull(),
})
