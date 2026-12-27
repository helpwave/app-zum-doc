import {
  attachFrameStream,
  type ByteStream,
  type RelayItemMeta,
  type Welcome,
} from "@app-zum-doc/message-layer-security-core"
import TcpSocket from "react-native-tcp-socket"
import { concat, hex } from "./bytes"

type RelaySocket = {
  write(data: Uint8Array | string): boolean
  destroy(): void
  on(event: "data", listener: (data: Uint8Array | string) => void): void
  on(event: "error", listener: (error: Error) => void): void
  on(event: "close", listener: () => void): void
}

export async function openSubscribe(
  host: string,
  port: number,
  deviceId: Uint8Array,
  onItem: (item: RelayItemMeta) => void,
  onWelcome: (welcome: Welcome) => void,
): Promise<{ onClose(listener: () => void): void }> {
  const socket = await connectSocket(host, port)
  const device = hex(deviceId)
  socket.write(`GET /devices/${device}/messages/subscribe HTTP/1.1\r\nHost: ${host}:${port}\r\n\r\n`)
  const stream = await readHeader(socket)
  return attachFrameStream(
    stream,
    (item) => {
      console.log("relay message", hex(item.group), item.message.byteLength)
      onItem(item)
    },
    (welcome) => {
      console.log("relay welcome tcp", hex(welcome.group), welcome.epoch, welcome.welcome.byteLength)
      onWelcome(welcome)
    },
  )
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
          rest = concat([rest, chunk])
          return
        }
        for (const listener of listeners) {
          listener(chunk)
        }
        return
      }
      pending = concat([pending, chunk])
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

function indexOfHeaderEnd(bytes: Uint8Array): number {
  for (let index = 0; index + 3 < bytes.length; index += 1) {
    if (bytes[index] === 13 && bytes[index + 1] === 10 && bytes[index + 2] === 13 && bytes[index + 3] === 10) {
      return index
    }
  }
  return -1
}

function toBytes(data: Uint8Array | string): Uint8Array {
  if (typeof data === "string") {
    return new TextEncoder().encode(data)
  }
  const copy = new Uint8Array(data.byteLength)
  copy.set(data)
  return copy
}
