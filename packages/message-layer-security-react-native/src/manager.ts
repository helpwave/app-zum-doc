import type {
  ChatMessage,
  ConversationSummary,
  GroupSummary,
  MessageStorageProvider,
  OfficePractice,
  OfficeStores,
  RelayItemMeta,
  RelayProvider,
  Welcome,
} from "@app-zum-doc/message-layer-security-core"
import { mlsCall } from "./mls"

type ManagerStep = {
  kind: "host" | "done" | "error"
  id?: number
  op?: { name: string, args: Record<string, unknown> }
  result?: unknown
  changed?: string[]
  error?: string
}

export type MessageGroupListener = (messages: ChatMessage[]) => void

export type ConversationListListener = (conversations: ConversationSummary[]) => void

export class ConversationList {
  private listeners: ConversationListListener[] = []
  private current: ConversationSummary[] = []

  constructor(
    private readonly manager: MessageManager,
  ) {}

  observe(listener: ConversationListListener): () => void {
    this.listeners.push(listener)
    listener(this.current)
    return () => {
      this.listeners = this.listeners.filter((item) => item !== listener)
    }
  }

  conversations(): ConversationSummary[] {
    return this.current
  }

  async reload(): Promise<ConversationSummary[]> {
    this.current = await this.manager.loadConversations()
    for (const listener of this.listeners) {
      listener(this.current)
    }
    return this.current
  }

  markRead(groupId: string): Promise<void> {
    return this.manager.markRead(groupId)
  }
}

export class MessageGroup {
  private listeners: MessageGroupListener[] = []
  private current: ChatMessage[] = []

  constructor(
    private readonly manager: MessageManager,
    readonly groupId: string,
  ) {}

  observe(listener: MessageGroupListener): () => void {
    this.listeners.push(listener)
    listener(this.current)
    return () => {
      this.listeners = this.listeners.filter((item) => item !== listener)
    }
  }

  messages(): ChatMessage[] {
    return this.current
  }

  async reload(): Promise<ChatMessage[]> {
    this.current = await this.manager.loadGroup(this.groupId)
    for (const listener of this.listeners) {
      listener(this.current)
    }
    return this.current
  }

  send(text: string): Promise<void> {
    return this.manager.send(this.groupId, text)
  }

  sendRequest(request: {
    requestType: string
    requestId: string
    requestSequenceNumber: number
    command: unknown
  }): Promise<void> {
    return this.manager.sendRequest(this.groupId, request)
  }
}

export class MessageManager {
  private readonly groups = new Map<string, MessageGroup>()
  private conversations: ConversationList | null = null
  private queue: Promise<void> = Promise.resolve()
  private started = false
  private busy = false
  private readonly inbox: Array<() => Promise<void>> = []

  constructor(
    private readonly id: number,
    private readonly storage: MessageStorageProvider,
    private readonly relay: RelayProvider,
    private readonly stores: OfficeStores,
  ) {
    this.relay.onClose(() => {
      void this.enqueue(async () => {
        await this.run("closed")
        this.started = false
        await this.start()
      })
    })
  }

  async restore(): Promise<void> {
    await this.enqueue(async () => {
      await this.run("restore")
    })
  }

  async start(): Promise<void> {
    await this.enqueue(async () => {
      if (this.started) {
        return
      }
      await this.run("start")
      this.started = true
      await this.getConversationList().reload()
    })
  }

  async groupsList(): Promise<GroupSummary[]> {
    return this.enqueue(async () => {
      const result = await this.run("groups")
      return Array.isArray(result) ? result as GroupSummary[] : []
    })
  }

  async practiceGroupId(practice: string, name: string): Promise<string | null> {
    const groups = await this.groupsList()
    const match = groups.find((group) => group.practice === practice || group.name === name)
    return match?.group ?? null
  }

  getGroup(groupId: string): MessageGroup {
    const existing = this.groups.get(groupId)
    if (existing !== undefined) {
      return existing
    }
    const group = new MessageGroup(this, groupId)
    this.groups.set(groupId, group)
    return group
  }

  getConversationList(): ConversationList {
    if (this.conversations === null) {
      this.conversations = new ConversationList(this)
    }
    return this.conversations
  }

  async createKeyPackage(): Promise<Uint8Array> {
    return this.enqueue(async () => {
      const result = await this.run("keyPackage") as { keyPackage?: number[] }
      return copyBytes(Uint8Array.from(result.keyPackage ?? []))
    })
  }

  async prepareCommunicationRequest(practice: OfficePractice, text: string): Promise<Uint8Array> {
    return this.enqueue(async () => {
      const result = await this.run("prepare", { practice, item: { text } }) as { keyPackage?: number[] }
      return copyBytes(Uint8Array.from(result.keyPackage ?? []))
    })
  }

