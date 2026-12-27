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
  saveTextMessage,
  unackedRange,
} from "@/lib/database/messages"
import { createMessageStorage } from "@/lib/messages/storage"

export function createSqliteMessageStorage(localUserId: string): MessageStorageProvider {
  return createMessageStorage({
    saveText: saveTextMessage,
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
