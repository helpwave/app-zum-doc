import assert from "node:assert/strict"
import { createMessageStorage } from "./storage.ts"
import { createMemoryMessageTables } from "./tables.ts"

const localUser = "patient"
const groupId = "group-1"

function incoming(sequenceNumber: number, text: string, senderId = "practice") {
  return {
    groupId,
    sequenceNumber,
    epoch: 1,
    serverReceivedAt: sequenceNumber,
    receivedAt: sequenceNumber,
    sendAt: sequenceNumber,
    senderId,
    payload: { type: "text" as const, text, sendAt: sequenceNumber },
  }
}

const storage = createMessageStorage(createMemoryMessageTables(), localUser)

await storage.storeIncoming(incoming(1, "one"))
await storage.storeIncoming(incoming(3, "three"))
await storage.storeFailed({
  groupId,
  sequenceNumber: 4,
  epoch: 1,
  serverReceivedAt: 10,
  receivedAt: 11,
  sendAt: 12,
  senderId: "practice",
})
await storage.storeOutgoing({
  id: "pending-1",
  groupId,
  type: "text",
  payload: "draft",
  createdAt: 20,
})

const last = await storage.getLastMessages(groupId)
assert.equal(last[0]?.text, "one")
assert.equal(last[1]?.text, "three")
assert.equal(last[2]?.text, "draft")
assert.equal(last[2]?.status, "sending")

const outgoing = await storage.getOutgoing(groupId)
assert.equal(outgoing.length, 1)
assert.equal(outgoing[0]?.payload, "draft")

assert.equal(await storage.getLastProcessed(groupId), 3)

const missing = await storage.getMissing(groupId)
assert.deepEqual(missing.sequences, [2])
assert.deepEqual(missing.failed, [4])

await storage.completeOutgoing(outgoing[0]!, incoming(5, "draft", localUser))
assert.equal((await storage.getOutgoing(groupId)).length, 0)
assert.equal(await storage.getLastProcessed(groupId), 5)

const summaries = await storage.getConversationSummaries()
assert.equal(summaries.length, 1)
assert.equal(summaries[0]?.unreadCount, 2)
assert.equal(summaries[0]?.lastMessage?.text, "draft")
assert.equal(summaries[0]?.lastMessage?.receivedAt, 5)

await storage.storeAcknowledgement({
  groupId,
  sequenceNumber: 6,
  epoch: 1,
  serverReceivedAt: 6,
  receivedAt: 6,
  sendAt: 6,
  senderId: "practice",
  payload: {
    type: "acknowledgement",
    acknowledgedFrom: 1,
    acknowledgedUntil: 5,
    status: "processed",
    sendAt: 6,
  },
})
assert.equal((await storage.getConversationSummaries())[0]?.unreadCount, 2)

const marked = await storage.markRead(groupId)
assert.equal(marked?.from, 1)
assert.equal(marked?.until, 3)
assert.equal((await storage.getConversationSummaries())[0]?.unreadCount, 0)
assert.equal(await storage.markRead(groupId), null)

const tables = createMemoryMessageTables()
await tables.saveText({
  groupId,
  sequenceNumber: 1,
  epoch: 1,
  serverReceivedAt: 1,
  receivedAt: 1,
  sendAt: 1,
  senderId: "practice",
  type: "text",
}, "hello")
await tables.saveAcknowledgement({
  groupId,
  sequenceNumber: 2,
  epoch: 1,
  serverReceivedAt: 2,
  receivedAt: 2,
  sendAt: 2,
  senderId: "practice",
  type: "acknowledgement",
}, 1, 1, "practice", "processed")
await tables.saveText({
  groupId,
  sequenceNumber: 3,
  epoch: 1,
  serverReceivedAt: 3,
  receivedAt: 3,
  sendAt: 3,
  senderId: "practice",
  type: "request",
}, "please")
assert.equal((await tables.conversationSummaries(localUser))[0]?.unreadCount, 1)
await tables.markRead(groupId, localUser)
const after = await tables.conversationSummaries(localUser)
assert.equal(after[0]?.unreadCount, 0)
assert.equal((await tables.readLastMessages(groupId, localUser)).some((message) => message.text === "please"), true)

const otherGroup = "group-2"
await storage.storeIncoming({
  ...incoming(1, "older"),
  groupId: otherGroup,
  receivedAt: 2,
  sendAt: 2,
  serverReceivedAt: 2,
})
await storage.storeIncoming({
  ...incoming(1, "newer"),
  groupId,
  receivedAt: 40,
  sendAt: 40,
  serverReceivedAt: 40,
  sequenceNumber: 7,
})
const ordered = await storage.getConversationSummaries()
assert.equal(ordered.length, 2)
assert.equal(ordered[0]?.groupId, groupId)
assert.equal(ordered[1]?.groupId, otherGroup)
assert.equal(ordered[0]?.lastMessage?.text, "newer")
assert.equal(ordered[1]?.unreadCount, 1)
assert.equal((await storage.getConversationSummaries()).find((item) => item.groupId === groupId)?.unreadCount, 1)
