import { createMessageStorage } from "./storage"
import { createMemoryMessageTables } from "./tables"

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

describe("message storage", () => {
  it("stores incoming, failed, and outgoing messages", async () => {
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
    expect(last[0]?.text).toBe("one")
    expect(last[1]?.text).toBe("three")
    expect(last[2]?.text).toBe("draft")
    expect(last[2]?.status).toBe("sending")

    const outgoing = await storage.getOutgoing(groupId)
    expect(outgoing).toHaveLength(1)
    expect(outgoing[0]?.payload).toBe("draft")

    expect(await storage.getLastProcessed(groupId)).toBe(3)

    const missing = await storage.getMissing(groupId)
    expect(missing.sequences).toEqual([2])
    expect(missing.failed).toEqual([4])

    await storage.completeOutgoing(outgoing[0]!, incoming(5, "draft", localUser))
    expect(await storage.getOutgoing(groupId)).toHaveLength(0)
    expect(await storage.getLastProcessed(groupId)).toBe(5)
  })
})
