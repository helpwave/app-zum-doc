import type {
  ChatMessage,
  ReadRange,
  StoredConversation,
  StoredPendingRequest,
  StoredProfile,
} from "@app-zum-doc/message-layer-security-core"

type MetadataInput = {
  groupId: string
  sequenceNumber: number
  epoch: number
  serverReceivedAt: number
  receivedAt: number
  sendAt: number
  senderId: string
  type: string
}

type PendingOutgoing = {
  id: string
  groupId: string
  type: string
  payload: string
  cipher: string
  createdAt: number
  state: string
}

export type StoredChatMessage = {
  id: string
  sendAt: number
  receivedAt: number
  direction: "incoming" | "outgoing"
  status: ChatMessage["status"]
  text: string
  sequenceNumber: number
  epoch: number
  senderId: string
  requestId?: string
  requestType?: string
  requestSequenceNumber?: number
  command?: unknown
}

export type MessageTables = {
  setUserId(userId: string): Promise<void>
  getUserId(): Promise<string | null>
  listProfiles(): Promise<StoredProfile[]>
  putProfile(profile: StoredProfile): Promise<void>
  getCursor(): Promise<string | null>
  setCursor(cursor: string): Promise<void>
  getPendingRequest(): Promise<StoredPendingRequest | null>
  putPendingRequest(request: StoredPendingRequest): Promise<void>
  deletePendingRequest(): Promise<void>
  saveText(metadata: MetadataInput, text: string): Promise<void>
  saveRequest(
    metadata: MetadataInput,
    requestType: string,
    requestId: string,
    requestSequenceNumber: number,
    command: unknown,
  ): Promise<void>
  saveFailed(metadata: MetadataInput): Promise<void>
  saveAcknowledgement(
    metadata: MetadataInput,
    acknowledgedFrom: number,
    acknowledgedUntil: number,
    userId: string,
    status: string,
  ): Promise<void>
  insertPending(row: PendingOutgoing): Promise<void>
  deletePending(id: string): Promise<void>
  pendingOutgoing(groupId?: string): Promise<PendingOutgoing[]>
  readLastMessages(groupId: string, localUser: string): Promise<StoredChatMessage[]>
  conversationSummaries(localUser: string): Promise<StoredConversation[]>
  markRead(groupId: string, localUser: string): Promise<ReadRange | null>
  lastProcessedSequence(groupId: string): Promise<number>
  missingMessages(groupId: string): Promise<{ sequences: number[], failed: number[] }>
  unackedRange(groupId: string, localUser: string): Promise<{ from: number, until: number, status: string } | null>
  rememberMembers(groupId: string, epoch: number, members: string[]): Promise<void>
}

type MetadataRow = MetadataInput
type TextRow = { groupId: string, sequenceNumber: number, text: string }
type AckRow = {
  groupId: string
  sequenceNumber: number
  acknowledgedFrom: number
  acknowledgedUntil: number
  userId: string
  status: string
}
type MemberRow = { groupId: string, epoch: number, userId: string }
type MemberAckRow = {
  groupId: string
  epoch: number
  memberId: string
  status: string
  acknowledgedFrom: number
  acknowledgedUntil: number
}
type GroupAckRow = {
  groupId: string
  epoch: number
  status: string
  acknowledgedFrom: number
  acknowledgedUntil: number
}

