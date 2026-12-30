import type { MessageStorageProvider } from "@app-zum-doc/message-layer-security-core"
import {
  deleteMessagePendingRequest,
  deletePending,
  getMessageCursor,
  getMessagePendingRequest,
  getMessageUserId,
  insertPending,
  conversationSummaries,
  lastProcessedSequence,
  listMessageProfiles,
  markGroupRead,
  missingMessages,
  pendingOutgoing,
  putMessagePendingRequest,
  putMessageProfile,
  readLastMessages,
  rememberMembers,
  saveAcknowledgementMessage,
  saveFailedMessage,
  saveRequestMessage,
  saveTextMessage,
  setMessageCursor,
  setMessageUserId,
  unackedRange,
} from "@/lib/database/messages"
import { applyStoredAppointmentEvent } from "@/lib/database/appointments"
import { createMessageStorage } from "@/lib/messages/storage"

export function createSqliteMessageStorage(): MessageStorageProvider {
  return createMessageStorage({
    setUserId: setMessageUserId,
    getUserId: getMessageUserId,
    listProfiles: listMessageProfiles,
    putProfile: putMessageProfile,
    getCursor: getMessageCursor,
    setCursor: setMessageCursor,
    getPendingRequest: getMessagePendingRequest,
    putPendingRequest: putMessagePendingRequest,
    deletePendingRequest: deleteMessagePendingRequest,
    saveText: saveTextMessage,
    saveRequest: async (metadata, requestType, requestId, requestSequenceNumber, command) => {
      await saveRequestMessage(metadata, requestType, requestId, requestSequenceNumber, command)
      await applyStoredAppointmentEvent({
        groupId: metadata.groupId,
        sequenceNumber: metadata.sequenceNumber,
        requestType,
        requestId,
        requestSequenceNumber,
        command,
      })
    },
    saveFailed: saveFailedMessage,
    saveAcknowledgement: saveAcknowledgementMessage,
    insertPending,
    deletePending,
    pendingOutgoing,
    readLastMessages,
    conversationSummaries,
    markRead: markGroupRead,
    lastProcessedSequence,
    missingMessages,
    unackedRange,
    rememberMembers,
  })
}