  async receiveItem(item: RelayItemMeta): Promise<void> {
    const job = async (): Promise<void> => {
      const done = await this.run("item", {
        item: {
          group: Array.from(item.group),
          message: Array.from(item.message),
          epoch: item.epoch,
          sequenceNumber: item.sequenceNumber,
          sender: Array.from(item.sender),
          serverReceivedAt: item.serverReceivedAt,
        },
      }) as { changed?: string[] }
      await this.notify(done.changed ?? [])
    }
    if (this.busy) {
      this.inbox.push(job)
      return
    }
    await this.enqueue(job)
  }

  async receiveWelcome(welcome: Welcome): Promise<void> {
    const job = async (): Promise<void> => {
      await this.run("welcome", {
        welcome: {
          group: Array.from(welcome.group),
          epoch: welcome.epoch,
          welcome: Array.from(welcome.welcome),
        },
      })
    }
    if (this.busy) {
      this.inbox.push(job)
      return
    }
    await this.enqueue(job)
  }

  async loadGroup(groupId: string): Promise<ChatMessage[]> {
    if (this.busy) {
      return this.loadNow(groupId)
    }
    return this.enqueue(async () => this.loadNow(groupId))
  }

  private async loadNow(groupId: string): Promise<ChatMessage[]> {
    const result = await this.run("load", { group: groupId })
    return Array.isArray(result) ? result as ChatMessage[] : []
  }

  async loadConversations(): Promise<ConversationSummary[]> {
    if (this.busy) {
      return this.loadConversationsNow()
    }
    return this.enqueue(async () => this.loadConversationsNow())
  }

  private async loadConversationsNow(): Promise<ConversationSummary[]> {
    const result = await this.run("conversations")
    return Array.isArray(result) ? result as ConversationSummary[] : []
  }

  async markRead(groupId: string): Promise<void> {
    await this.enqueue(async () => {
      const done = await this.run("markRead", { group: groupId }) as { changed?: string[] }
      await this.notify(done.changed ?? [groupId])
    })
  }

  async send(groupId: string, text: string): Promise<void> {
    await this.enqueue(async () => {
      const done = await this.run("send", { group: groupId, item: { text } }) as { changed?: string[] }
      await this.notify(done.changed ?? [groupId])
    })
  }

  async sendRequest(
    groupId: string,
    request: {
      requestType: string
      requestId: string
      requestSequenceNumber: number
      command: unknown
    },
  ): Promise<void> {
    await this.enqueue(async () => {
      const done = await this.run("sendRequest", { group: groupId, item: request }) as { changed?: string[] }
      await this.notify(done.changed ?? [groupId])
    })
  }

  deviceId(): Uint8Array {
    return this.device
  }

  private device = new Uint8Array()

  setDevice(device: Uint8Array): void {
    this.device = copyBytes(device)
  }

  private async notify(groupIds: string[]): Promise<void> {
    for (const groupId of groupIds) {
      const group = this.groups.get(groupId)
      if (group !== undefined) {
        await group.reload()
      }
    }
    if (this.conversations !== null) {
      await this.conversations.reload()
    }
  }

  private enqueue<T>(job: () => Promise<T>): Promise<T> {
    const run = this.queue.then(async () => {
      this.busy = true
      try {
        return await job()
      } finally {
        try {
          await this.drainInbox()
        } finally {
          this.busy = false
        }
      }
    })
    this.queue = run.then(
      () => undefined,
      () => undefined,
    )
    return run
  }

  private async drainInbox(): Promise<void> {
    while (this.inbox.length > 0) {
      const job = this.inbox.shift()
      if (job !== undefined) {
        await job()
      }
    }
  }

  private async run(event: string, extra: Record<string, unknown> = {}): Promise<unknown> {
    let step = managerCall({
      action: "begin",
      id: this.id,
      text: event,
      ...extra,
    })
    while (step.kind === "host" && step.op !== undefined) {
      const result = jsonSafe(await this.host(step.op.name, step.op.args))
      step = managerCall({
        action: "resume",
        id: this.id,
        result,
      })
    }
    if (step.kind === "error") {
      throw new Error(step.error ?? "message manager failed")
    }
    return step.result
  }

