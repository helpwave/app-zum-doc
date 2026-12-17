import { useMemo } from "react"
import type { InboxMessageCrypto } from "@app-zum-doc/inbox-core"
import { inboxMessageCrypto } from "./crypto"

export function useInboxMessageCrypto(): InboxMessageCrypto {
  return useMemo(() => inboxMessageCrypto, [])
}
