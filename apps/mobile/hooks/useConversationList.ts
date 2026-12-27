import { previewOf } from "@/lib/messages/utils"
import { getMessageManager } from "@/lib/mls/message-manager"
import type { ConversationPreview } from "@app-zum-doc/core/api"
import type { ConversationList } from "@app-zum-doc/message-layer-security-react-native"
import { useCallback, useEffect, useRef, useState } from "react"

export function useConversationList() {
  const listRef = useRef<ConversationList | null>(null)
  const [conversations, setConversations] = useState<ConversationPreview[]>([])
  const [isPending, setIsPending] = useState(true)
  const [error, setError] = useState<Error | null>(null)

  useEffect(() => {
    let cancelled = false
    let stop: (() => void) | undefined
    async function open(): Promise<void> {
      try {
        const manager = await getMessageManager()
        if (cancelled) {
          return
        }
        const list = manager.getConversationList()
        listRef.current = list
        stop = list.observe((next) => {
          if (!cancelled) {
            setConversations(next.map(previewOf))
            setIsPending(false)
          }
        })
        await list.reload()
      } catch (caught: unknown) {
        if (!cancelled) {
          setError(caught instanceof Error ? caught : new Error("could not load the chat list"))
          setIsPending(false)
        }
      }
    }
    void open()
    return () => {
      cancelled = true
      stop?.()
      listRef.current = null
    }
  }, [])

  const reload = useCallback(async (): Promise<void> => {
    setError(null)
    setIsPending(true)
    try {
      const list = listRef.current
      if (list === null) {
        const manager = await getMessageManager()
        listRef.current = manager.getConversationList()
      }
      await listRef.current?.reload()
      setIsPending(false)
    } catch (caught: unknown) {
      setError(caught instanceof Error ? caught : new Error("could not load the chat list"))
      setIsPending(false)
    }
  }, [])

  const markRead = useCallback(async (groupId: string): Promise<void> => {
    const list = listRef.current
    if (list !== null) {
      await list.markRead(groupId)
      return
    }
    const manager = await getMessageManager()
    await manager.getConversationList().markRead(groupId)
  }, [])

  return {
    conversations,
    isPending,
    isError: error !== null,
    error,
    reload,
    markRead,
  }
}