export function createMemoryMessageTables(): MessageTables {
  const metadata = new Map<string, MetadataRow>()
  const texts = new Map<string, TextRow>()
  const requests = new Map<string, {
    text: string
    requestType: string
    requestId: string
    requestSequenceNumber: number
    command: unknown
  }>()
  const acks = new Map<string, AckRow>()
  const pending = new Map<string, PendingOutgoing>()
  const members = new Map<string, MemberRow>()
  const memberAcks = new Map<string, MemberAckRow>()
  const groupAcks = new Map<string, GroupAckRow>()
  let storedUserId: string | null = null
  const profiles = new Map<string, StoredProfile>()
  let storedCursor: string | null = null
  let storedPendingRequest: StoredPendingRequest | null = null

  const key = (groupId: string, sequenceNumber: number): string => `${groupId}:${sequenceNumber}`

  const readLastMessages = async (groupId: string, localUser: string): Promise<StoredChatMessage[]> => {
    const rows = [...metadata.values()]
      .filter((row) => row.groupId === groupId && row.type !== "acknowledgement")
      .sort((left, right) => right.receivedAt - left.receivedAt)
      .slice(0, 50)
      .reverse()
    const messages: StoredChatMessage[] = []
    for (const row of rows) {
      const text = texts.get(key(groupId, row.sequenceNumber))
      const request = requests.get(key(groupId, row.sequenceNumber))
      if (text === undefined && request === undefined) {
        continue
      }
      const groupAck = groupAcks.get(`${groupId}:${row.epoch}`)
      const inRange = groupAck !== undefined
        && row.sequenceNumber >= groupAck.acknowledgedFrom
        && row.sequenceNumber <= groupAck.acknowledgedUntil
      messages.push({
        id: `${groupId}-${row.sequenceNumber}`,
        sendAt: row.sendAt || row.receivedAt,
        receivedAt: row.receivedAt,
        direction: row.senderId === localUser ? "outgoing" : "incoming",
        status: inRange && groupAck.status === "read"
          ? "read"
          : inRange && (groupAck.status === "received" || groupAck.status === "processed")
            ? "received"
            : row.senderId === localUser ? "sent" : "received",
        text: text?.text ?? request?.text ?? "",
        sequenceNumber: row.sequenceNumber,
        epoch: row.epoch,
        senderId: row.senderId,
        requestId: request?.requestId,
        requestType: request?.requestType,
        requestSequenceNumber: request?.requestSequenceNumber,
        command: request?.command,
      })
    }
    for (const row of pending.values()) {
      if (row.groupId !== groupId || row.type === "acknowledgement") {
        continue
      }
      const envelope = row.type === "request" ? pendingRequestOf(row.payload) : null
      messages.push({
        id: row.id,
        sendAt: row.createdAt,
        receivedAt: row.createdAt,
        direction: "outgoing",
        status: "sending",
        text: envelope == null ? row.payload : pendingCommandLabel(envelope.command),
        sequenceNumber: 0,
        epoch: 0,
        senderId: localUser,
        requestId: envelope?.requestId,
        requestType: envelope?.requestType,
        requestSequenceNumber: envelope?.requestSequenceNumber,
        command: envelope?.command,
      })
    }
    return messages
  }

  return {
    async setUserId(userId) {
      storedUserId = userId
    },
    async getUserId() {
      return storedUserId === null || storedUserId.length === 0 ? null : storedUserId
    },
    async listProfiles() {
      return [...profiles.values()]
    },
    async putProfile(profile) {
      profiles.set(profile.group, profile)
    },
    async getCursor() {
      return storedCursor === null || storedCursor.length === 0 ? null : storedCursor
    },
    async setCursor(cursor) {
      storedCursor = cursor
    },
    async getPendingRequest() {
      return storedPendingRequest
    },
    async putPendingRequest(request) {
      storedPendingRequest = request
    },
    async deletePendingRequest() {
      storedPendingRequest = null
    },
    async saveText(row, text) {
      const stored = withSendAt(row)
      metadata.set(key(stored.groupId, stored.sequenceNumber), stored)
      texts.set(key(stored.groupId, stored.sequenceNumber), {
        groupId: stored.groupId,
        sequenceNumber: stored.sequenceNumber,
        text,
      })
    },
    async saveRequest(row, requestType, requestId, requestSequenceNumber, command) {
      const stored = withSendAt({ ...row, type: "request" })
      metadata.set(key(stored.groupId, stored.sequenceNumber), stored)
      const label = command != null && typeof command === "object" && "t" in command
        ? String((command as { t: unknown }).t)
        : "request"
      requests.set(key(stored.groupId, stored.sequenceNumber), {
        text: label,
        requestType,
        requestId,
        requestSequenceNumber,
        command,
      })
    },
    async saveFailed(row) {
      const stored = withSendAt(row)
      metadata.set(key(stored.groupId, stored.sequenceNumber), stored)
    },
    async saveAcknowledgement(row, acknowledgedFrom, acknowledgedUntil, userId, status) {
      const stored = withSendAt(row)
      metadata.set(key(stored.groupId, stored.sequenceNumber), stored)
      acks.set(key(stored.groupId, stored.sequenceNumber), {
        groupId: stored.groupId,
        sequenceNumber: stored.sequenceNumber,
        acknowledgedFrom,
        acknowledgedUntil,
        userId,
        status,
      })
      if (rangeHasContent(metadata, stored.groupId, acknowledgedFrom, acknowledgedUntil)) {
        refreshMemberCache(memberAcks, stored.groupId, stored.epoch, userId, status, acknowledgedFrom, acknowledgedUntil)
        refreshGroupCache(members, memberAcks, groupAcks, stored.groupId, stored.epoch)
      }
    },
    async insertPending(row) {
      if (!pending.has(row.id)) {
        pending.set(row.id, row)
      }
    },
    async deletePending(id) {
      pending.delete(id)
    },
    async pendingOutgoing(groupId) {
      return [...pending.values()]
        .filter((row) => groupId === undefined || row.groupId === groupId)
        .sort((left, right) => left.createdAt - right.createdAt)
    },
    readLastMessages,
    async conversationSummaries(localUser) {
      const groups = [...new Set([...metadata.values()].map((row) => row.groupId))]
      const summaries: StoredConversation[] = []
      for (const groupId of groups) {
        const messages = await readLastMessages(groupId, localUser)
        const last = [...messages].reverse().find((message) => message.status !== "sending") ?? messages[messages.length - 1] ?? null
        const unreadCount = [...metadata.values()].filter((row) => row.groupId === groupId && unreadMetadata(row, localUser, texts, memberAcks)).length
        summaries.push({
          groupId,
          lastMessage: last === null ? null : {
            id: last.id,
            groupId,
            sequenceNumber: last.sequenceNumber,
            epoch: last.epoch,
            sendAt: last.sendAt,
            receivedAt: last.receivedAt,
            senderId: last.senderId,
            type: "text",
            text: last.text,
            direction: last.direction,
            status: last.status,
          },
          unreadCount,
        })
      }
      return summaries.sort((left, right) => (right.lastMessage?.receivedAt ?? 0) - (left.lastMessage?.receivedAt ?? 0))
    },
    async markRead(groupId, localUser) {
      const unread = [...metadata.values()]
        .filter((row) => row.groupId === groupId && unreadMetadata(row, localUser, texts, memberAcks))
        .sort((left, right) => left.sequenceNumber - right.sequenceNumber)
      if (unread.length === 0) {
        return null
      }
      const from = unread[0]?.sequenceNumber ?? 0
      const until = unread[unread.length - 1]?.sequenceNumber ?? 0
      const epoch = unread[unread.length - 1]?.epoch ?? 0
      refreshMemberCache(memberAcks, groupId, epoch, localUser, "read", from, until)
      refreshGroupCache(members, memberAcks, groupAcks, groupId, epoch)
      return { from, until, epoch }
    },
    async lastProcessedSequence(groupId) {
      const rows = [...metadata.values()]
        .filter((row) => row.groupId === groupId)
        .sort((left, right) => right.sequenceNumber - left.sequenceNumber)
      for (const row of rows) {
        if (
          row.type === "acknowledgement"
          || texts.has(key(groupId, row.sequenceNumber))
          || requests.has(key(groupId, row.sequenceNumber))
        ) {
          return row.sequenceNumber
        }
      }
      return 0
    },
    async missingMessages(groupId) {
      const rows = [...metadata.values()]
        .filter((row) => row.groupId === groupId)
        .sort((left, right) => left.sequenceNumber - right.sequenceNumber)
      const present = new Set(rows.map((row) => row.sequenceNumber))
      const max = rows.reduce((value, row) => Math.max(value, row.sequenceNumber), 0)
      const sequences: number[] = []
      for (let sequence = 1; sequence <= max; sequence += 1) {
        if (!present.has(sequence)) {
          sequences.push(sequence)
        }
      }
      const failed = rows
        .filter((row) => (
          row.type !== "acknowledgement"
          && !texts.has(key(groupId, row.sequenceNumber))
          && !requests.has(key(groupId, row.sequenceNumber))
        ))
        .map((row) => row.sequenceNumber)
      return { sequences, failed }
    },
    async unackedRange(groupId, localUser) {
      const localAcks = [...acks.values()].filter((row) => row.groupId === groupId && row.userId === localUser)
      if ([...pending.values()].some((row) => row.groupId === groupId && row.type === "acknowledgement")) {
        return null
      }
      const lastUntil = localAcks.reduce((max, row) => Math.max(max, row.acknowledgedUntil), 0)
      const rows = [...metadata.values()]
        .filter((row) => row.groupId === groupId && row.sequenceNumber > lastUntil)
        .sort((left, right) => left.sequenceNumber - right.sequenceNumber)
      if (rows.length === 0 || rows.every((row) => row.type === "acknowledgement")) {
        return null
      }
      let status = "processed"
      for (const row of rows) {
        if (row.type === "acknowledgement") {
          continue
        }
        if (!texts.has(key(groupId, row.sequenceNumber)) && !requests.has(key(groupId, row.sequenceNumber))) {
          status = "received-failed"
          break
        }
      }
      return {
        from: rows[0]?.sequenceNumber ?? 0,
        until: rows[rows.length - 1]?.sequenceNumber ?? 0,
        status,
      }
    },
    async rememberMembers(groupId, epoch, userIds) {
      for (const userId of userIds) {
        if (userId.length === 0) {
          continue
        }
        members.set(`${groupId}:${epoch}:${userId}`, { groupId, epoch, userId })
      }
    },
  }
}

