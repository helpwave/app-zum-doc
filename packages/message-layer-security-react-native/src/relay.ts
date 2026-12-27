import type {
  PostedRelayMessage,
  PulledRelayMessage,
  RelayItemMeta,
  RelayProvider,
  Welcome,
} from "@app-zum-doc/message-layer-security-core"
import { deleteWelcome, encodeBase64, hex, postMessage, pullMessages, pullWelcomes } from "./relay-http"
import { openSubscribe } from "./subscribe"

export { PollingRelayProvider } from "./polling-relay"

export class SocketRelayProvider implements RelayProvider {
  private deviceId = new Uint8Array()
  private frames: { onClose(listener: () => void): void } | null = null
  private readonly closeListeners: Array<() => void> = []
  private readonly host: string
  private readonly port: number

  constructor(host: string, port: number) {
    this.host = host
    this.port = port
  }

  async start(
    deviceId: Uint8Array,
    onItem: (item: RelayItemMeta) => void,
    onWelcome: (welcome: Welcome) => void,
  ): Promise<void> {
    this.deviceId = copyBytes(deviceId)
    const frames = await openSubscribe(this.host, this.port, deviceId, onItem, onWelcome)
    frames.onClose(() => {
      this.notifyClose()
    })
    this.frames = frames
    const welcomes = await this.pullWelcomes()
    for (const welcome of welcomes) {
      onWelcome(welcome)
    }
    const items = await this.pull("0")
    for (const item of items) {
      onItem(item)
    }
  }

  async stop(): Promise<void> {
    this.frames = null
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
