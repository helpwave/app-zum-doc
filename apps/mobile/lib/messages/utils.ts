import type { ConversationPreview, TextMessage } from "@app-zum-doc/core/api"
import type { ChatMessage, ConversationSummary } from "@app-zum-doc/message-layer-security-react-native"

export function previewOf(summary: ConversationSummary): ConversationPreview {
  const last = summary.lastMessage
  return {
    id: summary.group,
    user: {
      id: summary.group,
      name: summary.name,
      status: "unknown",
    },
    lastMessage: {
      id: last?.id ?? String(0),
      preview: last?.text ?? summary.address,
      time: last == null ? new Date(summary.receivedAt) : new Date(last.receivedAt || last.sendAt),
      direction: last?.direction ?? "incoming",
      status: last?.status ?? "sent",
    },
    unreadCount: summary.unreadCount,
  }
}

export function chatMessagesOf(messages: ChatMessage[]): TextMessage[] {
  return messages.map((message) => ({
    id: message.id,
    type: "text",
    time: new Date(message.sendAt || message.receivedAt),
    direction: message.direction,
    status: message.status,
    body: message.text,
  }))
}
