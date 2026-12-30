import { and, asc, desc, eq, gt, ne } from "drizzle-orm"
import type {
  ChatMessage,
  ReadRange,
  StoredConversation,
  StoredPendingRequest,
  StoredProfile,
} from "@app-zum-doc/message-layer-security-core"
import { getDatabase } from "@/lib/database/client"
import {
  acknowledgementMessages,
  groupAcknowledgements,
  groupMembers,
  memberAcknowledgements,
  messageCursor,
  messagePendingRequest,
  messageProfiles,
  messageUser,
  messagesMetadata,
  outgoingMessages,
  requestMessages,
  textMessages,
} from "@/lib/database/schema"

const lastMessages = 50

export type MetadataInput = {
  groupId: string,
  sequenceNumber: number,
  epoch: number,
  serverReceivedAt: number,
  receivedAt: number,
  sendAt: number,
  senderId: string,
  type: string,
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

export type PendingOutgoing = {
  id: string,
  groupId: string,
  type: string,
  payload: string,
  cipher: string,
  createdAt: number,
  state: string,
}

export async function saveTextMessage(metadata: MetadataInput, text: string): Promise<void> {
  const database = await getDatabase()
  await database.insert(messagesMetadata).values(withSendAt(metadata)).onConflictDoNothing()
  await database.insert(textMessages).values({
    groupId: metadata.groupId,
    sequenceNumber: metadata.sequenceNumber,
    text,
  }).onConflictDoNothing()
}

export async function saveRequestMessage(
  metadata: MetadataInput,
  requestType: string,
  requestId: string,
  requestSequenceNumber: number,
  command: unknown,
): Promise<void> {
  const database = await getDatabase()
  await database.insert(messagesMetadata).values(withSendAt({ ...metadata, type: "request" })).onConflictDoNothing()
  await database.insert(requestMessages).values({
    groupId: metadata.groupId,
    sequenceNumber: metadata.sequenceNumber,
    requestType,
    requestId,
    requestSequenceNumber,
    command: JSON.stringify(command ?? {}),
  }).onConflictDoNothing()
}

export async function saveFailedMessage(metadata: MetadataInput): Promise<void> {
  const database = await getDatabase()
  await database.insert(messagesMetadata).values(withSendAt(metadata)).onConflictDoNothing()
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

export async function saveAcknowledgementMessage(
  metadata: MetadataInput,
  acknowledgedFrom: number,
  acknowledgedUntil: number,
  userId: string,
  status: string,
): Promise<void> {
  const database = await getDatabase()
  await database.insert(messagesMetadata).values(withSendAt(metadata)).onConflictDoNothing()
  await database.insert(acknowledgementMessages).values({
    groupId: metadata.groupId,
    sequenceNumber: metadata.sequenceNumber,
    acknowledgedFrom,
    acknowledgedUntil,
    userId,
    status,
  }).onConflictDoNothing()
  if (await rangeHasContent(metadata.groupId, acknowledgedFrom, acknowledgedUntil)) {
    await refreshMemberCache(
      metadata.groupId,
      metadata.epoch,
      userId,
      status,
      acknowledgedFrom,
      acknowledgedUntil,
    )
    await refreshGroupCache(metadata.groupId, metadata.epoch)
  }
}

export async function insertPending(row: PendingOutgoing): Promise<void> {
  const database = await getDatabase()
  await database.insert(outgoingMessages).values({
    id: row.id,
    conversationId: row.groupId,
    groupId: row.groupId,
    type: row.type,
    payload: row.payload,
    cipher: row.cipher,
    createdAt: row.createdAt,
    state: row.state,
  }).onConflictDoNothing()
}

export async function deletePending(id: string): Promise<void> {
  const database = await getDatabase()
  await database.delete(outgoingMessages).where(eq(outgoingMessages.id, id))
}

export async function pendingForGroup(groupId: string): Promise<PendingOutgoing[]> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(outgoingMessages)
    .where(eq(outgoingMessages.groupId, groupId))
    .orderBy(asc(outgoingMessages.createdAt))
  return rows.map(pendingOf)
}

export async function pendingOutgoing(groupId?: string): Promise<PendingOutgoing[]> {
  const database = await getDatabase()
  const rows = groupId === undefined
    ? await database.select().from(outgoingMessages).orderBy(asc(outgoingMessages.createdAt))
    : await database
      .select()
      .from(outgoingMessages)
      .where(eq(outgoingMessages.groupId, groupId))
      .orderBy(asc(outgoingMessages.createdAt))
  return rows.map(pendingOf)
}

export async function lastProcessedSequence(groupId: string): Promise<number> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messagesMetadata)
    .where(eq(messagesMetadata.groupId, groupId))
    .orderBy(desc(messagesMetadata.sequenceNumber))
  for (const row of rows) {
    if (row.type === "acknowledgement") {
      return row.sequenceNumber
    }
    const textRows = await database
      .select()
      .from(textMessages)
      .where(and(
        eq(textMessages.groupId, groupId),
        eq(textMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    if (textRows[0] !== undefined) {
      return row.sequenceNumber
    }
    const requestRows = await database
      .select()
      .from(requestMessages)
      .where(and(
        eq(requestMessages.groupId, groupId),
        eq(requestMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    if (requestRows[0] !== undefined) {
      return row.sequenceNumber
    }
  }
  return 0
}

export async function missingMessages(groupId: string): Promise<{ sequences: number[], failed: number[] }> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messagesMetadata)
    .where(eq(messagesMetadata.groupId, groupId))
    .orderBy(asc(messagesMetadata.sequenceNumber))
  const present = new Set(rows.map((row) => row.sequenceNumber))
  const max = rows.reduce((value, row) => Math.max(value, row.sequenceNumber), 0)
  const sequences: number[] = []
  for (let sequence = 1; sequence <= max; sequence += 1) {
    if (!present.has(sequence)) {
      sequences.push(sequence)
    }
  }
  const failed: number[] = []
  for (const row of rows) {
    if (row.type === "acknowledgement") {
      continue
    }
    const textRows = await database
      .select()
      .from(textMessages)
      .where(and(
        eq(textMessages.groupId, groupId),
        eq(textMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    if (textRows[0] !== undefined) {
      continue
    }
    const requestRows = await database
      .select()
      .from(requestMessages)
      .where(and(
        eq(requestMessages.groupId, groupId),
        eq(requestMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    if (requestRows[0] === undefined) {
      failed.push(row.sequenceNumber)
    }
  }
  return { sequences, failed }
}

function pendingOf(row: {
  id: string
  groupId: string
  type: string
  payload: string
  cipher: string
  createdAt: number
  state: string
}): PendingOutgoing {
  return {
    id: row.id,
    groupId: row.groupId,
    type: row.type,
    payload: row.payload,
    cipher: row.cipher,
    createdAt: row.createdAt,
    state: row.state,
  }
}

export async function rememberMembers(groupId: string, epoch: number, members: string[]): Promise<void> {
  const database = await getDatabase()
  for (const userId of members) {
    if (userId.length === 0) {
      continue
    }
    await database.insert(groupMembers).values({ groupId, epoch, userId }).onConflictDoNothing()
  }
}

export async function readLastMessages(groupId: string, localUser: string): Promise<StoredChatMessage[]> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messagesMetadata)
    .where(and(
      eq(messagesMetadata.groupId, groupId),
      ne(messagesMetadata.type, "acknowledgement"),
    ))
    .orderBy(desc(messagesMetadata.receivedAt))
    .limit(lastMessages)
  const sequenced = [...rows].reverse()
  const messages: StoredChatMessage[] = []
  for (const row of sequenced) {
    const textRows = await database
      .select()
      .from(textMessages)
      .where(and(
        eq(textMessages.groupId, groupId),
        eq(textMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    const requestRows = textRows[0] === undefined
      ? await database
        .select()
        .from(requestMessages)
        .where(and(
          eq(requestMessages.groupId, groupId),
          eq(requestMessages.sequenceNumber, row.sequenceNumber),
        ))
        .limit(1)
      : []
    if (textRows[0] === undefined && requestRows[0] === undefined) {
      continue
    }
    const cache = await database
      .select()
      .from(groupAcknowledgements)
      .where(and(
        eq(groupAcknowledgements.groupId, groupId),
        eq(groupAcknowledgements.epoch, row.epoch),
      ))
      .limit(1)
    const groupAck = cache[0]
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
      text: textRows[0]?.text ?? commandLabel(requestRows[0]?.command),
      sequenceNumber: row.sequenceNumber,
      epoch: row.epoch,
      senderId: row.senderId,
      requestId: requestRows[0]?.requestId,
      requestType: requestRows[0]?.requestType,
      requestSequenceNumber: requestRows[0]?.requestSequenceNumber,
      command: parseCommand(requestRows[0]?.command),
    })
  }
  const pending = await pendingForGroup(groupId)
  for (const row of pending) {
    if (row.type === "acknowledgement") {
      continue
    }
    const envelope = row.type === "request" ? parsePendingRequest(row.payload) : null
    messages.push({
      id: row.id,
      sendAt: row.createdAt,
      receivedAt: row.createdAt,
      direction: "outgoing",
      status: "sending",
      text: envelope == null ? row.payload : commandLabelFromUnknown(envelope.command),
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

export async function unackedRange(
  groupId: string,
  localUser: string,
): Promise<{ from: number, until: number, status: string } | null> {
  const database = await getDatabase()
  const acks = await database
    .select()
    .from(acknowledgementMessages)
    .where(and(
      eq(acknowledgementMessages.groupId, groupId),
      eq(acknowledgementMessages.userId, localUser),
    ))
  const pending = await pendingForGroup(groupId)
  if (pending.some((row) => row.type === "acknowledgement")) {
    return null
  }
  const lastUntil = acks.reduce((max, row) => Math.max(max, row.acknowledgedUntil), 0)
  const rows = await database
    .select()
    .from(messagesMetadata)
    .where(and(
      eq(messagesMetadata.groupId, groupId),
      gt(messagesMetadata.sequenceNumber, lastUntil),
    ))
    .orderBy(asc(messagesMetadata.sequenceNumber))
  if (rows.length === 0 || rows.every((row) => row.type === "acknowledgement")) {
    return null
  }
  let status = "processed"
  for (const row of rows) {
    if (row.type === "acknowledgement") {
      continue
    }
    const textRows = await database
      .select()
      .from(textMessages)
      .where(and(
        eq(textMessages.groupId, groupId),
        eq(textMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    if (textRows[0] !== undefined) {
      continue
    }
    const requestRows = await database
      .select()
      .from(requestMessages)
      .where(and(
        eq(requestMessages.groupId, groupId),
        eq(requestMessages.sequenceNumber, row.sequenceNumber),
      ))
      .limit(1)
    if (requestRows[0] === undefined) {
      status = "received-failed"
      break
    }
  }
  return {
    from: rows[0]?.sequenceNumber ?? 0,
    until: rows[rows.length - 1]?.sequenceNumber ?? 0,
    status,
  }
}

async function rangeHasContent(groupId: string, from: number, until: number): Promise<boolean> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messagesMetadata)
    .where(and(
      eq(messagesMetadata.groupId, groupId),
      ne(messagesMetadata.type, "acknowledgement"),
    ))
  return rows.some((row) => row.sequenceNumber >= from && row.sequenceNumber <= until)
}

async function refreshMemberCache(
  groupId: string,
  epoch: number,
  memberId: string,
  status: string,
  acknowledgedFrom: number,
  acknowledgedUntil: number,
): Promise<void> {
  const database = await getDatabase()
  const mapped = memberStatus(status)
  const existing = await database
    .select()
    .from(memberAcknowledgements)
    .where(and(
      eq(memberAcknowledgements.groupId, groupId),
      eq(memberAcknowledgements.epoch, epoch),
      eq(memberAcknowledgements.memberId, memberId),
    ))
    .limit(1)
  const current = existing[0]
  const from = current === undefined ? acknowledgedFrom : Math.min(current.acknowledgedFrom, acknowledgedFrom)
  const until = current === undefined ? acknowledgedUntil : Math.max(current.acknowledgedUntil, acknowledgedUntil)
  const nextStatus = current === undefined ? mapped : betterMemberStatus(current.status, mapped)
  await database.insert(memberAcknowledgements).values({
    groupId,
    epoch,
    memberId,
    status: nextStatus,
    acknowledgedFrom: from,
    acknowledgedUntil: until,
  }).onConflictDoUpdate({
    target: [memberAcknowledgements.groupId, memberAcknowledgements.epoch, memberAcknowledgements.memberId],
    set: {
      status: nextStatus,
      acknowledgedFrom: from,
      acknowledgedUntil: until,
    },
  })
}

async function refreshGroupCache(groupId: string, epoch: number): Promise<void> {
  const database = await getDatabase()
  const members = await database
    .select()
    .from(groupMembers)
    .where(and(eq(groupMembers.groupId, groupId), eq(groupMembers.epoch, epoch)))
  const acks = await database
    .select()
    .from(memberAcknowledgements)
    .where(and(
      eq(memberAcknowledgements.groupId, groupId),
      eq(memberAcknowledgements.epoch, epoch),
    ))
  const expected = members.length > 0 ? members.map((member) => member.userId) : acks.map((ack) => ack.memberId)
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
  await database.insert(groupAcknowledgements).values({
    groupId,
    epoch,
    status: lowest,
    acknowledgedFrom: from,
    acknowledgedUntil: until,
  }).onConflictDoUpdate({
    target: [groupAcknowledgements.groupId, groupAcknowledgements.epoch],
    set: {
      status: lowest,
      acknowledgedFrom: from,
      acknowledgedUntil: until,
    },
  })
}

function parseCommand(value: string | undefined): unknown {
  if (value === undefined) {
    return undefined
  }
  try {
    return JSON.parse(value) as unknown
  } catch {
    return undefined
  }
}

function commandLabel(value: string | undefined): string {
  return commandLabelFromUnknown(parseCommand(value))
}

function commandLabelFromUnknown(command: unknown): string {
  if (command != null && typeof command === "object" && "t" in command) {
    return String((command as { t: unknown }).t)
  }
  return "request"
}

function parsePendingRequest(payload: string): {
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

export async function conversationSummaries(localUser: string): Promise<StoredConversation[]> {
  const database = await getDatabase()
  const rows = await database.select().from(messagesMetadata)
  const texts = await database.select().from(textMessages)
  const localReads = await database
    .select()
    .from(memberAcknowledgements)
    .where(eq(memberAcknowledgements.memberId, localUser))
  const groups = [...new Set(rows.map((row) => row.groupId))]
  const summaries: StoredConversation[] = []
  for (const groupId of groups) {
    const messages = await readLastMessages(groupId, localUser)
    const last = [...messages].reverse().find((message) => message.status !== "sending") ?? messages[messages.length - 1] ?? null
    const unreadCount = rows.filter((row) => row.groupId === groupId && unreadMetadata(row, localUser, texts, localReads)).length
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
}

export async function markGroupRead(groupId: string, localUser: string): Promise<ReadRange | null> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messagesMetadata)
    .where(eq(messagesMetadata.groupId, groupId))
    .orderBy(asc(messagesMetadata.sequenceNumber))
  const texts = await database.select().from(textMessages)
  const localReads = await database
    .select()
    .from(memberAcknowledgements)
    .where(and(
      eq(memberAcknowledgements.groupId, groupId),
      eq(memberAcknowledgements.memberId, localUser),
    ))
  const unread = rows.filter((row) => unreadMetadata(row, localUser, texts, localReads))
  if (unread.length === 0) {
    return null
  }
  const from = unread[0]?.sequenceNumber ?? 0
  const until = unread[unread.length - 1]?.sequenceNumber ?? 0
  const epoch = unread[unread.length - 1]?.epoch ?? 0
  await refreshMemberCache(groupId, epoch, localUser, "read", from, until)
  await refreshGroupCache(groupId, epoch)
  return { from, until, epoch }
}

function unreadMetadata(
  row: MetadataInput,
  localUser: string,
  texts: { groupId: string, sequenceNumber: number }[],
  localReads: { groupId: string, epoch: number, status: string, acknowledgedFrom: number, acknowledgedUntil: number }[],
): boolean {
  if (!readableType(row.type) || row.senderId === localUser) {
    return false
  }
  if (
    row.type !== "request"
    && !texts.some((text) => text.groupId === row.groupId && text.sequenceNumber === row.sequenceNumber)
  ) {
    return false
  }
  const ack = localReads.find((item) => item.groupId === row.groupId && item.epoch === row.epoch)
  return !(
    ack !== undefined
    && ack.status === "read"
    && row.sequenceNumber >= ack.acknowledgedFrom
    && row.sequenceNumber <= ack.acknowledgedUntil
  )
}

const messageUserRowId = 1

export async function setMessageUserId(userId: string): Promise<void> {
  const database = await getDatabase()
  await database.insert(messageUser).values({
    id: messageUserRowId,
    userId,
  }).onConflictDoUpdate({
    target: messageUser.id,
    set: { userId },
  })
}

export async function getMessageUserId(): Promise<string | null> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messageUser)
    .where(eq(messageUser.id, messageUserRowId))
    .limit(1)
  const userId = rows[0]?.userId
  return userId === undefined || userId.length === 0 ? null : userId
}

const messageCursorRowId = 1
const messagePendingRequestRowId = 1

export async function listMessageProfiles(): Promise<StoredProfile[]> {
  const database = await getDatabase()
  const rows = await database.select().from(messageProfiles)
  return rows.map((row) => ({
    group: row.groupId,
    practice: row.practice,
    name: row.name,
    address: row.address,
    epoch: row.epoch,
  }))
}

export async function putMessageProfile(profile: StoredProfile): Promise<void> {
  const database = await getDatabase()
  await database.insert(messageProfiles).values({
    groupId: profile.group,
    practice: profile.practice,
    name: profile.name,
    address: profile.address,
    epoch: profile.epoch,
  }).onConflictDoUpdate({
    target: messageProfiles.groupId,
    set: {
      practice: profile.practice,
      name: profile.name,
      address: profile.address,
      epoch: profile.epoch,
    },
  })
}

export async function getMessageCursor(): Promise<string | null> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messageCursor)
    .where(eq(messageCursor.id, messageCursorRowId))
    .limit(1)
  const cursor = rows[0]?.cursor
  return cursor === undefined || cursor.length === 0 ? null : cursor
}

export async function setMessageCursor(cursor: string): Promise<void> {
  const database = await getDatabase()
  await database.insert(messageCursor).values({
    id: messageCursorRowId,
    cursor,
  }).onConflictDoUpdate({
    target: messageCursor.id,
    set: { cursor },
  })
}

export async function getMessagePendingRequest(): Promise<StoredPendingRequest | null> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(messagePendingRequest)
    .where(eq(messagePendingRequest.id, messagePendingRequestRowId))
    .limit(1)
  const row = rows[0]
  if (row === undefined) {
    return null
  }
  return {
    practice: {
      id: row.practiceId,
      name: row.name,
      address: row.address,
    },
    text: row.text,
  }
}

export async function putMessagePendingRequest(request: StoredPendingRequest): Promise<void> {
  const database = await getDatabase()
  await database.insert(messagePendingRequest).values({
    id: messagePendingRequestRowId,
    practiceId: request.practice.id,
    name: request.practice.name,
    address: request.practice.address,
    text: request.text,
  }).onConflictDoUpdate({
    target: messagePendingRequest.id,
    set: {
      practiceId: request.practice.id,
      name: request.practice.name,
      address: request.practice.address,
      text: request.text,
    },
  })
}

export async function deleteMessagePendingRequest(): Promise<void> {
  const database = await getDatabase()
  await database.delete(messagePendingRequest).where(eq(messagePendingRequest.id, messagePendingRequestRowId))
}