  private async host(name: string, args: Record<string, unknown>): Promise<unknown> {
    if (name === "now") {
      return Date.now()
    }
    if (name === "data.get") {
      return bytesOrNull(await this.stores.data.get(String(args.key)))
    }
    if (name === "data.put") {
      await this.stores.data.put(String(args.key), asBytes(args.value))
      return null
    }
    if (name === "data.delete") {
      await this.stores.data.delete(String(args.key))
      return null
    }
    if (name === "data.list") {
      return this.stores.data.list(String(args.prefix))
    }
    if (name === "secrets.get") {
      return bytesOrNull(await this.stores.secrets.get(String(args.key)))
    }
    if (name === "secrets.put") {
      await this.stores.secrets.put(String(args.key), asBytes(args.value))
      return null
    }
    if (name === "secrets.list") {
      return this.stores.secrets.list(String(args.prefix))
    }
    if (name === "storage.getLastMessages") {
      return this.storage.getLastMessages(String(args.groupId))
    }
    if (name === "storage.getConversationSummaries") {
      return this.storage.getConversationSummaries()
    }
    if (name === "storage.markRead") {
      return this.storage.markRead(String(args.groupId))
    }
    if (name === "storage.storeIncoming") {
      await this.storage.storeIncoming(args as never)
      return null
    }
    if (name === "storage.storeAcknowledgement") {
      await this.storage.storeAcknowledgement(args as never)
      return null
    }
    if (name === "storage.storeFailed") {
      await this.storage.storeFailed(args as never)
      return null
    }
    if (name === "storage.storeOutgoing") {
      await this.storage.storeOutgoing({
        id: String(args.id),
        groupId: String(args.groupId),
        type: args.type === "acknowledgement" || args.type === "request" ? args.type : "text",
        payload: String(args.payload),
        createdAt: Number(args.createdAt),
      })
      return null
    }
    if (name === "storage.completeOutgoing") {
      await this.storage.completeOutgoing(args.pending as never, args.sequenced as never)
      return null
    }
    if (name === "storage.getMissing") {
      return this.storage.getMissing(String(args.groupId))
    }
    if (name === "storage.unackedRange") {
      return this.storage.unackedRange(String(args.groupId), String(args.localUserId))
    }
    if (name === "storage.rememberMembers") {
      await this.storage.rememberMembers(String(args.groupId), Number(args.epoch), args.members as string[])
      return null
    }
    if (name === "relay.start") {
      const device = asBytes(args.device)
      this.device = copyBytes(device)
      await this.relay.start(
        device,
        (item) => {
          void this.receiveItem(item)
        },
        (welcome) => {
          void this.receiveWelcome(welcome)
        },
      )
      return null
    }
    if (name === "relay.send") {
      return this.relay.send(asBytes(args.group), Number(args.epoch), asBytes(args.message))
    }
    if (name === "relay.pull") {
      return this.relay.pull(String(args.after))
    }
    if (name === "relay.pullWelcomes") {
      return this.relay.pullWelcomes()
    }
    if (name === "relay.removeWelcome") {
      await this.relay.removeWelcome(asBytes(args.group))
      return null
    }
    return null
  }
}

export function createMessageManager(
  device: Uint8Array,
  member: Uint8Array,
  storage: MessageStorageProvider,
  relay: RelayProvider,
  stores: OfficeStores,
): MessageManager {
  const created = managerCall({
    action: "create",
    device: Array.from(device),
    member: Array.from(member),
  })
  if (created.kind === "error") {
    throw new Error(created.error ?? "could not create the message manager")
  }
  const id = Number((created.result as { id?: number } | undefined)?.id ?? created.id ?? 0)
  const manager = new MessageManager(id, storage, relay, stores)
  manager.setDevice(device)
  return manager
}

function managerCall(request: Record<string, unknown>): ManagerStep {
  const encoded = new TextEncoder().encode(JSON.stringify({ op: "manager", ...request }))
  return JSON.parse(new TextDecoder().decode(mlsCall(encoded))) as ManagerStep
}

function asBytes(value: unknown): Uint8Array {
  if (value instanceof Uint8Array) {
    return copyBytes(value)
  }
  if (Array.isArray(value)) {
    return Uint8Array.from(value.map((item) => Number(item)))
  }
  return new Uint8Array()
}

function copyBytes(value: Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(value.byteLength)
  copy.set(value)
  return copy
}

function bytesOrNull(value: Uint8Array | null): number[] | null {
  return value === null ? null : Array.from(value)
}

function jsonSafe(value: unknown): unknown {
  if (value instanceof Uint8Array) {
    return Array.from(value)
  }
  if (Array.isArray(value)) {
    return value.map((item) => jsonSafe(item))
  }
  if (value !== null && typeof value === "object") {
    const next: Record<string, unknown> = {}
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      next[key] = jsonSafe(item)
    }
    return next
  }
  return value
}