function withSendAt(metadata: MetadataInput): MetadataInput {
  return {
    ...metadata,
    sendAt: metadata.sendAt || metadata.receivedAt || Date.now(),
  }
}

function readableType(type: string): boolean {
  return type === "text" || type === "file" || type === "image" || type === "request"
}

function unreadMetadata(
  row: MetadataRow,
  localUser: string,
  texts: Map<string, TextRow>,
  memberAcks: Map<string, MemberAckRow>,
): boolean {
  if (row.senderId === localUser || !readableType(row.type)) {
    return false
  }
  if (row.type !== "request" && !texts.has(`${row.groupId}:${row.sequenceNumber}`)) {
    return false
  }
  const ack = memberAcks.get(`${row.groupId}:${row.epoch}:${localUser}`)
  return !(
    ack !== undefined
    && ack.status === "read"
    && row.sequenceNumber >= ack.acknowledgedFrom
    && row.sequenceNumber <= ack.acknowledgedUntil
  )
}

function rangeHasContent(metadata: Map<string, MetadataRow>, groupId: string, from: number, until: number): boolean {
  return [...metadata.values()].some((row) => (
    row.groupId === groupId
    && row.type !== "acknowledgement"
    && row.sequenceNumber >= from
    && row.sequenceNumber <= until
  ))
}

