import {
  attachFrameStream,
  type ByteStream,
  type PulledRelayMessage,
  type Relay,
  type Welcome,
} from "@app-zum-doc/message-layer-security-core"
import TcpSocket from "react-native-tcp-socket"

type RelaySocket = {
  write(data: Uint8Array | string): boolean
  destroy(): void
  on(event: "data", listener: (data: Uint8Array | string) => void): void
  on(event: "error", listener: (error: Error) => void): void
  on(event: "close", listener: () => void): void
}

export function openHttpRelay(host: string, port: number) {
  return (
    deviceId: Uint8Array,
    onItem: (group: Uint8Array, message: Uint8Array) => void,
    onWelcome: (welcome: Welcome) => void,
  ): Promise<Relay> => {
    const device = hex(deviceId)
    const closeListeners: Array<() => void> = []
    const relay: Relay = {
      async send(group, epoch, message) {
        await postJson(host, port, `/groups/${hex(group)}/message`, {
          sender: device,
          epoch,
          message: encodeBase64(message),
        })
      },
      async postInbox() {
        throw new Error("inbox messages are posted to the inbox")
      },
      onClose(listener) {
        closeListeners.push(listener)
      },
      async pull(after) {
        return pullMessages(host, port, device, after)
      },
      async pullWelcomes() {
        return pullWelcomes(host, port, device)
      },
      async removeWelcome(group) {
        await deleteWelcome(host, port, device, hex(group))
      },
    }
    void openSubscribe(host, port, deviceId, onItem, onWelcome).then((frames) => {
      frames.onClose(() => {
        for (const listener of closeListeners) {
          listener()
        }
      })
    }).catch((error: unknown) => {
      const detail = error instanceof Error ? error.message : "relay subscribe failed"
      console.error("relay subscribe", detail)
    })
    return Promise.resolve(relay)
  }
}

async function openSubscribe(
  host: string,
  port: number,
  deviceId: Uint8Array,
  onItem: (group: Uint8Array, message: Uint8Array) => void,
  onWelcome: (welcome: Welcome) => void,
): Promise<Relay> {
  const socket = await connectSocket(host, port)
  const device = hex(deviceId)
  socket.write(`GET /devices/${device}/messages/subscribe HTTP/1.1\r\nHost: ${host}:${port}\r\n\r\n`)
  const stream = await readHeader(socket)
  const frames = attachFrameStream(
    stream,
    (group, message) => {
      console.log("relay message", hex(group), message.byteLength)
      onItem(group, message)
    },
    (welcome) => {
      console.log("relay welcome tcp", hex(welcome.group), welcome.epoch, welcome.welcome.byteLength)
      onWelcome(welcome)
    },
  )
  return frames
}

function connectSocket(host: string, port: number): Promise<RelaySocket> {
  return new Promise((resolve, reject) => {
    const socket = TcpSocket.createConnection({ host, port }, () => {
      resolve(socket as RelaySocket)
    })
    socket.on("error", (error) => {
      reject(error instanceof Error ? error : new Error("relay connection failed"))
    })
  })
}

function readHeader(socket: RelaySocket): Promise<ByteStream> {
  return new Promise((resolve, reject) => {
    let pending = new Uint8Array()
    let opened = false
    let rest = new Uint8Array()
    const listeners: Array<(chunk: Uint8Array) => void> = []
    const ends: Array<() => void> = []
    const stream: ByteStream = {
      write(bytes) {
        socket.write(bytes)
      },
      onBytes(listener) {
        listeners.push(listener)
        if (rest.length > 0) {
          const chunk = rest
          rest = new Uint8Array()
          listener(chunk)
        }
      },
      onEnd(listener) {
        ends.push(listener)
      },
    }
    socket.on("close", () => {
      for (const listener of ends) {
        listener()
      }
    })
    socket.on("data", (data) => {
      const chunk = toBytes(data)
      if (opened) {
        if (listeners.length === 0) {
          rest = concat(rest, chunk)
          return
        }
        for (const listener of listeners) {
          listener(chunk)
        }
        return
      }
      pending = concat(pending, chunk)
      const headerEnd = indexOfHeaderEnd(pending)
      if (headerEnd < 0) {
        if (pending.length > 8192) {
          reject(new Error("relay response is invalid"))
        }
        return
      }
      const header = new TextDecoder().decode(pending.slice(0, headerEnd))
      if (!header.startsWith("HTTP/1.1 200")) {
        reject(new Error("relay subscribe was rejected"))
        return
      }
      opened = true
      rest = pending.slice(headerEnd + 4)
      resolve(stream)
    })
    socket.on("error", (error) => {
      if (!opened) {
        reject(error)
      }
    })
  })
}

