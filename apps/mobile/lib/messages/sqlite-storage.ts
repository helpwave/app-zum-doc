import type { MessageStorageProvider } from "@app-zum-doc/message-layer-security-core"
import {
  deletePending,
  insertPending,
  conversationSummaries,
  lastProcessedSequence,
  markGroupRead,
  missingMessages,
  pendingOutgoing,
  readLastMessages,
  rememberMembers,
  saveAcknowledgementMessage,
  saveFailedMessage,
  saveRequestMessage,
  saveTextMessage,
  unackedRange,
} from "@/lib/database/messages"
import { applyStoredAppointmentEvent } from "@/lib/database/appointments"
import { createMessageStorage } from "@/lib/messages/storage"

export function createSqliteMessageStorage(localUserId: string): MessageStorageProvider {
  return createMessageStorage({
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
  }, localUserId)
}
