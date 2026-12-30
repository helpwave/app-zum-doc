import {
  MessageStorageError,
  type IncomingApplication,
  type MessageStorageProvider,
} from "@app-zum-doc/message-layer-security-core"
import { createMessageStorage } from "./storage"
import { createMemoryMessageTables } from "./tables"

const localUser = "patient"
const groupId = "group-1"
const requestId = "11111111-1111-1111-1111-111111111111"

function incoming(sequenceNumber: number, text: string, senderId = "practice"): IncomingApplication {
  return {
    groupId,
    sequenceNumber,
    epoch: 1,
    serverReceivedAt: sequenceNumber,
    receivedAt: sequenceNumber,
    sendAt: sequenceNumber,
    senderId,
    payload: {
      type: "text",
      text,
      sendAt: sequenceNumber,
    },
  }
}

function incomingRequest(sequenceNumber: number): IncomingApplication {
  return {
    groupId,
    sequenceNumber,
    epoch: 1,
    serverReceivedAt: sequenceNumber,
    receivedAt: sequenceNumber,
    sendAt: sequenceNumber,
    senderId: "practice",
    payload: {
      type: "request",
      requestType: "appointment",
      requestId,
      requestSequenceNumber: 1,
      command: {
        t: "appt.request",
        reason: "Check-up",
        kind: "checkup",
      },
      sendAt: sequenceNumber,
    },
  }
}

describe("message storage", () => {
  let storage: MessageStorageProvider

  beforeEach(async () => {
    storage = createMessageStorage(createMemoryMessageTables())
    await storage.setUserId(localUser)
  })

  it("stores incoming text messages", async () => {
    await storage.storeIncoming(incoming(1, "one"))
    await storage.storeIncoming(incoming(3, "three"))

    const last = await storage.getLastMessages(groupId)

    expect(last).toHaveLength(2)
    expect(last[0]?.text).toBe("one")
    expect(last[1]?.text).toBe("three")
    expect(await storage.getLastProcessed(groupId)).toBe(3)
  })

  it("tracks missing and failed sequence numbers", async () => {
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

    const missing = await storage.getMissing(groupId)

    expect(missing.sequences).toEqual([2])
    expect(missing.failed).toEqual([4])
  })

  it("stores outgoing messages until they are completed", async () => {
    await storage.storeOutgoing({
      id: "pending-1",
      groupId,
      type: "text",
      payload: "draft",
      createdAt: 20,
    })

    const pending = await storage.getLastMessages(groupId)
    const outgoing = await storage.getOutgoing(groupId)

    expect(pending).toHaveLength(1)
    expect(pending[0]?.text).toBe("draft")
    expect(pending[0]?.status).toBe("sending")
    expect(outgoing).toHaveLength(1)
    expect(outgoing[0]?.payload).toBe("draft")

    await storage.completeOutgoing(outgoing[0]!, incoming(5, "draft", localUser))

    expect(await storage.getOutgoing(groupId)).toHaveLength(0)
    expect(await storage.getLastProcessed(groupId)).toBe(5)
  })

  it("stores request messages as chat content", async () => {
    await storage.storeIncoming(incomingRequest(1))

    const last = await storage.getLastMessages(groupId)
    const missing = await storage.getMissing(groupId)

    expect(last).toHaveLength(1)
    expect(last[0]?.type).toBe("request")
    expect(last[0]?.requestId).toBe(requestId)
    expect(last[0]?.requestType).toBe("appointment")
    expect(last[0]?.requestSequenceNumber).toBe(1)
    expect(last[0]?.command).toEqual({
      t: "appt.request",
      reason: "Check-up",
      kind: "checkup",
    })
    expect(await storage.getLastProcessed(groupId)).toBe(1)
    expect(missing.sequences).toEqual([])
    expect(missing.failed).toEqual([])
  })

  it("throws when a read needs the user id and none is set", async () => {
    storage = createMessageStorage(createMemoryMessageTables())
    await storage.storeIncoming(incoming(1, "one"))

    await expect(storage.getLastMessages(groupId)).rejects.toBeInstanceOf(MessageStorageError)
    await expect(storage.getConversationSummaries()).rejects.toBeInstanceOf(MessageStorageError)
    await expect(storage.markRead(groupId)).rejects.toBeInstanceOf(MessageStorageError)
    await expect(storage.unackedRange(groupId)).rejects.toBeInstanceOf(MessageStorageError)
  })

  it("stores profiles, cursor, and the pending request", async () => {
    await storage.putProfile({
      group: groupId,
      practice: "practice-1",
      name: "Office",
      address: "Main Street",
      epoch: 2,
    })
    await storage.setCursor("12")
    await storage.putPendingRequest({
      practice: {
        id: "practice-1",
        name: "Office",
        address: "Main Street",
      },
      text: "Please allow me to communicate.",
    })

    expect(await storage.listProfiles()).toEqual([{
      group: groupId,
      practice: "practice-1",
      name: "Office",
      address: "Main Street",
      epoch: 2,
    }])
    expect(await storage.getCursor()).toBe("12")
    expect(await storage.getPendingRequest()).toEqual({
      practice: {
        id: "practice-1",
        name: "Office",
        address: "Main Street",
      },
      text: "Please allow me to communicate.",
    })

    await storage.deletePendingRequest()
    expect(await storage.getPendingRequest()).toBeNull()
  })
})