function refreshMemberCache(
  memberAcks: Map<string, MemberAckRow>,
  groupId: string,
  epoch: number,
  memberId: string,
  status: string,
  acknowledgedFrom: number,
  acknowledgedUntil: number,
): void {
  const mapped = memberStatus(status)
  const current = memberAcks.get(`${groupId}:${epoch}:${memberId}`)
  const from = current === undefined ? acknowledgedFrom : Math.min(current.acknowledgedFrom, acknowledgedFrom)
  const until = current === undefined ? acknowledgedUntil : Math.max(current.acknowledgedUntil, acknowledgedUntil)
  const nextStatus = current === undefined ? mapped : betterMemberStatus(current.status, mapped)
  memberAcks.set(`${groupId}:${epoch}:${memberId}`, {
    groupId,
    epoch,
    memberId,
    status: nextStatus,
    acknowledgedFrom: from,
    acknowledgedUntil: until,
  })
}

function refreshGroupCache(
  members: Map<string, MemberRow>,
  memberAcks: Map<string, MemberAckRow>,
  groupAcks: Map<string, GroupAckRow>,
  groupId: string,
  epoch: number,
): void {
  const expectedMembers = [...members.values()]
    .filter((member) => member.groupId === groupId && member.epoch === epoch)
    .map((member) => member.userId)
  const acks = [...memberAcks.values()].filter((ack) => ack.groupId === groupId && ack.epoch === epoch)
  const expected = expectedMembers.length > 0 ? expectedMembers : acks.map((ack) => ack.memberId)
  if (expected.length === 0) {
    return
  }
  let lowest = "read"
  let from = Number.POSITIVE_INFINITY
  let until = Number.NEGATIVE_INFINITY
  for (const member of expected) {
    const ack = acks.find((item) => item.memberId === member)
    if (ack === undefined) {
      lowest = "not-received"
      from = 0
      until = 0
      break
    }
    lowest = lowestGroupStatus(lowest, groupStatusOf(ack.status))
    from = Math.min(from, ack.acknowledgedFrom)
    until = until === Number.NEGATIVE_INFINITY ? ack.acknowledgedUntil : Math.min(until, ack.acknowledgedUntil)
  }
  if (!Number.isFinite(from)) {
    from = 0
  }
  if (!Number.isFinite(until)) {
    until = 0
  }
  groupAcks.set(`${groupId}:${epoch}`, {
    groupId,
    epoch,
    status: lowest,
    acknowledgedFrom: from,
    acknowledgedUntil: until,
  })
}

