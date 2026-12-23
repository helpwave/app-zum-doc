import type { ConversationPreview, TextMessage } from "@app-zum-doc/core/api"
import type { GroupMessage, GroupSummary } from "@app-zum-doc/message-layer-security-react-native"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { readConversationMessages, readConversations, saveConversation } from "@/lib/database/chat"
import { getOffice } from "@/lib/mls/office"

const officeGroupsKey = ["office", "groups"] as const

function messageOf(group: string, message: GroupMessage): TextMessage {
  return {
    id: `${group}-${message.id}`,
    type: "text",
    time: new Date(message.at),
    direction: message.direction === "out" ? "outgoing" : "incoming",
    status: "sent",
    body: message.text,
  }
}

function previewOf(group: GroupSummary, messages: TextMessage[]): ConversationPreview {
  const last = messages[messages.length - 1]
  return {
    id: group.group,
    user: {
      id: group.group,
      name: group.name,
      status: "unknown",
    },
    lastMessage: {
      id: last?.id ?? String(0),
      preview: last?.body ?? group.address,
      time: last?.time ?? new Date(0),
      direction: last?.direction ?? "incoming",
      status: "sent",
    },
    unreadCount: 0,
  }
}

const messagePollInterval = 1000
const maxPollInterval = 60_000
let receiveFailures = 0

function pollInterval(): number {
  if (receiveFailures <= 0) {
    return messagePollInterval
  }
  return Math.min(maxPollInterval, messagePollInterval * 2 ** receiveFailures)
}

async function syncOfficeConversations(): Promise<ConversationPreview[]> {
  let failed = false
  try {
    const office = await getOffice()
    try {
      await office.receive()
    } catch (error: unknown) {
      failed = true
      const detail = error instanceof Error ? error.message : "could not receive relay messages"
      console.error("relay receive", detail)
    }
    const groups = await office.groups()
    for (const group of groups) {
      const loaded = await office.loadMessages(group.group)
      const messages = loaded.map((message) => messageOf(group.group, message))
      await saveConversation(
        previewOf(group, messages),
        messages,
        loaded
          .filter((message) => message.direction === "out")
          .map((message) => ({
            id: `${group.group}-${message.id}`,
            cipher: message.cipher,
            createdAt: message.at,
          })),
      )
    }
  } catch (error: unknown) {
    failed = true
    const detail = error instanceof Error ? error.message : "could not save the chat"
    console.error("office chats", detail)
  }
  receiveFailures = failed ? receiveFailures + 1 : 0
  return readConversations()
}

export function useOfficeConversations() {
  return useQuery({
    queryKey: officeGroupsKey,
    refetchInterval: () => pollInterval(),
    queryFn: syncOfficeConversations,
  })
}

export function useOfficeMessages(group: string | null) {
  return useQuery({
    queryKey: ["office", "messages", group],
    enabled: group !== null && group.length > 0,
    refetchInterval: () => group !== null ? pollInterval() : false,
    queryFn: async (): Promise<TextMessage[]> => {
      if (group === null) {
        return []
      }
      await syncOfficeConversations()
      return readConversationMessages(group)
    },
  })
}

export function useSendOfficeMessage() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async (input: { group: string, text: string }) => {
      const office = await getOffice()
      const message = await office.encrypt(input.group, input.text)
      const groups = await office.groups()
      const summary = groups.find((item) => item.group === input.group)
      const existing = await readConversationMessages(input.group)
      const textMessage = messageOf(input.group, message)
      const messages = existing.some((item) => item.id === textMessage.id)
        ? existing
        : [...existing, textMessage]
      await saveConversation(
        summary === undefined
          ? {
            id: input.group,
            user: { id: input.group, name: input.group, status: "unknown" },
            lastMessage: {
              id: textMessage.id,
              preview: textMessage.body,
              time: textMessage.time,
              direction: "outgoing",
              status: "sent",
            },
            unreadCount: 0,
          }
          : previewOf(summary, messages),
        messages,
        [{ id: textMessage.id, cipher: message.cipher, createdAt: message.at }],
      )
      return message
    },
    onSuccess: async (_message, input) => {
      await queryClient.invalidateQueries({ queryKey: ["office", "messages", input.group] })
      await queryClient.invalidateQueries({ queryKey: officeGroupsKey })
    },
  })
}
