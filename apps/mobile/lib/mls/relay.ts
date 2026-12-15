import {
  attachRelay,
  type ByteStream,
  type Relay,
  type Welcome,
} from "@app-zum-doc/openmls-typescript-wrapper"
import { Platform } from "react-native"

function toBytes(data: Buffer | string): Uint8Array {
  if (typeof data === "string") {
    return new TextEncoder().encode(data)
  }
  return new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
}

export function openTcpRelay(host: string, port: number): (
  deviceId: Uint8Array,
  onItem: (group: Uint8Array, message: Uint8Array) => void,
  onWelcome: (welcome: Welcome) => void,
) => Promise<Relay> {
  return (deviceId, onItem, onWelcome) => {
    if (Platform.OS === "web") {
      return Promise.reject(new Error("the relay is only available on iOS and Android"))
    }
    return import("react-native-tcp-socket").then((TcpSocket) => new Promise((resolve, reject) => {
      let settled = false
      const fail = (error: unknown) => {
        if (settled) {
          return
        }
        settled = true
        reject(error instanceof Error ? error : new Error("the relay connection failed"))
      }
      const socket = TcpSocket.default.createConnection({ host, port }, () => {
        const stream: ByteStream = {
          write(bytes) {
            socket.write(bytes)
          },
          onBytes(listener) {
            socket.on("data", (data) => {
              listener(toBytes(data))
            })
          },
          onEnd(listener) {
            socket.on("close", () => listener())
            socket.on("error", () => listener())
          },
        }
        attachRelay(stream, deviceId, onItem, onWelcome).then((relay) => {
          if (settled) {
            return
          }
          settled = true
          resolve(relay)
        }).catch(fail)
      })
      socket.on("error", fail)
    }))
  }
}
