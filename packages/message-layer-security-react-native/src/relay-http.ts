import type {
  PostedRelayMessage,
  PulledRelayMessage,
  Welcome,
} from "@app-zum-doc/message-layer-security-core"

export async function postMessage(
  host: string,
  port: number,
  path: string,
  body: unknown,
): Promise<PostedRelayMessage> {
  const response = await fetch(`http://${host}:${port}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  })
  if (!response.ok) {
    throw new Error("the relay did not accept the message")
  }
  const parsed = await response.json() as {
    sequenceNumber?: number
    epoch?: number
    sender?: string
    serverReceivedAt?: number
  }
  return {
    sequenceNumber: parsed.sequenceNumber ?? 0,
    epoch: parsed.epoch ?? 0,
    sender: parsed.sender === undefined ? new Uint8Array() : fromHex(parsed.sender),
    serverReceivedAt: parsed.serverReceivedAt ?? 0,
  }
}

export async function pullWelcomes(host: string, port: number, device: string): Promise<Welcome[]> {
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

export async function deleteWelcome(host: string, port: number, device: string, group: string): Promise<void> {
  const response = await fetch(`http://${host}:${port}/devices/${device}/welcomes/${group}`, {
    method: "DELETE",
  })
  if (!response.ok) {
    throw new Error("the relay did not remove the welcome")
  }
}

export async function pullMessages(host: string, port: number, device: string, after: string): Promise<PulledRelayMessage[]> {
  const response = await fetch(`http://${host}:${port}/devices/${device}/messages?after=${encodeURIComponent(after)}`)
  if (!response.ok) {
    throw new Error("the relay did not return messages")
  }
  const body = await response.json() as {
    items?: Array<{
      id: number
      group: string
      epoch: number
      message: string
      sequenceNumber?: number
      sender?: string
      serverReceivedAt?: number
    }>
  }
  const items = body.items ?? []
  return items.map((item) => ({
    id: String(item.id),
    group: fromHex(item.group),
    epoch: item.epoch,
    message: decodeBase64(item.message),
    sequenceNumber: item.sequenceNumber ?? 0,
    sender: item.sender === undefined ? new Uint8Array() : fromHex(item.sender),
    serverReceivedAt: item.serverReceivedAt ?? 0,
  }))
}

export function hex(value: Uint8Array): string {
  return [...value].map((byte) => byte.toString(16).padStart(2, "0")).join("")
}

function fromHex(value: string): Uint8Array {
  const out = new Uint8Array(value.length / 2)
  for (let index = 0; index < out.length; index += 1) {
    out[index] = Number.parseInt(value.slice(index * 2, index * 2 + 2), 16)
  }
  return out
}

export function encodeBase64(value: Uint8Array): string {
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