function memberStatus(status: string): string {
  if (status === "received-failed") {
    return "receiving-failed"
  }
  if (status === "processing-failed" || status === "received" || status === "processed" || status === "read") {
    return status
  }
  return "processed"
}

function betterMemberStatus(current: string, next: string): string {
  return memberRank(next) >= memberRank(current) ? next : current
}

function memberRank(status: string): number {
  if (status === "receiving-failed") {
    return 1
  }
  if (status === "received") {
    return 2
  }
  if (status === "processing-failed") {
    return 3
  }
  if (status === "processed") {
    return 4
  }
  if (status === "read") {
    return 5
  }
  return 0
}

function groupStatusOf(status: string): string {
  if (status === "read") {
    return "read"
  }
  if (status === "processed") {
    return "processed"
  }
  if (status === "received" || status === "processing-failed") {
    return "received"
  }
  return "not-received"
}

function pendingCommandLabel(command: unknown): string {
  if (command != null && typeof command === "object" && "t" in command) {
    return String((command as { t: unknown }).t)
  }
  return "request"
}

function pendingRequestOf(payload: string): {
  requestId: string,
  requestType?: string,
  requestSequenceNumber?: number,
  command: unknown,
} | null {
  try {
    const parsed = JSON.parse(payload) as {
      requestId?: unknown,
      requestType?: unknown,
      requestSequenceNumber?: unknown,
      command?: unknown,
    }
    if (typeof parsed.requestId !== "string" || parsed.command == null) {
      return null
    }
    return {
      requestId: parsed.requestId,
      requestType: typeof parsed.requestType === "string" ? parsed.requestType : undefined,
      requestSequenceNumber: typeof parsed.requestSequenceNumber === "number"
        ? parsed.requestSequenceNumber
        : undefined,
      command: parsed.command,
    }
  } catch {
    return null
  }
}

function lowestGroupStatus(left: string, right: string): string {
  return groupRank(right) < groupRank(left) ? right : left
}

function groupRank(status: string): number {
  if (status === "read") {
    return 3
  }
  if (status === "processed") {
    return 2
  }
  if (status === "received") {
    return 1
  }
  return 0
}
