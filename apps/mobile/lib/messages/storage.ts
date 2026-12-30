import {
  MessageStorageError,
  type ChatMessage,
  type FailedApplication,
  type IncomingApplication,
  type MessageStorageProvider,
  type OutgoingApplication,
  type ReadRange,
  type StoredConversation,
  type StoredPendingRequest,
  type StoredProfile,
} from "@app-zum-doc/message-layer-security-core"
import type { MessageTables } from "./tables"

export function createMessageStorage(tables: MessageTables): MessageStorageProvider {
  const requireUserId = async (): Promise<string> => {
    const userId = await tables.getUserId()
    if (userId === null || userId.length === 0) {
      throw new MessageStorageError("user id is not set")
    }
    return userId
  }
  return {
    setUserId(userId: string) {
      return tables.setUserId(userId)
    },
    getUserId() {
      return tables.getUserId()
    },
    listProfiles() {
      return tables.listProfiles()
    },
    putProfile(profile: StoredProfile) {
      return tables.putProfile(profile)
    },
    getCursor() {
      return tables.getCursor()
    },
    setCursor(cursor: string) {
      return tables.setCursor(cursor)
    },
    getPendingRequest() {
      return tables.getPendingRequest()
    },
    putPendingRequest(request: StoredPendingRequest) {
      return tables.putPendingRequest(request)
    },
    deletePendingRequest() {
      return tables.deletePendingRequest()
    },
    async getLastMessages(groupId: string): Promise<ChatMessage[]> {
      const messages = await tables.readLastMessages(groupId, await requireUserId())
      return messages.map((message) => ({
        id: message.id,
        groupId,
        sequenceNumber: message.sequenceNumber || sequenceOf(message.id),
        epoch: message.epoch,
        sendAt: message.sendAt,
        receivedAt: message.receivedAt,
        senderId: message.senderId,
        type: message.requestId ? "request" : "text",
        text: message.text,
        requestId: message.requestId,
        requestType: message.requestType,
        requestSequenceNumber: message.requestSequenceNumber,
        command: message.command,
        direction: message.direction,
        status: message.status,
      }))
    },
    async getConversationSummaries(): Promise<StoredConversation[]> {
      return tables.conversationSummaries(await requireUserId())
    },
    async getOutgoing(groupId?: string): Promise<OutgoingApplication[]> {
      const rows = await tables.pendingOutgoing(groupId)
      return rows.map((row) => ({
        id: row.id,
        groupId: row.groupId,
        type: row.type === "acknowledgement" || row.type === "request" ? row.type : "text",
        payload: row.payload,
        createdAt: row.createdAt,
      }))
    },
    async storeIncoming(message: IncomingApplication): Promise<void> {
      await persistIncoming(tables, message)
    },
    async storeAcknowledgement(message: IncomingApplication): Promise<void> {
      await persistIncoming(tables, message)
    },
    async storeFailed(message: FailedApplication): Promise<void> {
      await tables.saveFailed({
        groupId: message.groupId,
        sequenceNumber: message.sequenceNumber,
        epoch: message.epoch,
        serverReceivedAt: message.serverReceivedAt,
        receivedAt: message.receivedAt,
        sendAt: message.sendAt || message.receivedAt || Date.now(),
        senderId: message.senderId,
        type: "text",
      })
    },
    async storeOutgoing(pending: OutgoingApplication): Promise<void> {
      await tables.insertPending({
        id: pending.id,
        groupId: pending.groupId,
        type: pending.type,
        payload: pending.payload,
        cipher: "",
        createdAt: pending.createdAt,
        state: "pending",
      })
    },
    async completeOutgoing(pending: OutgoingApplication, sequenced: IncomingApplication): Promise<void> {
      await persistIncoming(tables, sequenced)
      await tables.deletePending(pending.id)
    },
    getLastProcessed(groupId: string) {
      return tables.lastProcessedSequence(groupId)
    },
    getMissing(groupId: string) {
      return tables.missingMessages(groupId)
    },
    async unackedRange(groupId: string) {
      return tables.unackedRange(groupId, await requireUserId())
    },
    rememberMembers(groupId: string, epoch: number, members: string[]) {
      return tables.rememberMembers(groupId, epoch, members)
    },
    async markRead(groupId: string): Promise<ReadRange | null> {
      return tables.markRead(groupId, await requireUserId())
    },
  }
}

async function persistIncoming(tables: MessageTables, message: IncomingApplication): Promise<void> {
  const metadata = {
    groupId: message.groupId,
    sequenceNumber: message.sequenceNumber,
    epoch: message.epoch,
    serverReceivedAt: message.serverReceivedAt,
    receivedAt: message.receivedAt,
    sendAt: message.sendAt || message.receivedAt || Date.now(),
    senderId: message.senderId,
    type: message.payload.type,
  }
  if (message.payload.type === "acknowledgement") {
    await tables.saveAcknowledgement(
      metadata,
      message.payload.acknowledgedFrom,
      message.payload.acknowledgedUntil,
      message.senderId,
      message.payload.status,
    )
    return
  }
  if (message.payload.type === "text") {
    await tables.saveText(metadata, message.payload.text)
    return
  }
  if (message.payload.type === "request") {
    await tables.saveRequest(
      { ...metadata, type: "request" },
      message.payload.requestType,
      message.payload.requestId,
      message.payload.requestSequenceNumber,
      message.payload.command,
    )
    return
  }
  throw new Error("Unsupported ApplicationMessageType")
}

function sequenceOf(id: string): number {
  const parts = id.split("-")
  const last = parts[parts.length - 1]
  const value = Number(last)
  return Number.isFinite(value) ? value : 0
}
