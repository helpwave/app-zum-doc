import { chatMessagesOf } from "@/lib/messages/utils"
import { getMessageManager } from "@/lib/mls/message-manager"
import type { TextMessage } from "@app-zum-doc/core/api"
import type { MessageGroup } from "@app-zum-doc/message-layer-security-react-native"
import { useCallback, useEffect, useRef, useState } from "react"

export function useGroupChat(groupId: string) {
  const groupRef = useRef<MessageGroup | null>(null)
  const [messages, setMessages] = useState<TextMessage[]>([])
  const [isPending, setIsPending] = useState(true)
  const [error, setError] = useState<Error | null>(null)

  const markRead = useCallback(async (): Promise<void> => {
    if (groupId.length === 0) {
      return
    }
    const manager = await getMessageManager()
    await manager.getConversationList().markRead(groupId)
  }, [groupId])

  useEffect(() => {
    let cancelled = false
    let stop: (() => void) | undefined
    async function open(): Promise<void> {
      if (groupId.length === 0) {
        setMessages([])
        setIsPending(false)
        return
      }
      setIsPending(true)
      setError(null)
      try {
        const manager = await getMessageManager()
        if (cancelled) {
          return
        }
        const group = manager.getGroup(groupId)
        groupRef.current = group
        stop = group.observe((next) => {
          if (!cancelled) {
            setMessages(chatMessagesOf(next))
            setIsPending(false)
          }
        })
        await group.reload()
        await markRead()
      } catch (caught: unknown) {
        if (!cancelled) {
          setError(caught instanceof Error ? caught : new Error("could not load the chat"))
          setIsPending(false)
        }
      }
    }
    void open()
    return () => {
      cancelled = true
      stop?.()
      groupRef.current = null
    }
  }, [groupId, markRead])

  const reload = useCallback(async (): Promise<void> => {
    setError(null)
    setIsPending(true)
    try {
      const group = groupRef.current
      if (group === null) {
        if (groupId.length === 0) {
          setIsPending(false)
          return
        }
        const manager = await getMessageManager()
        groupRef.current = manager.getGroup(groupId)
      }
      await groupRef.current?.reload()
      await markRead()
      setIsPending(false)
    } catch (caught: unknown) {
      setError(caught instanceof Error ? caught : new Error("could not load the chat"))
      setIsPending(false)
    }
  }, [groupId, markRead])

  const send = useCallback(async (text: string): Promise<void> => {
    const group = groupRef.current
    if (group === null) {
      return
    }
    await group.send(text)
  }, [])

  return {
    messages,
    isPending,
    isError: error !== null,
    error,
    reload,
    send,
    markRead,
  }
}
