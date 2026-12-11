import type { GroupMessage } from "@app-zum-doc/openmls-typescript-wrapper"
import type { ConversationPreview, TextMessage } from "@app-zum-doc/utils/api"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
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

export function useOfficeConversations() {
  return useQuery({
    queryKey: officeGroupsKey,
    refetchInterval: 2000,
    queryFn: async (): Promise<ConversationPreview[]> => {
      const office = await getOffice()
      await office.syncPortal()
      const groups = await office.groups()
      return Promise.all(groups.map(async (group) => {
        const messages = await office.loadMessages(group.group)
        const last = messages[messages.length - 1]
        return {
          id: group.group,
          user: {
            id: group.group,
            name: group.name,
            status: "unknown",
          },
          lastMessage: {
            id: String(last?.id ?? 0),
            preview: last?.text ?? group.address,
            time: new Date(last?.at ?? 0),
            direction: last?.direction === "out" ? "outgoing" : "incoming",
            status: "sent",
          },
          unreadCount: 0,
        }
      }))
    },
  })
}

export function useOfficeMessages(group: string | null) {
  return useQuery({
    queryKey: ["office", "messages", group],
    enabled: group !== null,
    refetchInterval: group !== null ? 2000 : false,
    queryFn: async (): Promise<TextMessage[]> => {
      if (group === null) {
        return []
      }
      const office = await getOffice()
      await office.syncPortal()
      const messages = await office.loadMessages(group)
      return messages.map((message) => messageOf(group, message))
    },
  })
}

export function useSendOfficeMessage() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async (input: { group: string, text: string }) => {
      const office = await getOffice()
      return office.encrypt(input.group, input.text)
    },
    onSuccess: async (_message, input) => {
      await queryClient.invalidateQueries({ queryKey: ["office", "messages", input.group] })
      await queryClient.invalidateQueries({ queryKey: officeGroupsKey })
    },
  })
}
