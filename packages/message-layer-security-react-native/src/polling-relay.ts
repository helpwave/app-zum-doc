import type {
  PostedRelayMessage,
  PulledRelayMessage,
  RelayItemMeta,
  RelayProvider,
  Welcome,
} from "@app-zum-doc/message-layer-security-core"
import { deleteWelcome, encodeBase64, hex, postMessage, pullMessages, pullWelcomes } from "./relay-http.ts"

export class PollingRelayProvider implements RelayProvider {
  private deviceId = new Uint8Array()
  private timer: ReturnType<typeof setInterval> | null = null
  private running = false
  private readonly closeListeners: Array<() => void> = []
  private onItem: ((item: RelayItemMeta) => void) | null = null
  private onWelcome: ((welcome: Welcome) => void) | null = null
  private readonly host: string
  private readonly port: number
  private readonly intervalSeconds: number

  constructor(host: string, port: number, intervalSeconds: number) {
    this.host = host
    this.port = port
    this.intervalSeconds = intervalSeconds
  }

  async start(
    deviceId: Uint8Array,
    onItem: (item: RelayItemMeta) => void,
    onWelcome: (welcome: Welcome) => void,
  ): Promise<void> {
    this.deviceId = copyBytes(deviceId)
    this.onItem = onItem
    this.onWelcome = onWelcome
    this.running = true
    await this.poll()
    const intervalMs = Math.max(1, this.intervalSeconds) * 1000
    this.timer = setInterval(() => {
      void this.poll()
    }, intervalMs)
  }

  async stop(): Promise<void> {
    this.running = false
    if (this.timer !== null) {
      clearInterval(this.timer)
      this.timer = null
    }
    this.notifyClose()
  }

  send(group: Uint8Array, epoch: number, message: Uint8Array): Promise<PostedRelayMessage> {
    return postMessage(this.host, this.port, `/groups/${hex(group)}/message`, {
      sender: hex(this.deviceId),
      epoch,
      message: encodeBase64(message),
    })
  }

  pull(after: string): Promise<PulledRelayMessage[]> {
    return pullMessages(this.host, this.port, hex(this.deviceId), after)
  }

  pullWelcomes(): Promise<Welcome[]> {
    return pullWelcomes(this.host, this.port, hex(this.deviceId))
  }

  async removeWelcome(group: Uint8Array): Promise<void> {
    await deleteWelcome(this.host, this.port, hex(this.deviceId), hex(group))
  }

  onClose(listener: () => void): void {
    this.closeListeners.push(listener)
  }

  private async poll(): Promise<void> {
    if (!this.running || this.onItem === null || this.onWelcome === null) {
      return
    }
    try {
      const welcomes = await this.pullWelcomes()
      for (const welcome of welcomes) {
        this.onWelcome(welcome)
      }
      const items = await this.pull("0")
      for (const item of items) {
        this.onItem(item)
      }
    } catch (error: unknown) {
      const detail = error instanceof Error ? error.message : "relay poll failed"
      console.error("relay poll", detail)
    }
  }

  private notifyClose(): void {
    for (const listener of this.closeListeners) {
      listener()
    }
  }
}

function copyBytes(value: Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(value.byteLength)
  copy.set(value)
  return copy
}
