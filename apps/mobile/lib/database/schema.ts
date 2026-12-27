import { integer, primaryKey, sqliteTable, text } from "drizzle-orm/sqlite-core"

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
  groupId: text("group_id").notNull(),
  type: text("type").notNull(),
  payload: text("payload").notNull(),
  cipher: text("cipher").notNull(),
  createdAt: integer("created_at").notNull(),
  state: text("state").notNull(),
})

export const messagesMetadata = sqliteTable("messages_metadata", {
  groupId: text("group_id").notNull(),
  sequenceNumber: integer("sequence_number").notNull(),
  epoch: integer("epoch").notNull(),
  serverReceivedAt: integer("server_received_at").notNull(),
  receivedAt: integer("received_at").notNull(),
  sendAt: integer("send_at").notNull(),
  senderId: text("sender_id").notNull(),
  type: text("type").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.sequenceNumber] }),
])

export const acknowledgementMessages = sqliteTable("acknowledgement_messages", {
  groupId: text("group_id").notNull(),
  sequenceNumber: integer("sequence_number").notNull(),
  acknowledgedFrom: integer("acknowledged_from").notNull(),
  acknowledgedUntil: integer("acknowledged_until").notNull(),
  userId: text("user_id").notNull(),
  status: text("status").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.sequenceNumber] }),
])

export const textMessages = sqliteTable("text_messages", {
  groupId: text("group_id").notNull(),
  sequenceNumber: integer("sequence_number").notNull(),
  text: text("text").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.sequenceNumber] }),
])

export const fileMessages = sqliteTable("file_messages", {
  groupId: text("group_id").notNull(),
  sequenceNumber: integer("sequence_number").notNull(),
  location: text("location").notNull(),
  size: integer("size").notNull(),
  name: text("name").notNull(),
  mimeType: text("mime_type").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.sequenceNumber] }),
])

export const imageMessages = sqliteTable("image_messages", {
  groupId: text("group_id").notNull(),
  sequenceNumber: integer("sequence_number").notNull(),
  location: text("location").notNull(),
  mimeType: text("mime_type").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.sequenceNumber] }),
])

export const groupMembers = sqliteTable("group_members", {
  groupId: text("group_id").notNull(),
  epoch: integer("epoch").notNull(),
  userId: text("user_id").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.epoch, table.userId] }),
])

export const memberAcknowledgements = sqliteTable("member_acknowledgements", {
  groupId: text("group_id").notNull(),
  epoch: integer("epoch").notNull(),
  memberId: text("member_id").notNull(),
  status: text("status").notNull(),
  acknowledgedFrom: integer("acknowledged_from").notNull(),
  acknowledgedUntil: integer("acknowledged_until").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.epoch, table.memberId] }),
])

export const groupAcknowledgements = sqliteTable("group_acknowledgements", {
  groupId: text("group_id").notNull(),
  epoch: integer("epoch").notNull(),
  status: text("status").notNull(),
  acknowledgedFrom: integer("acknowledged_from").notNull(),
  acknowledgedUntil: integer("acknowledged_until").notNull(),
}, (table) => [
  primaryKey({ columns: [table.groupId, table.epoch] }),
])
