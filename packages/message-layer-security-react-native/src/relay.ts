import type {
  PostedRelayMessage,
  PulledRelayMessage,
  RelayIdentity,
  RelayItemMeta,
  RelayProvider,
  Welcome,
} from "@app-zum-doc/message-layer-security-core"
import {
  deleteWelcome,
  deviceKnown as lookupDevice,
  encodeBase64,
  hex,
  issueCredential as requestCredential,
  postMessage,
  pullMessages,
  pullWelcomes,
  registerUser as createRelayUser,
} from "./relay-http"
import { openSubscribe } from "./subscribe"

export { PollingRelayProvider } from "./polling-relay"

export class SocketRelayProvider implements RelayProvider {
  private deviceId = new Uint8Array()
  private frames: { onClose(listener: () => void): void } | null = null
  private readonly closeListeners: Array<() => void> = []
  private readonly host: string
  private readonly port: number
  private identity: RelayIdentity | null = null

  constructor(host: string, port: number) {
    this.host = host
    this.port = port
  }

  setIdentity(identity: RelayIdentity): void {
    this.identity = identity
  }

  deviceKnown(deviceId: Uint8Array): Promise<boolean> {
    return lookupDevice(this.host, this.port, deviceId)
  }

  registerUser(
    userPublicKey: Uint8Array,
    devicePublicKey: Uint8Array,
  ): Promise<{ userId: Uint8Array, deviceId: Uint8Array } | "conflict"> {
    return createRelayUser(this.host, this.port, userPublicKey, devicePublicKey)
  }

  issueCredential(
    userId: Uint8Array,
    mlsPublicKey: Uint8Array,
    userSignature: Uint8Array,
  ): Promise<{ leaf: Uint8Array, ca: Uint8Array }> {
    return requestCredential(this.host, this.port, userId, mlsPublicKey, userSignature)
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

  async send(
    group: Uint8Array,
    epoch: number,
    message: Uint8Array,
    userSignature: Uint8Array,
    deviceSignature: Uint8Array,
  ): Promise<PostedRelayMessage> {
    const identity = this.requireIdentity()
    return postMessage(this.host, this.port, `/groups/${hex(group)}/message`, {
      userId: hex(identity.userId),
      deviceId: hex(identity.deviceId),
      userSignature: encodeBase64(userSignature),
      deviceSignature: encodeBase64(deviceSignature),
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

  private requireIdentity(): RelayIdentity {
    if (this.identity === null) {
      throw new Error("relay identity is missing")
    }
    return this.identity
  }
}

function copyBytes(value: Uint8Array): Uint8Array<ArrayBuffer> {
  const copy = new Uint8Array(value.byteLength)
  copy.set(value)
  return copy
}
