import {
  appointmentCommandTypeOf,
  appointmentRequestEnvelopeOf,
  type ConversationPreview,
  type Message,
  type StructuredCardMessage,
  type TextMessage,
} from "@app-zum-doc/core/api"
import type { ChatMessage, ConversationSummary } from "@app-zum-doc/message-layer-security-react-native"

export function previewOf(summary: ConversationSummary): ConversationPreview {
  const last = summary.lastMessage
  return {
    id: summary.group,
    user: {
      id: summary.practice,
      name: summary.name,
      status: "unknown",
    },
    lastMessage: {
      id: last?.id ?? String(0),
      preview: previewTextOf(last),
      time: last == null ? new Date(summary.receivedAt) : new Date(last.receivedAt || last.sendAt),
      direction: last?.direction ?? "incoming",
      status: last?.status ?? "sent",
    },
    unreadCount: summary.unreadCount,
  }
}

export function chatMessagesOf(messages: ChatMessage[]): Message[] {
  return messages.map((message) => {
    const request = requestFieldsOf(message)
    if (request != null) {
      const card: StructuredCardMessage = {
        id: message.id,
        type: "card",
        time: new Date(message.sendAt || message.receivedAt),
        direction: message.direction,
        status: message.status,
        kind: "appointment",
        title: "",
        subtitle: "",
        primary: "",
        detail: "",
        requestId: request.requestId,
        command: request.command,
      }
      return card
    }
    const text: TextMessage = {
      id: message.id,
      type: "text",
      time: new Date(message.sendAt || message.receivedAt),
      direction: message.direction,
      status: message.status,
      body: message.text,
    }
    return text
  })
}

function previewTextOf(last: ChatMessage | null): string {
  if (last == null) {
    return ""
  }
  const request = requestFieldsOf(last)
  if (request != null) {
    return appointmentCommandTypeOf(request.command) ?? last.text
  }
  return last.text
}

function requestFieldsOf(message: ChatMessage): { requestId?: string, command: unknown } | null {
  if (message.requestId != null || message.type === "request" || message.command != null) {
    return {
      requestId: message.requestId,
      command: message.command ?? message.text,
    }
  }
  const envelope = appointmentRequestEnvelopeOf(message.text)
  if (envelope != null) {
    return {
      requestId: envelope.requestId,
      command: envelope.command,
    }
  }
  if (appointmentCommandTypeOf(message.text) != null) {
    return {
      command: message.text,
    }
  }
  return null
}