async function postJson(host: string, port: number, path: string, body: unknown): Promise<void> {
  const response = await fetch(`http://${host}:${port}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  })
  if (!response.ok) {
    throw new Error("the relay did not accept the message")
  }
}

async function pullWelcomes(host: string, port: number, device: string): Promise<Welcome[]> {
  let response: Response
  try {
    response = await fetch(`http://${host}:${port}/devices/${device}/welcomes`)
  } catch (error: unknown) {
    const detail = error instanceof Error ? error.message : "could not fetch welcomes"
    console.error("relay welcome fetch", detail)
    throw error instanceof Error ? error : new Error(detail)
  }
  if (!response.ok) {
    const error = new Error("the relay did not return welcomes")
    console.error("relay welcome fetch", error.message, response.status)
    throw error
  }
  const body = await response.json() as { items?: Array<{ group: string, epoch: number, welcome: string }> }
  const items = body.items ?? []
  for (const item of items) {
    console.log("relay welcome fetch", item.group, item.epoch, item.welcome.length)
  }
  return items.map((item) => ({
    group: fromHex(item.group),
    epoch: item.epoch,
    welcome: decodeBase64(item.welcome),
  }))
}

async function deleteWelcome(host: string, port: number, device: string, group: string): Promise<void> {
  const response = await fetch(`http://${host}:${port}/devices/${device}/welcomes/${group}`, {
    method: "DELETE",
  })
  if (!response.ok) {
    throw new Error("the relay did not remove the welcome")
  }
}

async function pullMessages(host: string, port: number, device: string, after: string): Promise<PulledRelayMessage[]> {
  const response = await fetch(`http://${host}:${port}/devices/${device}/messages?after=${encodeURIComponent(after)}`)
  if (!response.ok) {
    throw new Error("the relay did not return messages")
  }
  const body = await response.json() as { items?: Array<{ id: number, group: string, epoch: number, message: string }> }
  const items = body.items ?? []
  console.log("relay get messages", device, after, items.length)
  return items.map((item) => ({
    id: String(item.id),
    group: fromHex(item.group),
    epoch: item.epoch,
    message: decodeBase64(item.message),
  }))
}

function indexOfHeaderEnd(bytes: Uint8Array): number {
  for (let index = 0; index + 3 < bytes.length; index += 1) {
    if (bytes[index] === 13 && bytes[index + 1] === 10 && bytes[index + 2] === 13 && bytes[index + 3] === 10) {
      return index
    }
  }
  return -1
}

function concat(left: Uint8Array, right: Uint8Array): Uint8Array<ArrayBuffer> {
  const joined = new Uint8Array(left.length + right.length)
  joined.set(left)
  joined.set(right, left.length)
  return joined
}

function toBytes(data: Uint8Array | string): Uint8Array<ArrayBuffer> {
  if (typeof data === "string") {
    return new TextEncoder().encode(data)
  }
  const copy = new Uint8Array(data.byteLength)
  copy.set(data)
  return copy
}

function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}

function fromHex(value: string): Uint8Array {
  const out = new Uint8Array(value.length / 2)
  for (let index = 0; index < out.length; index += 1) {
    out[index] = Number.parseInt(value.slice(index * 2, index * 2 + 2), 16)
  }
  return out
}

function encodeBase64(value: Uint8Array): string {
  let text = ""
  for (const byte of value) {
    text += String.fromCharCode(byte)
  }
  return btoa(text)
}

function decodeBase64(value: string): Uint8Array {
  const text = atob(value)
  const bytes = new Uint8Array(text.length)
  for (let index = 0; index < text.length; index += 1) {
    bytes[index] = text.charCodeAt(index)
  }
  return bytes
}
