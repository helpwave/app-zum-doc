import {
  attachFrameStream,
  type ByteStream,
  type RelayItemMeta,
  type Welcome,
} from "@app-zum-doc/message-layer-security-core"
import { concat, hex } from "./bytes"

export async function openSubscribe(
  host: string,
  port: number,
  deviceId: Uint8Array,
  onItem: (item: RelayItemMeta) => void,
  onWelcome: (welcome: Welcome) => void,
): Promise<{ onClose(listener: () => void): void }> {
  const device = hex(deviceId)
  const socket = new WebSocket(`ws://${host}:${port}/devices/${device}/messages/subscribe`)
  socket.binaryType = "arraybuffer"
  const stream = websocketStream(socket)
  await waitForOpen(socket)
  return attachFrameStream(
    stream,
    (item) => {
      console.log("relay message", hex(item.group), item.message.byteLength)
      onItem(item)
    },
    (welcome) => {
      console.log("relay welcome websocket", hex(welcome.group), welcome.epoch, welcome.welcome.byteLength)
      onWelcome(welcome)
    },
  )
}

function waitForOpen(socket: WebSocket): Promise<void> {
  return new Promise((resolve, reject) => {
    if (socket.readyState === WebSocket.OPEN) {
      resolve()
      return
    }
    let settled = false
    const succeed = (): void => {
      if (!settled) {
        settled = true
        resolve()
      }
    }
    const fail = (message: string): void => {
      if (!settled) {
        settled = true
        reject(new Error(message))
      }
    }
    socket.addEventListener("open", succeed)
    socket.addEventListener("error", () => {
      fail("relay connection failed")
    })
    socket.addEventListener("close", () => {
      fail("relay subscribe was rejected")
    })
  })
}

function websocketStream(socket: WebSocket): ByteStream {
  let rest = new Uint8Array()
  const listeners: Array<(chunk: Uint8Array) => void> = []
  const ends: Array<() => void> = []
  socket.addEventListener("message", (event: MessageEvent<ArrayBuffer | string>) => {
    const chunk = toBytes(event.data)
    if (listeners.length === 0) {
      rest = concat([rest, chunk])
      return
    }
    for (const listener of listeners) {
      listener(chunk)
    }
  })
  socket.addEventListener("close", () => {
    for (const listener of ends) {
      listener()
    }
  })
  return {
    write(bytes) {
      if (socket.readyState === WebSocket.OPEN) {
        socket.send(bytes)
      }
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
}

function toBytes(data: ArrayBuffer | string): Uint8Array {
  if (typeof data === "string") {
    return new TextEncoder().encode(data)
  }
  return new Uint8Array(data)
}
